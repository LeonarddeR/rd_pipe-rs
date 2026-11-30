pub mod Windows {
	pub mod Win32 {
		#[inline]
		pub unsafe fn CancelIoEx(
			hfile: HANDLE,
			lpoverlapped: Option<*const OVERLAPPED>,
		) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn CancelIoEx(hfile : HANDLE, lpoverlapped : *const OVERLAPPED) -> windows_core::BOOL);
			unsafe { CancelIoEx(hfile, lpoverlapped.unwrap_or(core::mem::zeroed()) as _) }
		}
		#[inline]
		pub unsafe fn ConnectNamedPipe(
			hnamedpipe: HANDLE,
			lpoverlapped: Option<*mut OVERLAPPED>,
		) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn ConnectNamedPipe(hnamedpipe : HANDLE, lpoverlapped : *mut OVERLAPPED) -> windows_core::BOOL);
			unsafe {
				ConnectNamedPipe(hnamedpipe, lpoverlapped.unwrap_or(core::mem::zeroed()) as _)
			}
		}
		#[inline]
		pub unsafe fn ConvertSidToStringSidW(
			sid: PSID,
			stringsid: *mut windows_core::PWSTR,
		) -> windows_core::BOOL {
			windows_core::link!("advapi32.dll" "system" fn ConvertSidToStringSidW(sid : PSID, stringsid : *mut windows_core::PWSTR) -> windows_core::BOOL);
			unsafe { ConvertSidToStringSidW(sid, stringsid as _) }
		}
		#[inline]
		pub unsafe fn ConvertStringSecurityDescriptorToSecurityDescriptorW<P0>(
			stringsecuritydescriptor: P0,
			stringsdrevision: u32,
			securitydescriptor: *mut PSECURITY_DESCRIPTOR,
			securitydescriptorsize: Option<*mut u32>,
		) -> windows_core::BOOL
		where
			P0: windows_core::Param<windows_core::PCWSTR>,
		{
			windows_core::link!("advapi32.dll" "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(stringsecuritydescriptor : windows_core::PCWSTR, stringsdrevision : u32, securitydescriptor : *mut PSECURITY_DESCRIPTOR, securitydescriptorsize : *mut u32) -> windows_core::BOOL);
			unsafe {
				ConvertStringSecurityDescriptorToSecurityDescriptorW(
					stringsecuritydescriptor.param().abi(),
					stringsdrevision,
					securitydescriptor as _,
					securitydescriptorsize.unwrap_or(core::mem::zeroed()) as _,
				)
			}
		}
		#[inline]
		pub unsafe fn CreateEventW<P3>(
			lpeventattributes: Option<*const SECURITY_ATTRIBUTES>,
			bmanualreset: bool,
			binitialstate: bool,
			lpname: P3,
		) -> HANDLE
		where
			P3: windows_core::Param<windows_core::PCWSTR>,
		{
			windows_core::link!("kernel32.dll" "system" fn CreateEventW(lpeventattributes : *const SECURITY_ATTRIBUTES, bmanualreset : windows_core::BOOL, binitialstate : windows_core::BOOL, lpname : windows_core::PCWSTR) -> HANDLE);
			unsafe {
				CreateEventW(
					lpeventattributes.unwrap_or(core::mem::zeroed()) as _,
					bmanualreset.into(),
					binitialstate.into(),
					lpname.param().abi(),
				)
			}
		}
		#[inline]
		pub unsafe fn CreateNamedPipeW<P0>(
			lpname: P0,
			dwopenmode: u32,
			dwpipemode: u32,
			nmaxinstances: u32,
			noutbuffersize: u32,
			ninbuffersize: u32,
			ndefaulttimeout: u32,
			lpsecurityattributes: Option<*const SECURITY_ATTRIBUTES>,
		) -> HANDLE
		where
			P0: windows_core::Param<windows_core::PCWSTR>,
		{
			windows_core::link!("kernel32.dll" "system" fn CreateNamedPipeW(lpname : windows_core::PCWSTR, dwopenmode : u32, dwpipemode : u32, nmaxinstances : u32, noutbuffersize : u32, ninbuffersize : u32, ndefaulttimeout : u32, lpsecurityattributes : *const SECURITY_ATTRIBUTES) -> HANDLE);
			unsafe {
				CreateNamedPipeW(
					lpname.param().abi(),
					dwopenmode,
					dwpipemode,
					nmaxinstances,
					noutbuffersize,
					ninbuffersize,
					ndefaulttimeout,
					lpsecurityattributes.unwrap_or(core::mem::zeroed()) as _,
				)
			}
		}
		#[inline]
		pub unsafe fn DisconnectNamedPipe(hnamedpipe: HANDLE) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn DisconnectNamedPipe(hnamedpipe : HANDLE) -> windows_core::BOOL);
			unsafe { DisconnectNamedPipe(hnamedpipe) }
		}
		#[inline]
		pub unsafe fn GetCurrentProcess() -> HANDLE {
			windows_core::link!("kernel32.dll" "system" fn GetCurrentProcess() -> HANDLE);
			unsafe { GetCurrentProcess() }
		}
		#[inline]
		pub unsafe fn GetOverlappedResult(
			hfile: HANDLE,
			lpoverlapped: *const OVERLAPPED,
			lpnumberofbytestransferred: *mut u32,
			bwait: bool,
		) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn GetOverlappedResult(hfile : HANDLE, lpoverlapped : *const OVERLAPPED, lpnumberofbytestransferred : *mut u32, bwait : windows_core::BOOL) -> windows_core::BOOL);
			unsafe {
				GetOverlappedResult(
					hfile,
					lpoverlapped,
					lpnumberofbytestransferred as _,
					bwait.into(),
				)
			}
		}
		#[inline]
		pub unsafe fn GetTokenInformation(
			tokenhandle: HANDLE,
			tokeninformationclass: TOKEN_INFORMATION_CLASS,
			tokeninformation: Option<*mut core::ffi::c_void>,
			tokeninformationlength: u32,
			returnlength: *mut u32,
		) -> windows_core::BOOL {
			windows_core::link!("advapi32.dll" "system" fn GetTokenInformation(tokenhandle : HANDLE, tokeninformationclass : TOKEN_INFORMATION_CLASS, tokeninformation : *mut core::ffi::c_void, tokeninformationlength : u32, returnlength : *mut u32) -> windows_core::BOOL);
			unsafe {
				GetTokenInformation(
					tokenhandle,
					tokeninformationclass,
					tokeninformation.unwrap_or(core::mem::zeroed()) as _,
					tokeninformationlength,
					returnlength as _,
				)
			}
		}
		#[inline]
		pub unsafe fn LocalFree(hmem: HLOCAL) -> HLOCAL {
			windows_core::link!("kernel32.dll" "system" fn LocalFree(hmem : HLOCAL) -> HLOCAL);
			unsafe { LocalFree(hmem) }
		}
		#[inline]
		pub unsafe fn OpenProcessToken(
			processhandle: HANDLE,
			desiredaccess: u32,
			tokenhandle: *mut HANDLE,
		) -> windows_core::BOOL {
			windows_core::link!("advapi32.dll" "system" fn OpenProcessToken(processhandle : HANDLE, desiredaccess : u32, tokenhandle : *mut HANDLE) -> windows_core::BOOL);
			unsafe { OpenProcessToken(processhandle, desiredaccess, tokenhandle as _) }
		}
		#[inline]
		pub unsafe fn ReadFile(
			hfile: HANDLE,
			lpbuffer: Option<*mut core::ffi::c_void>,
			nnumberofbytestoread: u32,
			lpnumberofbytesread: Option<*mut u32>,
			lpoverlapped: Option<*mut OVERLAPPED>,
		) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn ReadFile(hfile : HANDLE, lpbuffer : *mut core::ffi::c_void, nnumberofbytestoread : u32, lpnumberofbytesread : *mut u32, lpoverlapped : *mut OVERLAPPED) -> windows_core::BOOL);
			unsafe {
				ReadFile(
					hfile,
					lpbuffer.unwrap_or(core::mem::zeroed()) as _,
					nnumberofbytestoread,
					lpnumberofbytesread.unwrap_or(core::mem::zeroed()) as _,
					lpoverlapped.unwrap_or(core::mem::zeroed()) as _,
				)
			}
		}
		#[inline]
		pub unsafe fn SetEvent(hevent: HANDLE) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn SetEvent(hevent : HANDLE) -> windows_core::BOOL);
			unsafe { SetEvent(hevent) }
		}
		#[inline]
		pub unsafe fn WaitForMultipleObjects(
			lphandles: &[HANDLE],
			bwaitall: bool,
			dwmilliseconds: u32,
		) -> u32 {
			windows_core::link!("kernel32.dll" "system" fn WaitForMultipleObjects(ncount : u32, lphandles : *const HANDLE, bwaitall : windows_core::BOOL, dwmilliseconds : u32) -> u32);
			unsafe {
				WaitForMultipleObjects(
					lphandles.len().try_into().unwrap(),
					lphandles.as_ptr(),
					bwaitall.into(),
					dwmilliseconds,
				)
			}
		}
		#[inline]
		pub unsafe fn WaitForSingleObject(hhandle: HANDLE, dwmilliseconds: u32) -> u32 {
			windows_core::link!("kernel32.dll" "system" fn WaitForSingleObject(hhandle : HANDLE, dwmilliseconds : u32) -> u32);
			unsafe { WaitForSingleObject(hhandle, dwmilliseconds) }
		}
		#[inline]
		pub unsafe fn WriteFile(
			hfile: HANDLE,
			lpbuffer: Option<*const core::ffi::c_void>,
			nnumberofbytestowrite: u32,
			lpnumberofbyteswritten: Option<*mut u32>,
			lpoverlapped: Option<*mut OVERLAPPED>,
		) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn WriteFile(hfile : HANDLE, lpbuffer : *const core::ffi::c_void, nnumberofbytestowrite : u32, lpnumberofbyteswritten : *mut u32, lpoverlapped : *mut OVERLAPPED) -> windows_core::BOOL);
			unsafe {
				WriteFile(
					hfile,
					lpbuffer.unwrap_or(core::mem::zeroed()) as _,
					nnumberofbytestowrite,
					lpnumberofbyteswritten.unwrap_or(core::mem::zeroed()) as _,
					lpoverlapped.unwrap_or(core::mem::zeroed()) as _,
				)
			}
		}
		pub const ERROR_BROKEN_PIPE: i32 = 109;
		pub const ERROR_IO_PENDING: i32 = 997;
		pub const ERROR_NOT_FOUND: i32 = 1168;
		pub const ERROR_NO_DATA: i32 = 232;
		pub const ERROR_OPERATION_ABORTED: i32 = 995;
		pub const ERROR_PIPE_CONNECTED: i32 = 535;
		pub const ERROR_PIPE_NOT_CONNECTED: i32 = 233;
		pub const E_UNEXPECTED: windows_core::HRESULT = windows_core::HRESULT(0x8000FFFF_u32 as _);
		pub const FILE_FLAG_FIRST_PIPE_INSTANCE: i32 = 524288;
		pub const FILE_FLAG_OVERLAPPED: i32 = 1073741824;
		#[repr(transparent)]
		#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
		pub struct HANDLE(pub *mut core::ffi::c_void);
		pub type HLOCAL = HANDLE;
		pub const INFINITE: u32 = 4294967295;
		#[repr(C)]
		#[derive(Clone, Copy)]
		pub struct OVERLAPPED {
			pub Internal: usize,
			pub InternalHigh: usize,
			pub Anonymous: OVERLAPPED_0,
			pub hEvent: HANDLE,
		}
		impl Default for OVERLAPPED {
			fn default() -> Self {
				unsafe { core::mem::zeroed() }
			}
		}
		#[repr(C)]
		#[derive(Clone, Copy)]
		pub union OVERLAPPED_0 {
			pub Anonymous: OVERLAPPED_0_0,
			pub Pointer: *mut core::ffi::c_void,
		}
		impl Default for OVERLAPPED_0 {
			fn default() -> Self {
				unsafe { core::mem::zeroed() }
			}
		}
		#[repr(C)]
		#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
		pub struct OVERLAPPED_0_0 {
			pub Offset: u32,
			pub OffsetHigh: u32,
		}
		pub const PIPE_ACCESS_DUPLEX: i32 = 3;
		pub const PIPE_READMODE_BYTE: i32 = 0;
		pub const PIPE_TYPE_BYTE: i32 = 0;
		pub const PIPE_WAIT: i32 = 0;
		#[repr(transparent)]
		#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
		pub struct PSECURITY_DESCRIPTOR(pub *mut core::ffi::c_void);
		#[repr(transparent)]
		#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
		pub struct PSID(pub *mut core::ffi::c_void);
		pub const SDDL_REVISION_1: i32 = 1;
		#[repr(C)]
		#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
		pub struct SECURITY_ATTRIBUTES {
			pub nLength: u32,
			pub lpSecurityDescriptor: *mut core::ffi::c_void,
			pub bInheritHandle: windows_core::BOOL,
		}
		pub const SE_GROUP_LOGON_ID: u32 = 3221225472;
		#[repr(C)]
		#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
		pub struct SID_AND_ATTRIBUTES {
			pub Sid: PSID,
			pub Attributes: u32,
		}
		#[repr(C)]
		#[derive(Clone, Copy, Debug, Eq, PartialEq)]
		pub struct TOKEN_GROUPS {
			pub GroupCount: u32,
			pub Groups: [SID_AND_ATTRIBUTES; 1],
		}
		impl Default for TOKEN_GROUPS {
			fn default() -> Self {
				unsafe { core::mem::zeroed() }
			}
		}
		pub type TOKEN_INFORMATION_CLASS = i32;
		pub const TOKEN_QUERY: i32 = 8;
		pub const TokenGroups: TOKEN_INFORMATION_CLASS = 2;
		pub const WAIT_OBJECT_0: i32 = 0;
		pub const WAIT_TIMEOUT: i32 = 258;
	}
}
