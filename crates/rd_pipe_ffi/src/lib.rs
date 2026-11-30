// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Main library entrypoint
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

//! COM in-process server (`rd_pipe.dll`) for the Remote Desktop dynamic virtual channel client.
//!
//! The DLL exports `DllMain`, `DllGetClassObject` and `DllInstall`. It
//! translates the COM plugin interfaces into calls to [`rd_pipe_core`], which
//! bridges each channel to a named pipe.

#[expect(
	non_snake_case,
	non_camel_case_types,
	clippy::upper_case_acronyms,
	clippy::missing_transmute_annotations
)]
mod bindings;
mod class_factory;
mod plugin;

use crate::bindings::Windows::Win32::{
	CLASS_E_CLASSNOTAVAILABLE, DLL_PROCESS_ATTACH, DLL_PROCESS_DETACH, DisableThreadLibraryCalls,
	E_INVALIDARG, E_POINTER, E_UNEXPECTED, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
	GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW, HMODULE,
	IClassFactory, S_OK, UNICODE_STRING_MAX_CHARS,
};
use crate::class_factory::ClassFactory;
use core::{ffi::c_void, str::FromStr};
use rd_pipe_core::registration::{self, Flags};
use rd_pipe_core::{CLSID, config};
use std::panic;
use tracing::{debug, error, instrument, trace};
use windows_core::{BOOL, Error, GUID, HRESULT, Interface, PCWSTR, PWSTR};
use windows_registry::{CURRENT_USER, LOCAL_MACHINE};

