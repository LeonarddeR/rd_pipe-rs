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

#![expect(clippy::inline_always, reason = "triggered by windows-core's #[implement] expansions")]

use core::slice;
use rd_pipe_core::{Bridge, config, pipe_name};
use std::fmt;
use std::io;
use tracing::{Level, event, instrument};
use windows_core::{AgileReference, BOOL, BSTR, Error, HRESULT, Interface, Result, implement};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

use crate::bindings::Windows::Win32::{
	CO_MTA_USAGE_COOKIE, CoDecrementMTAUsage, CoIncrementMTAUsage, E_POINTER, E_UNEXPECTED,
	IWTSListener, IWTSListenerCallback, IWTSListenerCallback_Impl, IWTSPlugin, IWTSPlugin_Impl,
	IWTSVirtualChannel, IWTSVirtualChannelCallback, IWTSVirtualChannelCallback_Impl,
	IWTSVirtualChannelManager, S_OK,
};

/// Converts a core error into the COM error for its `HRESULT`.
fn com_error(error: &rd_pipe_core::Error) -> Error {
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
		event!(
			name: "plugin.listener.create",
			Level::DEBUG,
			channel.name = %channel_name,
			"creating listener for channel {{channel.name}}"
		);
		let name = format!("{channel_name}\0");
		let callback: IWTSListenerCallback = ListenerCallback::new(channel_name).into();
		// SAFETY: `name` is NUL-terminated and outlives the call.
		unsafe { channel_mgr.CreateListener(name.as_ptr().cast(), 0, &callback) }
	}

	/// Creates a listener for each configured channel name.
	fn initialize(&self, channel_mgr: Option<&IWTSVirtualChannelManager>) -> Result<()> {
		let Some(channel_mgr) = channel_mgr else {
			event!(
				name: "plugin.initialize.no_manager",
				Level::ERROR,
				"no channel manager given to Initialize"
			);
			return Err(Error::from(E_UNEXPECTED));
		};
		let channels = config::channel_names(&[CURRENT_USER, LOCAL_MACHINE]);
		if channels.is_empty() {
			event!(name: "plugin.initialize.no_channels", Level::ERROR, "no channel names configured");
			return Err(Error::from(E_UNEXPECTED));
		}
		for channel_name in channels {
			self.create_listener(channel_mgr, channel_name)?;
		}
		Ok(())
	}
}

impl fmt::Debug for Plugin_Impl {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.debug_struct("Plugin_Impl").finish()
	}
}

impl IWTSPlugin_Impl for Plugin_Impl {
	#[instrument(skip(pchannelmgr))]
	fn Initialize(&self, pchannelmgr: windows_core::Ref<'_, IWTSVirtualChannelManager>) -> HRESULT {
		self.initialize(pchannelmgr.as_ref()).into()
	}

	fn Connected(&self) -> HRESULT {
		event!(name: "plugin.client.connected", Level::INFO, "client connected");
		S_OK
	}

	fn Disconnected(&self, dwdisconnectcode: u32) -> HRESULT {
		event!(
			name: "plugin.client.disconnected",
			Level::INFO,
			rdp.disconnect_code = dwdisconnectcode,
			"client disconnected with code {{rdp.disconnect_code}}"
		);
		S_OK
	}

