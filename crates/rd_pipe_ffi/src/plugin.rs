// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Dynamic Virtual Channel Plugin structs
// Copyright (C) 2022-2026 Leonard de Ruijter <alderuijter@gmail.com>
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Affero General Public License as
// published by the Free Software Foundation, either version 3 of the
// License, or (at your option) any later version.
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Affero General Public License for more details.
// You should have received a copy of the GNU Affero General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

use core::slice;
use rd_pipe_core::{Bridge, config, pipe_name};
use std::fmt;
use std::io;
use tracing::{debug, error, info, instrument, trace};
use windows_core::{
	AgileReference, BOOL, BSTR, Error, HRESULT, Interface, OutRef, Result, implement,
};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use crate::bindings::Windows::Win32::{
	CO_MTA_USAGE_COOKIE, CoDecrementMTAUsage, CoIncrementMTAUsage, E_POINTER, E_UNEXPECTED,
	IWTSListener, IWTSListenerCallback, IWTSListenerCallback_Impl, IWTSPlugin, IWTSPlugin_Impl,
	IWTSVirtualChannel, IWTSVirtualChannelCallback, IWTSVirtualChannelCallback_Impl,
	IWTSVirtualChannelManager,
};

/// Converts a core error into the COM error for its `HRESULT`.
fn com_error(error: rd_pipe_core::Error) -> Error {
	Error::from_hresult(HRESULT(error.hresult()))
}

#[derive(Debug, Default)]
#[implement(IWTSPlugin)]
pub struct Plugin;

impl Plugin {
	pub fn new() -> Self {
		Self
	}

	#[instrument]
	fn create_listener(
		&self,
		channel_mgr: &IWTSVirtualChannelManager,
		channel_name: String,
	) -> Result<IWTSListener> {
		debug!("Creating listener with name {}", channel_name);
		let callback: IWTSListenerCallback = ListenerCallback::new(channel_name.clone()).into();
		let name = format!("{channel_name}\0");
		unsafe { channel_mgr.CreateListener(name.as_ptr().cast(), 0, &callback) }
	}
}

impl fmt::Debug for Plugin_Impl {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.debug_struct("Plugin_Impl").finish()
	}
}

impl IWTSPlugin_Impl for Plugin_Impl {
	#[instrument(skip(pchannelmgr))]
	fn Initialize(
		&self,
		pchannelmgr: windows_core::Ref<'_, IWTSVirtualChannelManager>,
	) -> Result<()> {
		let channel_mgr = match pchannelmgr.as_ref() {
			Some(m) => m,
			None => {
				error!("No pchannelmgr given when initializing");
				return Err(Error::from(E_UNEXPECTED));
			}
		};
		let channels = config::channel_names(&[CURRENT_USER, LOCAL_MACHINE]);
		if channels.is_empty() {
			error!("No channels in registry");
			return Err(Error::from(E_UNEXPECTED));
		}
		for channel_name in channels {
			self.create_listener(channel_mgr, channel_name)?;
		}
		Ok(())
	}

	fn Connected(&self) -> Result<()> {
		info!("Client connected");
		Ok(())
	}

	fn Disconnected(&self, dwdisconnectcode: u32) -> Result<()> {
		info!("Client disconnected with {}", dwdisconnectcode);
		Ok(())
	}

	fn Terminated(&self) -> Result<()> {
		info!("Client terminated");
		Ok(())
	}
}

#[derive(Debug)]
#[implement(IWTSListenerCallback)]
pub struct ListenerCallback {
	name: String,
}

impl ListenerCallback {
	pub fn new(name: String) -> Self {
		Self { name }
	}
}

impl fmt::Debug for ListenerCallback_Impl {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.debug_struct("ListenerCallback_Impl").field("name", &self.name).finish()
	}
}

