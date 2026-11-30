// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Class Factory code
// Copyright (C) 2022-2025 Leonard de Ruijter <alderuijter@gmail.com>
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

#![expect(
	clippy::as_pointer_underscore,
	clippy::inline_always,
	clippy::ref_as_ptr,
	reason = "triggered by windows-core's #[implement] expansions"
)]

use core::{ffi::c_void, fmt, ptr::null_mut};
use tracing::{Level, event, instrument};
use windows_core::{BOOL, Error, GUID, IUnknown, Interface as _, Result, implement};

use crate::bindings::Windows::Win32::{
	CLASS_E_NOAGGREGATION, E_NOINTERFACE, E_POINTER, IClassFactory, IClassFactory_Impl, IWTSPlugin,
};

use crate::plugin::Plugin;

#[derive(Debug)]
#[implement(IClassFactory)]
pub struct ClassFactory;

impl fmt::Debug for ClassFactory_Impl {
	fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
		f.debug_struct("ClassFactory_Impl").finish()
	}
}

impl IClassFactory_Impl for ClassFactory_Impl {
	#[instrument(skip(punkouter))]
	fn CreateInstance(
		&self,
		punkouter: windows_core::Ref<'_, IUnknown>,
		riid: *const GUID,
		ppvobject: *mut *mut c_void,
	) -> Result<()> {
		if ppvobject.is_null() {
			return Err(Error::from(E_POINTER));
		}
		// SAFETY: `ppvobject` is non-null and writable, per the `CreateInstance` contract.
		let robject = unsafe { &mut *ppvobject };
		*robject = null_mut();
		if riid.is_null() {
			return Err(Error::from(E_POINTER));
		}
		// SAFETY: `riid` is non-null and readable, per the `CreateInstance` contract.
		let iid = unsafe { *riid };
		event!(
			name: "class_factory.create.requested",
			Level::TRACE,
			com.iid = ?iid,
			"object with interface {{com.iid}} requested"
		);
		if punkouter.is_some() {
			return Err(Error::from(CLASS_E_NOAGGREGATION));
		}
		event!(name: "class_factory.create.start", Level::DEBUG, "creating plugin instance");
		match iid {
			IUnknown::IID => {
				event!(name: "class_factory.create.iunknown", Level::TRACE, "IUnknown requested");
				let plugin: IUnknown = Plugin::new().into();
				*robject = plugin.into_raw();
			}
			IWTSPlugin::IID => {
				event!(name: "class_factory.create.iwtsplugin", Level::TRACE, "IWTSPlugin requested");
				let plugin: IWTSPlugin = Plugin::new().into();
				*robject = plugin.into_raw();
			}
			_ => return Err(Error::from(E_NOINTERFACE)),
		}
		Ok(())
	}

	fn LockServer(&self, _lock: BOOL) -> Result<()> {
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn test_lock_server_always_succeeds() {
		// LockServer should always return Ok
		let factory = ClassFactory;
		let factory_impl = factory.into_outer();

		// Test both lock and unlock
		factory_impl.LockServer(true.into()).expect("lock");
		factory_impl.LockServer(false.into()).expect("unlock");
	}
}
