// Copyright (C) 2026 Leonard de Ruijter
// Integration tests that verify the DLL loads and exposes its exports.

mod common;

use serial_test::serial;

#[test]
fn dll_loads_and_exports_present() {
	// Use the shared OnceLock loader so DllMain runs once per process; this
	// also keeps the Library alive for the entire test binary, avoiding a
	// FreeLibrary/tracing-subscriber TLS race on detach.
	let dll = common::DllHandle::load();
	let lib = dll.lib();

	// Resolve the standard COM in-proc server exports this DLL provides.
	// `DllGetClassObject` and `DllCanUnloadNow` are required by the COM
	// in-proc-server contract; `DllInstall` is the regsvr32 /i hook this
	// crate uses for registration. `DllMain` is the module entry point.
	// `VirtualChannelGetInstance` creates the plugin without COM registration.
	// SAFETY: the symbols are only looked up, never called.
	unsafe {
		let _: libloading::Symbol<unsafe extern "system" fn()> =
			lib.get(b"DllGetClassObject\0").expect("DllGetClassObject export missing");
		let _: libloading::Symbol<unsafe extern "system" fn()> =
			lib.get(b"DllInstall\0").expect("DllInstall export missing");
		let _: libloading::Symbol<unsafe extern "system" fn()> =
			lib.get(b"DllMain\0").expect("DllMain export missing");
		let _: libloading::Symbol<unsafe extern "system" fn()> = lib
			.get(b"VirtualChannelGetInstance\0")
			.expect("VirtualChannelGetInstance export missing");
	}
}

use common::bindings::Windows::Win32::{
	CLASS_E_CLASSNOTAVAILABLE, E_INVALIDARG, E_NOINTERFACE, E_POINTER, E_UNEXPECTED,
	GetFileVersionInfoSizeW, GetFileVersionInfoW, IClassFactory, IWTSPlugin, S_OK, VerQueryValueW,
};
use core::ffi::c_void;
use windows_core::{GUID, HSTRING, Interface, PCWSTR, w};