impl IWTSListenerCallback_Impl for ListenerCallback_Impl {
	#[allow(clippy::not_unsafe_ptr_arg_deref)]
	#[instrument(skip(pchannel, ppcallback))]
	fn OnNewChannelConnection(
		&self,
		pchannel: windows_core::Ref<'_, IWTSVirtualChannel>,
		data: &BSTR,
		pbaccept: *mut BOOL,
		ppcallback: OutRef<'_, IWTSVirtualChannelCallback>,
	) -> Result<()> {
		debug!("Creating new callback for channel with name {}", &self.name);
		let channel = match pchannel.as_ref() {
			Some(c) => c,
			None => return Err(Error::from(E_UNEXPECTED)),
		};
		if pbaccept.is_null() {
			return Err(Error::from(E_POINTER));
		}
		let pbaccept = unsafe { &mut *pbaccept };
		*pbaccept = BOOL::from(true);
		debug!("Creating callback");
		let callback: IWTSVirtualChannelCallback =
			ChannelCallback::new(channel, &self.name)?.into();
		trace!("Callback {:?} created", callback);
		ppcallback.write(callback.into())?;
		Ok(())
	}
}

/// Keeps the process-wide implicit MTA alive while held, so the pump's
/// threads stay valid COM callers for their whole lifetime.
struct MtaGuard(CO_MTA_USAGE_COOKIE);

impl MtaGuard {
	fn new() -> Option<Self> {
		match unsafe { CoIncrementMTAUsage() } {
			Ok(cookie) => Some(Self(cookie)),
			Err(e) => {
				error!("CoIncrementMTAUsage failed: {}", e);
				None
			}
		}
	}
}

impl Drop for MtaGuard {
	fn drop(&mut self) {
		unsafe {
			let _ = CoDecrementMTAUsage(self.0);
		}
	}
}

/// The channel side of a bridge: each write goes to `IWTSVirtualChannel::Write`.
struct ChannelWriter {
	channel: IWTSVirtualChannel,
	_mta: Option<MtaGuard>,
}

impl ChannelWriter {
	/// Resolves the channel on the calling thread, which joins the MTA first.
	fn new(channel: &AgileReference<IWTSVirtualChannel>) -> io::Result<Self> {
		let mta = MtaGuard::new();
		let channel = channel.resolve()?;
		Ok(Self { channel, _mta: mta })
	}
}

impl io::Write for ChannelWriter {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		unsafe { self.channel.Write(buf.len() as u32, buf.as_ptr(), None) }.ok()?;
		Ok(buf.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

/// COM channel callback: forwards channel data and close to its [`Bridge`].
#[derive(Debug)]
#[implement(IWTSVirtualChannelCallback)]
pub struct ChannelCallback {
	bridge: Bridge,
}

impl ChannelCallback {
	#[instrument]
	pub fn new(channel: &IWTSVirtualChannel, channel_name: &str) -> Result<Self> {
		let pipe = pipe_name(channel_name, channel.as_raw() as usize);
		let channel_agile = AgileReference::new(channel)?;
		debug!("Constructing the callback");
		let bridge =
			Bridge::new(pipe, move || ChannelWriter::new(&channel_agile)).map_err(com_error)?;
		Ok(Self { bridge })
	}
}

impl fmt::Debug for ChannelCallback_Impl {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.debug_struct("ChannelCallback_Impl").field("bridge", &self.bridge).finish()
	}
}

impl IWTSVirtualChannelCallback_Impl for ChannelCallback_Impl {
	#[allow(clippy::not_unsafe_ptr_arg_deref)]
	#[instrument(skip(self))]
	fn OnDataReceived(&self, cbsize: u32, pbuffer: *const u8) -> Result<()> {
		debug!("Data received, buffer has size {}", cbsize);
		if cbsize == 0 {
			return Ok(());
		}
		if pbuffer.is_null() {
			return Err(Error::from(E_POINTER));
		}
		let data = unsafe { slice::from_raw_parts(pbuffer, cbsize as usize) };
		self.bridge.send(data).map_err(com_error)
	}

	#[instrument]
	fn OnClose(&self) -> Result<()> {
		self.bridge.close();
		Ok(())
	}
}
