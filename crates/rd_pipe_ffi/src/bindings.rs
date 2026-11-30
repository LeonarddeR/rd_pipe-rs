pub mod Windows {
	pub mod Win32 {
		#[inline]
		pub unsafe fn CoDecrementMTAUsage(cookie: CO_MTA_USAGE_COOKIE) -> windows_core::HRESULT {
			windows_core::link!("ole32.dll" "system" fn CoDecrementMTAUsage(cookie : CO_MTA_USAGE_COOKIE) -> windows_core::HRESULT);
			unsafe { CoDecrementMTAUsage(cookie) }
		}
		#[inline]
		pub unsafe fn CoIncrementMTAUsage(
			pcookie: *mut CO_MTA_USAGE_COOKIE,
		) -> windows_core::HRESULT {
			windows_core::link!("ole32.dll" "system" fn CoIncrementMTAUsage(pcookie : *mut CO_MTA_USAGE_COOKIE) -> windows_core::HRESULT);
			unsafe { CoIncrementMTAUsage(pcookie as _) }
		}
		#[inline]
		pub unsafe fn DisableThreadLibraryCalls(hlibmodule: HMODULE) -> windows_core::BOOL {
			windows_core::link!("kernel32.dll" "system" fn DisableThreadLibraryCalls(hlibmodule : HMODULE) -> windows_core::BOOL);
			unsafe { DisableThreadLibraryCalls(hlibmodule) }
		}
		#[inline]
		pub unsafe fn GetModuleFileNameW(
			hmodule: Option<HMODULE>,
			lpfilename: windows_core::PWSTR,
			nsize: DWORD,
		) -> DWORD {
			windows_core::link!("kernel32.dll" "system" fn GetModuleFileNameW(hmodule : HMODULE, lpfilename : windows_core::PWSTR, nsize : DWORD) -> DWORD);
			unsafe {
				GetModuleFileNameW(hmodule.unwrap_or(core::mem::zeroed()) as _, lpfilename, nsize)
			}
		}
		#[inline]
		pub unsafe fn GetModuleHandleExW<P1>(
			dwflags: DWORD,
			lpmodulename: P1,
			phmodule: *mut HMODULE,
		) -> windows_core::BOOL
		where
			P1: windows_core::Param<windows_core::PCWSTR>,
		{
			windows_core::link!("kernel32.dll" "system" fn GetModuleHandleExW(dwflags : DWORD, lpmodulename : windows_core::PCWSTR, phmodule : *mut HMODULE) -> windows_core::BOOL);
			unsafe { GetModuleHandleExW(dwflags, lpmodulename.param().abi(), phmodule as _) }
		}
		pub type BYTE = u8;
		pub const CLASS_E_CLASSNOTAVAILABLE: windows_core::HRESULT =
			windows_core::HRESULT(0x80040111_u32 as _);
		pub const CLASS_E_NOAGGREGATION: windows_core::HRESULT =
			windows_core::HRESULT(0x80040110_u32 as _);
		pub type CO_MTA_USAGE_COOKIE = *mut CO_MTA_USAGE_COOKIE__;
		#[repr(C, packed(8))]
		#[derive(Clone, Copy, Default)]
		pub struct CO_MTA_USAGE_COOKIE__ {
			pub unused: i32,
		}
		pub const DLL_PROCESS_ATTACH: i32 = 1;
		pub const DLL_PROCESS_DETACH: i32 = 0;
		pub type DWORD = u32;
		pub const E_INVALIDARG: windows_core::HRESULT = windows_core::HRESULT(0x80070057_u32 as _);
		pub const E_NOINTERFACE: windows_core::HRESULT = windows_core::HRESULT(0x80004002_u32 as _);
		pub const E_POINTER: windows_core::HRESULT = windows_core::HRESULT(0x80004003_u32 as _);
		pub const E_UNEXPECTED: windows_core::HRESULT = windows_core::HRESULT(0x8000FFFF_u32 as _);
		pub const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: i32 = 4;
		pub const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: i32 = 2;
		#[repr(C)]
		#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
		pub struct HINSTANCE__ {
			pub unused: i32,
		}
		pub type HMODULE = *mut HINSTANCE__;
		windows_core::imp::define_interface!(
			IClassFactory,
			IClassFactory_Vtbl,
			0x00000001_0000_0000_c000_000000000046
		);
		windows_core::imp::interface_hierarchy!(IClassFactory, windows_core::IUnknown);
		impl IClassFactory {
			pub unsafe fn CreateInstance<P0, T>(&self, punkouter: P0) -> windows_core::Result<T>
			where
				P0: windows_core::Param<windows_core::IUnknown>,
				T: windows_core::Interface,
			{
				let mut result__ = core::ptr::null_mut();
				unsafe {
					(windows_core::Interface::vtable(self).CreateInstance)(
						windows_core::Interface::as_raw(self),
						punkouter.param().abi(),
						&T::IID,
						&mut result__,
					)
					.and_then(|| windows_core::imp::from_abi(result__))
				}
			}
			pub unsafe fn LockServer(&self, flock: bool) -> windows_core::HRESULT {
				unsafe {
					(windows_core::Interface::vtable(self).LockServer)(
						windows_core::Interface::as_raw(self),
						flock.into(),
					)
				}
			}
		}
		#[repr(C)]
		pub struct IClassFactory_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			pub CreateInstance: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				*mut core::ffi::c_void,
				*const IID,
				*mut *mut core::ffi::c_void,
			) -> windows_core::HRESULT,
			pub LockServer: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				windows_core::BOOL,
			) -> windows_core::HRESULT,
		}
		pub trait IClassFactory_Impl: windows_core::IUnknownImpl {
			fn CreateInstance(
				&self,
				punkouter: windows_core::Ref<windows_core::IUnknown>,
				riid: *const IID,
				ppvobject: *mut *mut core::ffi::c_void,
			) -> windows_core::Result<()>;
			fn LockServer(&self, flock: windows_core::BOOL) -> windows_core::HRESULT;
		}
		impl IClassFactory_Vtbl {
			pub const fn new<Identity: IClassFactory_Impl, const OFFSET: isize>() -> Self {
				unsafe extern "system" fn CreateInstance<
					Identity: IClassFactory_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
					punkouter: *mut core::ffi::c_void,
					riid: *const IID,
					ppvobject: *mut *mut core::ffi::c_void,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IClassFactory_Impl::CreateInstance(
							this,
							core::mem::transmute_copy(&punkouter),
							core::mem::transmute_copy(&riid),
							core::mem::transmute_copy(&ppvobject),
						)
						.into()
					}
				}
				unsafe extern "system" fn LockServer<
					Identity: IClassFactory_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
					flock: windows_core::BOOL,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IClassFactory_Impl::LockServer(this, core::mem::transmute_copy(&flock))
					}
				}
				Self {
					base__: windows_core::IUnknown_Vtbl::new::<Identity, OFFSET>(),
					CreateInstance: CreateInstance::<Identity, OFFSET>,
					LockServer: LockServer::<Identity, OFFSET>,
				}
			}
			pub fn matches(iid: &windows_core::GUID) -> bool {
				iid == &<IClassFactory as windows_core::Interface>::IID
			}
		}
		impl windows_core::RuntimeName for IClassFactory {}
		pub type IID = windows_core::GUID;
		windows_core::imp::define_interface!(
			IPropertyBag,
			IPropertyBag_Vtbl,
			0x55272a00_42cb_11ce_8135_00aa004bb851
		);
		windows_core::imp::interface_hierarchy!(IPropertyBag, windows_core::IUnknown);
		#[repr(C)]
		pub struct IPropertyBag_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			Read: usize,
			Write: usize,
		}
		windows_core::imp::define_interface!(
			IWTSListener,
			IWTSListener_Vtbl,
			0xa1230206_9a39_4d58_8674_cdb4dff4e73b
		);
		windows_core::imp::interface_hierarchy!(IWTSListener, windows_core::IUnknown);
		impl IWTSListener {
			pub unsafe fn GetConfiguration(&self) -> windows_core::Result<IPropertyBag> {
				unsafe {
					let mut result__ = core::mem::zeroed();
					(windows_core::Interface::vtable(self).GetConfiguration)(
						windows_core::Interface::as_raw(self),
						&mut result__,
					)
					.and_then(|| windows_core::imp::from_abi(result__))
				}
			}
		}
		#[repr(C)]
		pub struct IWTSListener_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			pub GetConfiguration: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				*mut *mut core::ffi::c_void,
			) -> windows_core::HRESULT,
		}
		windows_core::imp::define_interface!(
			IWTSListenerCallback,
			IWTSListenerCallback_Vtbl,
			0xa1230203_d6a7_11d8_b9fd_000bdbd1f198
		);
		windows_core::imp::interface_hierarchy!(IWTSListenerCallback, windows_core::IUnknown);
		impl IWTSListenerCallback {
			pub unsafe fn OnNewChannelConnection<P0>(
				&self,
				pchannel: P0,
				data: &windows_core::BSTR,
				pbaccept: *mut windows_core::BOOL,
			) -> windows_core::Result<IWTSVirtualChannelCallback>
			where
				P0: windows_core::Param<IWTSVirtualChannel>,
			{
				unsafe {
					let mut result__ = core::mem::zeroed();
					(windows_core::Interface::vtable(self).OnNewChannelConnection)(
						windows_core::Interface::as_raw(self),
						pchannel.param().abi(),
						core::mem::transmute_copy(data),
						pbaccept as _,
						&mut result__,
					)
					.and_then(|| windows_core::imp::from_abi(result__))
				}
			}
		}
		#[repr(C)]
		pub struct IWTSListenerCallback_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			pub OnNewChannelConnection: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				*mut core::ffi::c_void,
				*mut core::ffi::c_void,
				*mut windows_core::BOOL,
				*mut *mut core::ffi::c_void,
			)
				-> windows_core::HRESULT,
		}
		pub trait IWTSListenerCallback_Impl: windows_core::IUnknownImpl {
			fn OnNewChannelConnection(
				&self,
				pchannel: windows_core::Ref<IWTSVirtualChannel>,
				data: &windows_core::BSTR,
				pbaccept: *mut windows_core::BOOL,
			) -> windows_core::Result<IWTSVirtualChannelCallback>;
		}
		impl IWTSListenerCallback_Vtbl {
			pub const fn new<Identity: IWTSListenerCallback_Impl, const OFFSET: isize>() -> Self {
				unsafe extern "system" fn OnNewChannelConnection<
					Identity: IWTSListenerCallback_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
					pchannel: *mut core::ffi::c_void,
					data: *mut core::ffi::c_void,
					pbaccept: *mut windows_core::BOOL,
					ppcallback: *mut *mut core::ffi::c_void,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						match IWTSListenerCallback_Impl::OnNewChannelConnection(
							this,
							core::mem::transmute_copy(&pchannel),
							&*(&raw const data).cast(),
							core::mem::transmute_copy(&pbaccept),
						) {
							Ok(ok__) => {
								ppcallback.cast::<IWTSVirtualChannelCallback>().write(ok__);
								windows_core::HRESULT(0)
							}
							Err(err) => {
								ppcallback.write_bytes(0, 1);
								err.into()
							}
						}
					}
				}
				Self {
					base__: windows_core::IUnknown_Vtbl::new::<Identity, OFFSET>(),
					OnNewChannelConnection: OnNewChannelConnection::<Identity, OFFSET>,
				}
			}
			pub fn matches(iid: &windows_core::GUID) -> bool {
				iid == &<IWTSListenerCallback as windows_core::Interface>::IID
			}
		}
		impl windows_core::RuntimeName for IWTSListenerCallback {}
		windows_core::imp::define_interface!(
			IWTSPlugin,
			IWTSPlugin_Vtbl,
			0xa1230201_1439_4e62_a414_190d0ac3d40e
		);
		windows_core::imp::interface_hierarchy!(IWTSPlugin, windows_core::IUnknown);
		impl IWTSPlugin {
			pub unsafe fn Initialize<P0>(&self, pchannelmgr: P0) -> windows_core::HRESULT
			where
				P0: windows_core::Param<IWTSVirtualChannelManager>,
			{
				unsafe {
					(windows_core::Interface::vtable(self).Initialize)(
						windows_core::Interface::as_raw(self),
						pchannelmgr.param().abi(),
					)
				}
			}
			pub unsafe fn Connected(&self) -> windows_core::HRESULT {
				unsafe {
					(windows_core::Interface::vtable(self).Connected)(
						windows_core::Interface::as_raw(self),
					)
				}
			}
			pub unsafe fn Disconnected(&self, dwdisconnectcode: DWORD) -> windows_core::HRESULT {
				unsafe {
					(windows_core::Interface::vtable(self).Disconnected)(
						windows_core::Interface::as_raw(self),
						dwdisconnectcode,
					)
				}
			}
			pub unsafe fn Terminated(&self) -> windows_core::HRESULT {
				unsafe {
					(windows_core::Interface::vtable(self).Terminated)(
						windows_core::Interface::as_raw(self),
					)
				}
			}
		}
		#[repr(C)]
		pub struct IWTSPlugin_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			pub Initialize: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				*mut core::ffi::c_void,
			) -> windows_core::HRESULT,
			pub Connected:
				unsafe extern "system" fn(*mut core::ffi::c_void) -> windows_core::HRESULT,
			pub Disconnected:
				unsafe extern "system" fn(*mut core::ffi::c_void, DWORD) -> windows_core::HRESULT,
			pub Terminated:
				unsafe extern "system" fn(*mut core::ffi::c_void) -> windows_core::HRESULT,
		}
		pub trait IWTSPlugin_Impl: windows_core::IUnknownImpl {
			fn Initialize(
				&self,
				pchannelmgr: windows_core::Ref<IWTSVirtualChannelManager>,
			) -> windows_core::HRESULT;
			fn Connected(&self) -> windows_core::HRESULT;
			fn Disconnected(&self, dwdisconnectcode: DWORD) -> windows_core::HRESULT;
			fn Terminated(&self) -> windows_core::HRESULT;
		}
		impl IWTSPlugin_Vtbl {
			pub const fn new<Identity: IWTSPlugin_Impl, const OFFSET: isize>() -> Self {
				unsafe extern "system" fn Initialize<
					Identity: IWTSPlugin_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
					pchannelmgr: *mut core::ffi::c_void,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IWTSPlugin_Impl::Initialize(this, core::mem::transmute_copy(&pchannelmgr))
					}
				}
				unsafe extern "system" fn Connected<
					Identity: IWTSPlugin_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IWTSPlugin_Impl::Connected(this)
					}
				}
				unsafe extern "system" fn Disconnected<
					Identity: IWTSPlugin_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
					dwdisconnectcode: DWORD,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IWTSPlugin_Impl::Disconnected(
							this,
							core::mem::transmute_copy(&dwdisconnectcode),
						)
					}
				}
				unsafe extern "system" fn Terminated<
					Identity: IWTSPlugin_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IWTSPlugin_Impl::Terminated(this)
					}
				}
				Self {
					base__: windows_core::IUnknown_Vtbl::new::<Identity, OFFSET>(),
					Initialize: Initialize::<Identity, OFFSET>,
					Connected: Connected::<Identity, OFFSET>,
					Disconnected: Disconnected::<Identity, OFFSET>,
					Terminated: Terminated::<Identity, OFFSET>,
				}
			}
			pub fn matches(iid: &windows_core::GUID) -> bool {
				iid == &<IWTSPlugin as windows_core::Interface>::IID
			}
		}
		impl windows_core::RuntimeName for IWTSPlugin {}
		windows_core::imp::define_interface!(
			IWTSVirtualChannel,
			IWTSVirtualChannel_Vtbl,
			0xa1230207_d6a7_11d8_b9fd_000bdbd1f198
		);
		windows_core::imp::interface_hierarchy!(IWTSVirtualChannel, windows_core::IUnknown);
		impl IWTSVirtualChannel {
			pub unsafe fn Write<P2>(
				&self,
				cbsize: ULONG,
				pbuffer: *mut BYTE,
				preserved: P2,
			) -> windows_core::HRESULT
			where
				P2: windows_core::Param<windows_core::IUnknown>,
			{
				unsafe {
					(windows_core::Interface::vtable(self).Write)(
						windows_core::Interface::as_raw(self),
						cbsize,
						pbuffer,
						preserved.param().abi(),
					)
				}
			}
			pub unsafe fn Close(&self) -> windows_core::HRESULT {
				unsafe {
					(windows_core::Interface::vtable(self).Close)(windows_core::Interface::as_raw(
						self,
					))
				}
			}
		}
		#[repr(C)]
		pub struct IWTSVirtualChannel_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			pub Write: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				ULONG,
				*mut BYTE,
				*mut core::ffi::c_void,
			) -> windows_core::HRESULT,
			pub Close: unsafe extern "system" fn(*mut core::ffi::c_void) -> windows_core::HRESULT,
		}
		windows_core::imp::define_interface!(
			IWTSVirtualChannelCallback,
			IWTSVirtualChannelCallback_Vtbl,
			0xa1230204_d6a7_11d8_b9fd_000bdbd1f198
		);
		windows_core::imp::interface_hierarchy!(IWTSVirtualChannelCallback, windows_core::IUnknown);
		impl IWTSVirtualChannelCallback {
			pub unsafe fn OnDataReceived(
				&self,
				cbsize: ULONG,
				pbuffer: *mut BYTE,
			) -> windows_core::HRESULT {
				unsafe {
					(windows_core::Interface::vtable(self).OnDataReceived)(
						windows_core::Interface::as_raw(self),
						cbsize,
						pbuffer,
					)
				}
			}
			pub unsafe fn OnClose(&self) -> windows_core::HRESULT {
				unsafe {
					(windows_core::Interface::vtable(self).OnClose)(
						windows_core::Interface::as_raw(self),
					)
				}
			}
		}
		#[repr(C)]
		pub struct IWTSVirtualChannelCallback_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			pub OnDataReceived: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				ULONG,
				*mut BYTE,
			) -> windows_core::HRESULT,
			pub OnClose: unsafe extern "system" fn(*mut core::ffi::c_void) -> windows_core::HRESULT,
		}
		pub trait IWTSVirtualChannelCallback_Impl: windows_core::IUnknownImpl {
			fn OnDataReceived(&self, cbsize: ULONG, pbuffer: *mut BYTE) -> windows_core::HRESULT;
			fn OnClose(&self) -> windows_core::HRESULT;
		}
		impl IWTSVirtualChannelCallback_Vtbl {
			pub const fn new<Identity: IWTSVirtualChannelCallback_Impl, const OFFSET: isize>()
			-> Self {
				unsafe extern "system" fn OnDataReceived<
					Identity: IWTSVirtualChannelCallback_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
					cbsize: ULONG,
					pbuffer: *mut BYTE,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IWTSVirtualChannelCallback_Impl::OnDataReceived(
							this,
							core::mem::transmute_copy(&cbsize),
							core::mem::transmute_copy(&pbuffer),
						)
					}
				}
				unsafe extern "system" fn OnClose<
					Identity: IWTSVirtualChannelCallback_Impl,
					const OFFSET: isize,
				>(
					this: *mut core::ffi::c_void,
				) -> windows_core::HRESULT {
					unsafe {
						let this: &Identity =
							&*((this as *const *const ()).offset(OFFSET) as *const Identity);
						IWTSVirtualChannelCallback_Impl::OnClose(this)
					}
				}
				Self {
					base__: windows_core::IUnknown_Vtbl::new::<Identity, OFFSET>(),
					OnDataReceived: OnDataReceived::<Identity, OFFSET>,
					OnClose: OnClose::<Identity, OFFSET>,
				}
			}
			pub fn matches(iid: &windows_core::GUID) -> bool {
				iid == &<IWTSVirtualChannelCallback as windows_core::Interface>::IID
			}
		}
		impl windows_core::RuntimeName for IWTSVirtualChannelCallback {}
		windows_core::imp::define_interface!(
			IWTSVirtualChannelManager,
			IWTSVirtualChannelManager_Vtbl,
			0xa1230205_d6a7_11d8_b9fd_000bdbd1f198
		);
		windows_core::imp::interface_hierarchy!(IWTSVirtualChannelManager, windows_core::IUnknown);
		impl IWTSVirtualChannelManager {
			pub unsafe fn CreateListener<P2>(
				&self,
				pszchannelname: *const i8,
				uflags: ULONG,
				plistenercallback: P2,
			) -> windows_core::Result<IWTSListener>
			where
				P2: windows_core::Param<IWTSListenerCallback>,
			{
				unsafe {
					let mut result__ = core::mem::zeroed();
					(windows_core::Interface::vtable(self).CreateListener)(
						windows_core::Interface::as_raw(self),
						pszchannelname,
						uflags,
						plistenercallback.param().abi(),
						&mut result__,
					)
					.and_then(|| windows_core::imp::from_abi(result__))
				}
			}
		}
		#[repr(C)]
		pub struct IWTSVirtualChannelManager_Vtbl {
			pub base__: windows_core::IUnknown_Vtbl,
			pub CreateListener: unsafe extern "system" fn(
				*mut core::ffi::c_void,
				*const i8,
				ULONG,
				*mut core::ffi::c_void,
				*mut *mut core::ffi::c_void,
			) -> windows_core::HRESULT,
		}
		pub const S_OK: windows_core::HRESULT = windows_core::HRESULT(0x0_u32 as _);
		pub type ULONG = u32;
		pub const UNICODE_STRING_MAX_CHARS: i32 = 32767;
	}
}
