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

use core::{ffi::c_void, fmt, mem::transmute, ptr::null_mut};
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
	#[allow(clippy::not_unsafe_ptr_arg_deref)]
	#[instrument(skip(outer))]
	fn CreateInstance(
		&self,
		outer: windows_core::Ref<'_, IUnknown>,
		iid: *const GUID,
		object: *mut *mut c_void,
	) -> Result<()> {
		if object.is_null() {
			return Err(Error::from(E_POINTER));
		}
		let robject = unsafe { &mut *object };
		*robject = null_mut();
		if iid.is_null() {
			return Err(Error::from(E_POINTER));
		}
		let riid = unsafe { *iid };
		event!(
			name: "class_factory.create.requested",
			Level::TRACE,
			com.iid = ?riid,
			"object with interface {{com.iid}} requested"
		);
		if outer.is_some() {
			return Err(Error::from(CLASS_E_NOAGGREGATION));
		}
		event!(name: "class_factory.create.start", Level::DEBUG, "creating plugin instance");
		match riid {
			IUnknown::IID => {
				event!(name: "class_factory.create.iunknown", Level::TRACE, "IUnknown requested");
				let plugin: IUnknown = Plugin::new().into();
				*robject = unsafe { transmute::<IUnknown, *mut c_void>(plugin) };
			}
			IWTSPlugin::IID => {
				event!(name: "class_factory.create.iwtsplugin", Level::TRACE, "IWTSPlugin requested");
				let plugin: IWTSPlugin = Plugin::new().into();
				*robject = unsafe { transmute::<IWTSPlugin, *mut c_void>(plugin) };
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
		assert!(factory_impl.LockServer(true.into()).is_ok());
		assert!(factory_impl.LockServer(false.into()).is_ok());
	}
}