	fn Terminated(&self) -> HRESULT {
		event!(name: "plugin.client.terminated", Level::INFO, "client terminated");
		S_OK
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
	#[instrument(skip(pchannel))]
	fn OnNewChannelConnection(
		&self,
		pchannel: windows_core::Ref<'_, IWTSVirtualChannel>,
		data: &BSTR,
		pbaccept: *mut BOOL,
	) -> Result<IWTSVirtualChannelCallback> {
		event!(
			name: "listener.channel.open",
			Level::DEBUG,
			channel.name = %self.name,
			"channel {{channel.name}} opened"
		);
		let Some(channel) = pchannel.as_ref() else {
			return Err(Error::from(E_UNEXPECTED));
		};
		if pbaccept.is_null() {
			return Err(Error::from(E_POINTER));
		}
		// SAFETY: `pbaccept` is non-null and writable, per the `OnNewChannelConnection` contract.
		let pbaccept = unsafe { &mut *pbaccept };
		*pbaccept = BOOL::from(true);
		event!(name: "listener.callback.create", Level::DEBUG, "creating channel callback");
		let callback: IWTSVirtualChannelCallback =
			ChannelCallback::new(channel, &self.name)?.into();
		event!(
			name: "listener.callback.created",
			Level::TRACE,
			com.callback = ?callback,
			"channel callback {{com.callback}} created"
		);
		Ok(callback)
	}
}

/// Keeps the process-wide implicit MTA alive while held.
struct MtaGuard(CO_MTA_USAGE_COOKIE);

impl MtaGuard {
	fn new() -> Option<Self> {
		let mut cookie: CO_MTA_USAGE_COOKIE = std::ptr::null_mut();
		// SAFETY: `cookie` is a writable out pointer for the duration of the call.
		match unsafe { CoIncrementMTAUsage(&raw mut cookie) }.ok() {
			Ok(()) => Some(Self(cookie)),
			Err(e) => {
				event!(
					name: "mta.increment.failure",
					Level::ERROR,
					error.message = %e,
					"CoIncrementMTAUsage failed: {{error.message}}"
				);
				None
			}
		}
	}
}

impl Drop for MtaGuard {
	fn drop(&mut self) {
		// SAFETY: `self.0` is the cookie of the matching `CoIncrementMTAUsage`, released once.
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

	/// Closes the channel. This can call `OnClose` on the channel callback.
	fn close(self) {
		// SAFETY: `self.channel` is a live channel interface.
		match unsafe { self.channel.Close() }.ok() {
			Ok(()) => event!(name: "channel.close.success", Level::DEBUG, "closed channel"),
			Err(e) => event!(
				name: "channel.close.failure",
				Level::ERROR,
				error.message = %e,
				"closing channel failed: {{error.message}}"
			),
		}
	}
}

impl io::Write for ChannelWriter {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
		// SAFETY: `buf` holds at least `len` readable bytes for the duration of the call.
		// `Write` only reads `buf` through the mutable pointer.
		unsafe { self.channel.Write(len, buf.as_ptr().cast_mut(), None) }.ok()?;
		Ok(len as usize)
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
		event!(
			name: "channel.callback.create",
			Level::DEBUG,
			pipe.name = %pipe,
			"creating callback for pipe {{pipe.name}}"
		);
		let bridge =
			Bridge::new(pipe, move || ChannelWriter::new(&channel_agile), ChannelWriter::close)
				.map_err(|e| com_error(&e))?;
		Ok(Self { bridge })
	}
}

impl fmt::Debug for ChannelCallback_Impl {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.debug_struct("ChannelCallback_Impl").field("bridge", &self.bridge).finish()
	}
}

impl IWTSVirtualChannelCallback_Impl for ChannelCallback_Impl {
	fn OnDataReceived(&self, cbsize: u32, pbuffer: *mut u8) -> HRESULT {
		event!(
			name: "channel.data.received",
			Level::TRACE,
			channel.bytes = cbsize,
			"received {{channel.bytes}} bytes from channel"
		);
		if cbsize == 0 {
			return S_OK;
		}
		if pbuffer.is_null() {
			return E_POINTER;
		}
		// SAFETY: `pbuffer` is non-null and points to `cbsize` readable bytes for this call,
		// per the `OnDataReceived` contract.
		let data = unsafe { slice::from_raw_parts(pbuffer, cbsize as usize) };
		self.bridge.send(data).map_err(|e| com_error(&e)).into()
	}

	#[instrument]
	fn OnClose(&self) -> HRESULT {
		self.bridge.close();
		S_OK
	}
}