/// Reads the log level: `HKEY_CURRENT_USER` if it holds 1 to 5, else `HKEY_LOCAL_MACHINE`, else WARN.
fn log_level() -> tracing::Level {
	let level = match config::log_level(CURRENT_USER) {
		Ok(l @ 1..=5) => l,
		_ => config::log_level(LOCAL_MACHINE).unwrap_or_default(),
	};
	tracing::Level::from_str(&level.to_string()).unwrap_or(tracing::Level::WARN)
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(hinst: HMODULE, reason: u32, _reserved: *mut c_void) -> BOOL {
	match reason as i32 {
		DLL_PROCESS_ATTACH => {
			// Set up logging
			let file_appender =
				tracing_appender::rolling::never(std::env::temp_dir(), "RdPipe.log");
			let log_level = log_level();
			tracing_subscriber::fmt()
				.compact()
				.with_writer(file_appender)
				.with_ansi(false)
				.with_max_level(log_level)
				.init();
			panic::set_hook(Box::new(|info| {
				error!("{:?}", info);
			}));
			trace!(
				"DllMain: DLL_PROCESS_ATTACH, arch {}, logging at level {}",
				std::env::consts::ARCH,
				log_level
			);
			match unsafe { DisableThreadLibraryCalls(hinst) }.ok() {
				Ok(()) => trace!("Disabled thread library calls"),
				Err(e) => {
					error!("Failed to disable thread library calls: {:?}", e);
					return false.into();
				}
			};
		}
		DLL_PROCESS_DETACH => {
			debug!("DllMain: DLL_PROCESS_DETACH");
		}
		_ => {}
	}
	true.into()
}

/// # Safety
/// Called by COM with valid non-null pointers per the COM contract.
#[unsafe(no_mangle)]
#[instrument(skip_all)]
pub unsafe extern "system" fn DllGetClassObject(
	rclsid: *const GUID,
	riid: *const GUID,
	ppv: *mut *mut c_void,
) -> HRESULT {
	debug!("DllGetClassObject called");
	if !ppv.is_null() {
		unsafe { *ppv = core::ptr::null_mut() };
	}
	if rclsid.is_null() || riid.is_null() || ppv.is_null() {
		return E_POINTER;
	}
	let clsid = unsafe { *rclsid };
	let iid = unsafe { *riid };
	if clsid != GUID::from_u128(CLSID) {
		error!("DllGetClassObject called for unknown class: {:?}", clsid);
		return CLASS_E_CLASSNOTAVAILABLE;
	}
	if iid != IClassFactory::IID {
		error!("DllGetClassObject called for unknown interface: {:?}", iid);
		return E_UNEXPECTED;
	}
	trace!("Constructing class factory");
	let factory: IClassFactory = ClassFactory.into();
	trace!("Setting result pointer to class factory");
	unsafe { *ppv = factory.into_raw() };
	S_OK
}

/// Returns the path of the module that contains this function.
fn module_path() -> windows_core::Result<String> {
	const MAX_MODULE_PATH: usize = UNICODE_STRING_MAX_CHARS as usize;
	let mut module = HMODULE::default();
	unsafe {
		GetModuleHandleExW(
			(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT)
				as u32,
			PCWSTR(module_path as *const u16),
			&mut module,
		)
	}
	.ok()
	.inspect_err(|e| error!("Error calling GetModuleHandleExW: {}", e))?;
	let mut file_name = vec![0u16; 256];
	loop {
		let len = unsafe {
			GetModuleFileNameW(Some(module), PWSTR(file_name.as_mut_ptr()), file_name.len() as u32)
		} as usize;
		if len == 0 {
			let e = Error::from_thread();
			error!("Error calling GetModuleFileNameW: {}", e);
			return Err(e);
		}
		if len < file_name.len() {
			return Ok(String::from_utf16_lossy(&file_name[..len]));
		}
		if file_name.len() >= MAX_MODULE_PATH {
			let e = Error::from_thread();
			error!("Module path exceeds {} characters: {}", MAX_MODULE_PATH, e);
			return Err(e);
		}
		file_name.resize((file_name.len() * 2).min(MAX_MODULE_PATH), 0);
	}
}

#[unsafe(no_mangle)]
#[instrument]
pub extern "system" fn DllInstall(install: BOOL, cmd_line: PCWSTR) -> HRESULT {
	let install = install.as_bool();
	debug!("DllInstall called");
	if cmd_line.is_null() {
		error!("No command line provided");
		return E_INVALIDARG;
	}
	let arguments: String = match unsafe { cmd_line.to_string() } {
		Ok(s) => {
			trace!("Command line has: {}", &s);
			s
		}
		Err(e) => {
			error!("Couldn't convert arguments from PCWSTR: {}", e);
			return E_INVALIDARG;
		}
	};
	if arguments.is_empty() {
		error!("No arguments provided");
		return E_INVALIDARG;
	}
	let arguments: Vec<&str> = arguments.split(' ').collect();
	let flags = Flags::parse(arguments[0]);
	#[cfg(not(target_arch = "x86"))]
	if flags.citrix {
		error!("Citrix registration not supported for non-X86 builds");
		return E_INVALIDARG;
	}
	let scope_hkey = if flags.local_machine { LOCAL_MACHINE } else { CURRENT_USER };
	if install {
		if flags.com_server {
			if arguments.len() == 1 {
				error!("No channel names provided");
				return E_INVALIDARG;
			}
			let path_string = match module_path() {
				Ok(path) => path,
				Err(e) => return e.into(),
			};
			if let Err(e) =
				registration::add_inproc_server(scope_hkey, &path_string, &arguments[1..])
			{
				error!("Error calling add_inproc_server: {}", e);
				return HRESULT(e.hresult());
			}
		}
		if flags.msts
			&& let Err(e) = registration::add_msts(scope_hkey)
		{
			error!("Error calling add_msts: {}", e);
			return HRESULT(e.hresult());
		}
		#[cfg(target_arch = "x86")]
		if flags.citrix {
			if let Err(e) = registration::add_citrix(scope_hkey) {
				error!("Error calling add_citrix: {}", e);
				return HRESULT(e.hresult());
			}
		}
	} else {
		#[cfg(target_arch = "x86")]
		if flags.citrix {
			if let Err(e) = registration::remove_citrix(scope_hkey) {
				error!("Error calling remove_citrix: {}", e);
				return HRESULT(e.hresult());
			}
		}
		if flags.msts
			&& let Err(e) = registration::remove_msts(scope_hkey)
		{
			error!("Error calling remove_msts: {}", e);
			return HRESULT(e.hresult());
		}
		if flags.com_server
			&& let Err(e) = registration::remove_inproc_server(scope_hkey)
		{
			error!("Error calling remove_inproc_server: {}", e);
			return HRESULT(e.hresult());
		}
	}
	S_OK
}