#[test]
fn version_information_matches_the_crate() {
	let path = common::dll_path();
	let file = HSTRING::from(path.as_path());
	// SAFETY: the path is valid for the duration of the call.
	let size = unsafe { GetFileVersionInfoSizeW(&file, None) };
	assert_ne!(size, 0, "no version information in {}", path.display());

	let mut info = vec![0_u8; size as usize];
	// SAFETY: `info` holds `size` writable bytes.
	unsafe { GetFileVersionInfoW(&file, None, size, info.as_mut_ptr().cast()) }.ok().unwrap();

	let mut value: *mut c_void = core::ptr::null_mut();
	let mut length = 0;
	// SAFETY: `info` holds the version information; the out pointers are valid for the call.
	unsafe {
		VerQueryValueW(
			info.as_ptr().cast(),
			w!(r"\StringFileInfo\040904b0\FileVersion"),
			&raw mut value,
			&raw mut length,
		)
	}
	.ok()
	.expect("FileVersion missing");
	// SAFETY: on success `value` points to a NUL-terminated string inside `info`.
	let version = unsafe { PCWSTR::from_raw(value.cast()).to_string() }.unwrap();

	assert_eq!(version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn bad_clsid_returns_class_e_classnotavailable() {
	let dll = common::DllHandle::load();

	// A CLSID we made up — guaranteed not to match the plugin's.
	let bad_clsid = GUID::from_u128(0xDEAD_BEEF_DEAD_BEEF_DEAD_BEEF_DEAD_BEEFu128);
	let mut out: *mut c_void = core::ptr::null_mut();

	let hr =
		// SAFETY: all three pointers are valid for the duration of the call.
		unsafe { (dll.get_class_object)(&raw const bad_clsid, &IClassFactory::IID, &raw mut out) };

	assert_eq!(hr, CLASS_E_CLASSNOTAVAILABLE, "expected CLASS_E_CLASSNOTAVAILABLE, got {hr:?}");
	assert!(out.is_null(), "ppv should have been written to null on rejection");
}

#[test]
fn bad_iid_returns_e_unexpected() {
	let dll = common::DllHandle::load();

	// Correct CLSID, made-up IID — plugin must reject.
	let bad_iid = GUID::from_u128(0xCAFEBABE_CAFE_BABE_CAFE_BABECAFEBABEu128);
	let mut out: *mut c_void = core::ptr::null_mut();

	// SAFETY: all three pointers are valid for the duration of the call.
	let hr = unsafe {
		(dll.get_class_object)(&common::CLSID_RD_PIPE_PLUGIN, &raw const bad_iid, &raw mut out)
	};

	assert_eq!(hr, E_UNEXPECTED, "expected E_UNEXPECTED, got {hr:?}");
	assert!(out.is_null(), "ppv should have been written to null on rejection");
}

#[test]
fn get_instance_without_array_reports_one_plugin() {
	let get_instance = common::virtual_channel_get_instance(common::DllHandle::load());
	let mut count = 0;

	// SAFETY: the IID and count pointers are valid for the duration of the call; a null array
	// asks for the number of plugins.
	let hr = unsafe { get_instance(&IWTSPlugin::IID, &raw mut count, core::ptr::null_mut()) };

	assert_eq!(hr, S_OK);
	assert_eq!(count, 1);
}

#[test]
fn get_instance_rejects_unknown_interface() {
	let get_instance = common::virtual_channel_get_instance(common::DllHandle::load());
	let mut count = 1;
	let mut out: *mut c_void = core::ptr::null_mut();

	// SAFETY: all three pointers are valid for the duration of the call.
	let hr = unsafe { get_instance(&IClassFactory::IID, &raw mut count, &raw mut out) };

	assert_eq!(hr, E_NOINTERFACE);
	assert!(out.is_null(), "array written on rejection");
}

#[test]
fn get_instance_rejects_null_arguments() {
	let get_instance = common::virtual_channel_get_instance(common::DllHandle::load());
	let mut count = 1;
	let mut out: *mut c_void = core::ptr::null_mut();

	// SAFETY: the count and array pointers are valid; the export checks the IID for null.
	let null_iid = unsafe { get_instance(core::ptr::null(), &raw mut count, &raw mut out) };
	// SAFETY: the IID and array pointers are valid; the export checks the count for null.
	let null_count = unsafe { get_instance(&IWTSPlugin::IID, core::ptr::null_mut(), &raw mut out) };

	assert_eq!(null_iid, E_POINTER);
	assert_eq!(null_count, E_POINTER);
	assert!(out.is_null(), "array written on rejection");
}

#[test]
fn get_instance_rejects_empty_array() {
	let get_instance = common::virtual_channel_get_instance(common::DllHandle::load());
	let mut count = 0;
	let mut out: *mut c_void = core::ptr::null_mut();

	// SAFETY: all three pointers are valid for the duration of the call.
	let hr = unsafe { get_instance(&IWTSPlugin::IID, &raw mut count, &raw mut out) };

	assert_eq!(hr, E_INVALIDARG);
	assert!(out.is_null(), "array written on rejection");
}

#[test]
#[serial]
fn hkcu_override_smoke() {
	// Serial: RegOverridePredefKey is process-wide and would race with any
	// other test that loads the DLL or reads HKCU concurrently.
	let guard = common::HkcuOverride::new().expect("override hkcu");
	guard.write_channel_names(&["smoke"]).expect("write channel names");
	drop(guard);
}

#[test]
fn fake_virtual_channel_records_writes() {
	let (chan, state) = common::FakeVirtualChannel::new();
	let payload = b"abc";
	// SAFETY: `payload` holds the passed number of readable bytes; the fake only reads them.
	unsafe { chan.Write(u32::try_from(payload.len()).unwrap(), payload.as_ptr().cast_mut(), None) }
		.ok()
		.unwrap();
	assert_eq!(state.snapshot_writes(), [payload]);
}
