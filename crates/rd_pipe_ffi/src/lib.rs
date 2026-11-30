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
	missing_debug_implementations,
	clippy::upper_case_acronyms,
	clippy::missing_transmute_annotations,
	clippy::ptr_as_ptr,
	clippy::cast_possible_wrap,
	clippy::borrow_as_ptr,
	clippy::unreadable_literal,
	clippy::transmute_ptr_to_ptr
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
use tracing::{Level, event, instrument};
use windows_core::{BOOL, Error, GUID, HRESULT, Interface, PCWSTR, PWSTR};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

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
	match reason.cast_signed() {
		DLL_PROCESS_ATTACH => {
			// Set up logging
			let file_appender =
				tracing_appender::rolling::never(std::env::temp_dir(), "RdPipe.log");
			let log_level = log_level();
			// A failed init leaves logging off.
			let _ = tracing_subscriber::fmt()
				.compact()
				.with_writer(file_appender)
				.with_ansi(false)
				.with_max_level(log_level)
				.try_init();
			panic::set_hook(Box::new(|info| {
				let location = info.location();
				event!(
					name: "dll.panic.caught",
					Level::ERROR,
					exception.message = ?info.payload_as_str().unwrap_or("non-string panic payload"),
					code.filepath = location.map(|l| display(l.file())),
					code.lineno = location.map(panic::Location::line),
					"panic: {{exception.message}}"
				);
			}));
			event!(
				name: "dll.process.attach",
				Level::TRACE,
				host.arch = std::env::consts::ARCH,
				logging.level = %log_level,
				"DLL_PROCESS_ATTACH on {{host.arch}}, logging at level {{logging.level}}"
			);
			match unsafe { DisableThreadLibraryCalls(hinst) }.ok() {
				Ok(()) => event!(
					name: "dll.thread_calls.disabled",
					Level::TRACE,
					"disabled thread library calls"
				),
				Err(e) => {
					event!(
						name: "dll.thread_calls.failure",
						Level::ERROR,
						error.message = %e,
						"disabling thread library calls failed: {{error.message}}"
					);
					return false.into();
				}
			}
		}
		DLL_PROCESS_DETACH => {
			event!(name: "dll.process.detach", Level::DEBUG, "DLL_PROCESS_DETACH");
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
	event!(name: "dll.get_class_object.start", Level::DEBUG, "DllGetClassObject called");
	if !ppv.is_null() {
		unsafe { *ppv = core::ptr::null_mut() };
	}
	if rclsid.is_null() || riid.is_null() || ppv.is_null() {
		return E_POINTER;
	}
	let clsid = unsafe { *rclsid };
	let iid = unsafe { *riid };
	if clsid != GUID::from_u128(CLSID) {
		event!(
			name: "dll.get_class_object.unknown_class",
			Level::ERROR,
			com.clsid = ?clsid,
			"DllGetClassObject called for unknown class {{com.clsid}}"
		);
		return CLASS_E_CLASSNOTAVAILABLE;
	}
	if iid != IClassFactory::IID {
		event!(
			name: "dll.get_class_object.unknown_interface",
			Level::ERROR,
			com.iid = ?iid,
			"DllGetClassObject called for unknown interface {{com.iid}}"
		);
		return E_UNEXPECTED;
	}
	event!(name: "dll.get_class_object.factory", Level::TRACE, "constructing class factory");
	let factory: IClassFactory = ClassFactory.into();
	event!(name: "dll.get_class_object.success", Level::TRACE, "returning class factory");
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
			&raw mut module,
		)
	}
	.ok()
	.inspect_err(|e| {
		event!(
			name: "dll.module_handle.failure",
			Level::ERROR,
			error.message = %e,
			"GetModuleHandleExW failed: {{error.message}}"
		);
	})?;
	let mut file_name = vec![0u16; 256];
	loop {
		let len = unsafe {
			GetModuleFileNameW(
				Some(module),
				PWSTR(file_name.as_mut_ptr()),
				u32::try_from(file_name.len()).unwrap_or(u32::MAX),
			)
		} as usize;
		if len == 0 {
			let e = Error::from_thread();
			event!(
				name: "dll.module_path.failure",
				Level::ERROR,
				error.message = %e,
				"GetModuleFileNameW failed: {{error.message}}"
			);
			return Err(e);
		}
		if len < file_name.len() {
			return Ok(String::from_utf16_lossy(&file_name[..len]));
		}
		if file_name.len() >= MAX_MODULE_PATH {
			let e = Error::from_thread();
			event!(
				name: "dll.module_path.too_long",
				Level::ERROR,
				file.path_limit = MAX_MODULE_PATH,
				error.message = %e,
				"module path exceeds {{file.path_limit}} characters: {{error.message}}"
			);
			return Err(e);
		}
		file_name.resize((file_name.len() * 2).min(MAX_MODULE_PATH), 0);
	}
}

#[unsafe(no_mangle)]
#[instrument]
pub extern "system" fn DllInstall(install: BOOL, cmd_line: PCWSTR) -> HRESULT {
	let install = install.as_bool();
	event!(name: "install.run.start", Level::DEBUG, "DllInstall called");
	if cmd_line.is_null() {
		event!(name: "install.args.missing", Level::ERROR, "no command line provided");
		return E_INVALIDARG;
	}
	let arguments: String = match unsafe { cmd_line.to_string() } {
		Ok(s) => {
			event!(
				name: "install.args.parsed",
				Level::TRACE,
				install.args = %s,
				"command line: {{install.args}}"
			);
			s
		}
		Err(e) => {
			event!(
				name: "install.args.invalid",
				Level::ERROR,
				error.message = %e,
				"converting the command line failed: {{error.message}}"
			);
			return E_INVALIDARG;
		}
	};
	if arguments.is_empty() {
		event!(name: "install.args.empty", Level::ERROR, "no arguments provided");
		return E_INVALIDARG;
	}
	let arguments: Vec<&str> = arguments.split(' ').collect();
	let flags = Flags::parse(arguments[0]);
	#[cfg(not(target_arch = "x86"))]
	if flags.citrix {
		event!(
			name: "install.citrix.unsupported",
			Level::ERROR,
			"Citrix registration is only supported in x86 builds"
		);
		return E_INVALIDARG;
	}
	let scope_hkey = if flags.local_machine { LOCAL_MACHINE } else { CURRENT_USER };
	if install {
		self::install(flags, scope_hkey, &arguments[1..])
	} else {
		uninstall(flags, scope_hkey)
	}
}

/// Adds the registrations `flags` selects below `scope_hkey`.
fn install(flags: Flags, scope_hkey: &Key, channel_names: &[&str]) -> HRESULT {
	if flags.com_server {
		if channel_names.is_empty() {
			event!(name: "install.channels.missing", Level::ERROR, "no channel names provided");
			return E_INVALIDARG;
		}
		let path_string = match module_path() {
			Ok(path) => path,
			Err(e) => return e.into(),
		};
		if let Err(e) = registration::add_inproc_server(scope_hkey, &path_string, channel_names) {
			event!(
				name: "install.inproc_server.failure",
				Level::ERROR,
				error.message = %e,
				"registering the COM in-process server failed: {{error.message}}"
			);
			return HRESULT(e.hresult());
		}
	}
	if flags.msts
		&& let Err(e) = registration::add_msts(scope_hkey)
	{
		event!(
			name: "install.msts.failure",
			Level::ERROR,
			error.message = %e,
			"registering the Remote Desktop client add-in failed: {{error.message}}"
		);
		return HRESULT(e.hresult());
	}
	#[cfg(target_arch = "x86")]
	if flags.citrix
		&& let Err(e) = registration::add_citrix(scope_hkey)
	{
		event!(
			name: "install.citrix.failure",
			Level::ERROR,
			error.message = %e,
			"registering the Citrix module failed: {{error.message}}"
		);
		return HRESULT(e.hresult());
	}
	S_OK
}

/// Removes the registrations `flags` selects below `scope_hkey`.
fn uninstall(flags: Flags, scope_hkey: &Key) -> HRESULT {
	#[cfg(target_arch = "x86")]
	if flags.citrix
		&& let Err(e) = registration::remove_citrix(scope_hkey)
	{
		event!(
			name: "uninstall.citrix.failure",
			Level::ERROR,
			error.message = %e,
			"removing the Citrix module failed: {{error.message}}"
		);
		return HRESULT(e.hresult());
	}
	if flags.msts
		&& let Err(e) = registration::remove_msts(scope_hkey)
	{
		event!(
			name: "uninstall.msts.failure",
			Level::ERROR,
			error.message = %e,
			"removing the Remote Desktop client add-in failed: {{error.message}}"
		);
		return HRESULT(e.hresult());
	}
	if flags.com_server
		&& let Err(e) = registration::remove_inproc_server(scope_hkey)
	{
		event!(
			name: "uninstall.inproc_server.failure",
			Level::ERROR,
			error.message = %e,
			"removing the COM in-process server failed: {{error.message}}"
		);
		return HRESULT(e.hresult());
	}
	S_OK
}
