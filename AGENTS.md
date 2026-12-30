# AGENTS.md

This file provides guidance to coding agents when working with code in this repository.

## Project

`rd_pipe` is a Windows-only Rust DLL (`rd_pipe.dll`, built as `cdylib` + `staticlib`). It implements the Windows Remote Desktop Services **Dynamic Virtual Channel (DVC) client-side COM server** and bridges each DVC to a **named pipe**, so non-native consumers (Python, C#, etc.) can read/write virtual-channel data without implementing COM themselves.

The DLL is loaded into the RDP/Citrix client process and registered as an in-proc COM server (CLSID `{D1F74DC7-9FDE-45BE-9251-FA72D4064DA3}`).

## Build & Test

Windows + MSVC toolchain required. Cross-platform builds fail (`windows-core` is Windows-only). MSRV is `1.98` (`rust-version` in the root `Cargo.toml`), set by the arm64ec requirement below and enforced for every target.

The repo is a Cargo workspace. Its `default-members` are two crates:

- `crates/rd_pipe_core` holds the logic: the channel-to-pipe `Bridge`, registration and registry settings.
- `crates/rd_pipe_ffi` builds `rd_pipe.dll` (`[lib] name = "rd_pipe"`). It holds the DLL exports and the COM plugin interfaces, and translates them into `rd_pipe_core` calls.

`crates/rd_pipe_bindgen` regenerates the bindings. It is a workspace member outside `default-members`, so plain `cargo build` and `cargo test` skip it (see Bindings below). Common package metadata, dependency versions and the release profile live in the root `Cargo.toml`.

```
cargo build                                        # debug
cargo build --release --target x86_64-pc-windows-msvc
cargo test --all-features                          # all tests, incl. mocked-pipe tests (test-util)
cargo test -p rd_pipe_core --lib overlapped        # one module
cargo test -- --nocapture                          # show println!/trace
cargo fmt --all -- --check                         # CI style check
cargo bindgen                                      # regenerate the three bindings.rs files
```

CI matrix targets: `i686`, `x86_64`, `aarch64`, `arm64ec` — all `*-pc-windows-msvc`. Citrix registration code (`registration::add_citrix`/`remove_citrix`) is `#[cfg(target_arch = "x86")]` only.

Lints: `[workspace.lints]` in the root `Cargo.toml` is the Microsoft Pragmatic Rust Guidelines table (M-STATIC-VERIFICATION), inherited by every workspace crate; its only opt-out is `multiple_crate_versions`. Override a lint for one item with `#[expect(..., reason = "...")]`, never `#[allow]` (M-LINT-OVERRIDE-EXPECT). The one exception is `rd_pipe_ffi`'s shared `tests/common` module, which keeps `#![allow(dead_code)]`: each test binary uses a different subset of it, so an `expect` would go unfulfilled in some. Modules that use windows-core's `#[implement]` carry a module-level `#![expect]` for `inline_always`, which its expansions trigger; an item-level `expect` does not reach it. Every `unsafe` block carries a `// SAFETY:` comment that states the invariants it relies on. CI gates on `Clippy` (`-D warnings`, all targets and features) and `Check feature combinations` (cargo-hack feature powerset); `Check unused dependencies` (cargo-udeps on stable with `RUSTC_BOOTSTRAP=1`) reports without gating.

## Bindings (windows-rs 0.101)

Runtime dependencies on windows-rs are `windows-core` and `windows-registry` only; the `windows` umbrella crate is not used. Every Win32 function, constant, struct and COM interface the crates touch comes from generated, committed `windows-bindgen` output: `crates/rd_pipe_core/src/bindings.rs` (pipe, event and security APIs), `crates/rd_pipe_ffi/src/bindings.rs` (COM plugin interfaces, DLL entry APIs) and `crates/rd_pipe_ffi/tests/common/bindings.rs` (integration tests). Never edit these files by hand.

- `crates/rd_pipe_bindgen` is a workspace member outside `default-members`. It shares the workspace lockfile, lints and cargo-deny configuration. Its metadata comes from the published `windows-default` crate. `cargo bindgen` (alias in `.cargo/config.toml`) runs it from the repo root; it reads the command files `core.txt`, `ffi.txt` and `tests.txt` in `crates/rd_pipe_bindgen` (`--out`, `--full`, `--modules`, `--implement`, `--filter`). To use a new API, add its name to the `--filter` list and rerun. Interfaces the crate implements must be listed under `--implement` with their fully qualified name (`Windows.Win32.IWTSPlugin`); a bare name silently emits no `_Impl` trait.
- `--modules` gives the namespaced layout, so paths read `crate::bindings::Windows::Win32::CreateNamedPipeW`. `--full` adds the wrapper functions. Without it, functions are only raw `link!` declarations.
- The three `mod bindings;` declarations each carry `#[expect(...)]` for the lints their generated file triggers and no others, among them Win32 naming, `missing_debug_implementations`, pedantic pointer, cast and literal lints, `clippy::transmute_ptr_to_ptr` for COM interfaces, `clippy::too_many_arguments` for `CreateNamedPipeW`, `clippy::undocumented_unsafe_blocks` in all three and `trivial_numeric_casts` in the test bindings. When a regeneration changes that set, clippy reports an unfulfilled expectation or a new warning; adjust the list rather than widening it to `clippy::all`.
- Generated shapes follow the SDK headers:
  - Functions return raw `BOOL`, `HANDLE` or `DWORD`. Use `.ok()?`, or check the documented sentinel and then call `Error::from_thread()`.
  - Parameters use header typedefs such as `DWORD`, `LPVOID` and `LPOVERLAPPED`.
  - Handles such as `HANDLE`, `HMODULE` and `HKEY` are raw pointer aliases. `as_raw_handle()` passes straight through.
  - Most constants are `i32` and get cast at the call site. `WAIT_OBJECT_0` is an `NTSTATUS`, so `overlapped.rs` matches an `i32` copy of it.
  - Win32 error codes convert through `WIN32_ERROR(code as u32)`.
  - COM methods without a `[retval]` return `HRESULT`, in `_Impl` traits too. Implementations build a `Result` and convert it with `.into()`. A `[retval]` out parameter becomes the `Ok` value, as with `OnNewChannelConnection`.
  - `[in]` buffers declared without `const`, such as the one `IWTSVirtualChannel::Write` takes, are `*mut`. Callers pass `cast_mut()`.
  - Kernel handles live in `std::os::windows::io::OwnedHandle`. `LocalAlloc` memory lives in the private `LocalMem` guard of `rd_pipe_core`'s `security.rs`.
- CI job `Check generated bindings` reruns the tool and fails on a diff. `security-audit.yml` runs cargo-deny once, for the whole workspace including the tool.
- A new stable rustfmt can change the layout of the generated files, so `cargo fmt --check` fails. Rerun `cargo bindgen`; it formats with the installed rustfmt.

## ARM64X merged DLL (`arm64x/build_merged.ps1`)

The `aarch64` + `arm64ec` staticlibs are linked into one ARM64X (hybrid) DLL by `arm64x/build_merged.ps1`, using **MSVC link.exe** (`/machine:arm64x`, discovered via vswhere) and `llvm-readobj` from the active rustc toolchain (needs the `llvm-tools` component). Per-arch export tables are generated on the fly from each DLL via `llvm-readobj --coff-exports`.

**Why MSVC link.exe, not rust-lld (`lld-link.exe`)**: lld corrupts the EC view's TLS directory (`_tls_used`/`_tls_index`/TLS-callback table) when merging two full Rust staticlibs into one ARM64X image, causing `fatal runtime error: the System allocator may not use TLS with destructors` (0xc0000409) on the EC view at test time. MSVC link.exe handles the ARM64X TLS merge correctly.

One hard requirement:

- **Toolchain must be at least `1.98.0` (was `beta`, before that `nightly`).** `arm64ec` staticlibs built on a toolchain *without* the TLS-destructors→FLS fix (rust-lang/rust#148799) crash at `0xc0000096` when an ARM64X DLL is loaded from an x64 process on ARM64 Windows (rust-lang/rust#145154). The fix landed in nightly `1.98.0` (2026-06-03) and rode the train through `beta` (`1.98.0-beta.4`, verified 2026-07-17: beta contains merge `9c963eec`; arm64ec EC-view tests pass 15/15 on a `windows-11-arm` host) into stable `1.98.0`. CI therefore uses `stable` for every target. The `Test (arm64x-on-arm64ec)` job is the gate; it only runs on the `windows-11-arm` runner.

Link recipe (dynamic CRT, MSVC link.exe):
- Both per-arch staticlibs as explicit inputs (`rd_pipe.lib` arm64 + arm64ec)
- `main_res.res`, the version information that `crates/rd_pipe_ffi/build.rs` compiles. The staticlibs do not contain it.
- `arm64\vcruntime.lib` + `arm64\msvcrt.lib` (arm64 MSVC CRT libs serve both views; arm64\msvcrt.lib provides `__icall_helper_arm64ec` for the EC view's raw_dylib import stubs)
- `um\arm64\{kernel32,ntdll,userenv,ws2_32,dbghelp,synchronization}` + `um\x64\{same}` + `um\x64\softintrin.lib`. This set mirrors `rustc --print native-static-libs`; std added `synchronization` in Rust 1.100.
- `/LIBPATH:` for MSVC arm64+x64 and SDK ucrt/um arm64+x64 dirs (resolves `.drectve /defaultlib:` entries without vcvars)
- `/force:multiple` resolves duplicate `DllMain` (arm64 + arm64ec each define it, plus msvcrt's stub); msvcrt's stub wins but correctly chains through `_pRawDllMain` → user DllMain
- No SDK version constraint (both 26100 and 28000 work)

The script can be exercised on a Windows ARM64 host: build both staticlibs+DLLs (`cargo build --release --target {aarch64,arm64ec}-pc-windows-msvc`), run the script, then validate the merged DLL with `RD_PIPE_DLL_PATH=<dll> cargo nextest run --target {aarch64,arm64ec}-pc-windows-msvc -E 'binary(dll_smoke) or binary(dvc_emulation)'`.

## Registration (DllInstall)

`regsvr32 /i:"<flags> <ChannelName1> <ChannelName2> ..." rd_pipe.dll` drives registration via `DllInstall`. Flag chars parsed from arg[0]:

- `c` — COM in-proc server (requires channel names as remaining args)
- `r` — RDP/MSTS Add-In registration
- `x` — Citrix (x86 only)
- `m` — write to `HKLM` instead of `HKCU`

Uninstall: `regsvr32 /u /i:"<flags>"`. `rd_pipe_core::registration::Flags::parse` reads the flags (`CMD_*` constants in `crates/rd_pipe_core/src/registration.rs`).

Log level read from `HKCU\...\CLSID\{...}\LogLevel` (fallback HKLM) via `rd_pipe_core::config::log_level`, values 1–5 → tracing `Level`. Logs written to `%TEMP%\RdPipe.log`. Logging starts on the first `DllGetClassObject`, `VirtualChannelGetInstance` or `DllInstall` call (`init_logging`), not in `DllMain`, which holds the loader lock.

Logging follows M-LOG-STRUCTURED: every event is an `event!` with `name: "<component>.<operation>.<state>"`, named fields (OpenTelemetry names such as `error.message`, `file.name` and `host.arch` where one exists) and a `{{field}}` message template. Use `event!`, not `trace!`/`debug!`: the level macros reject `name:` combined with dotted field names. The fmt subscriber drops fields whose names start with `log.` (its `tracing-log` feature), so no field uses that prefix. Panic messages are logged with `?`, so a multi-line message stays on one line. SIDs, the pipe SDDL and full DLL paths are never logged; the `logon_sid_stays_out_of_logs` test in `rd_pipe_core`'s `security` module guards the SID.

## Architecture

Entry points live in `crates/rd_pipe_ffi/src/lib.rs`: `DllMain` (disables thread library calls), `DllGetClassObject` (hand out `ClassFactory`), `VirtualChannelGetInstance` (hand out a `Plugin` to clients that load the DLL by path, such as IronRDP), `DllInstall` (registry setup through `rd_pipe_core::registration`). `rd_pipe_ffi` only translates between COM and `rd_pipe_core`; the pipe logic lives in `rd_pipe_core`'s `Bridge`. No async runtime — all pipe IO is overlapped Win32 on dedicated `std::thread`s.

Call flow inside an RDS client:

1. RDS loads DLL, calls `DllGetClassObject` for `rd_pipe_core::CLSID`.
2. `class_factory::ClassFactory::CreateInstance` returns an `IWTSPlugin` (`plugin::Plugin`).
3. On `Initialize`, `Plugin` reads channel names via `rd_pipe_core::config::channel_names` (`ChannelNames` multi-string) and calls `CreateListener` per channel, attaching an `IWTSListenerCallback`.
4. When the server opens a channel, `OnNewChannelConnection` creates a `ChannelCallback` around a `rd_pipe_core::Bridge`. `Bridge::new` creates the single named-pipe instance (`CreateNamedPipeW`, `FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE`, `max_instances 1`, message type and message read mode) and spawns the **pump thread** (`run_pipe_pump` in `bridge.rs`). It returns once the pump has its op event and channel writer; if either fails, it returns the error and `OnNewChannelConnection` refuses the channel. The pipe instance (`Arc<Pipe>`) is owned by the pump and writer threads, **not** the bridge — so it closes as soon as those threads exit.
5. Pump thread: resolves the channel writer (`ChannelWriter` in `rd_pipe_ffi`, an `io::Write` over `IWTSVirtualChannel::Write`) → overlapped `ConnectNamedPipe`; a failure closes the channel, but a client that is already gone (`ERROR_NO_DATA`) counts as connected, because what it wrote is still readable → **writer thread** fed by an unbounded `std::sync::mpsc` channel gated by budgets → overlapped `ReadFile` loop forwarding to the channel writer. One client write is one channel write. On `ERROR_MORE_DATA`, `read_pipe` grows its buffer and reads the rest of the message. `OnDataReceived` calls `Bridge::send`, which never blocks the RDS thread: under the writer-slot lock it checks the queued backlog (4 MiB byte budget + 65536-chunk backstop, `WRITE_QUEUE_MAX_*`) and sends; an over-budget backlog means a stalled client, disconnected under that same lock via a `Weak<Pipe>` held by the bridge, with `ERROR_PIPE_NOT_CONNECTED` returned. `OnClose` calls `Bridge::close`, which signals a manual-reset shutdown event that wakes every pending overlapped wait (`wait_overlapped` in `overlapped.rs`), then takes the sender; the writer drains the queue to a connected client — bounded by `DRAIN_TIMEOUT_MS` (2 s), after which a kill event cancels the in-flight write — and the pump exits **without** disconnecting, so the instance closes as the threads drop it and a connected client receives every accepted byte followed by a graceful end-of-pipe (`ERROR_BROKEN_PIPE`), not a forced `DisconnectNamedPipe` (`ERROR_PIPE_NOT_CONNECTED`). Releasing the callback without `OnClose` drops the bridge, which signals shutdown from `Drop`.
6. When the client disconnects or stalls while the channel is open, the pump takes the writer slot, disconnects the instance, joins the writer, drops the instance and passes the channel writer to the `close` closure of `Bridge::new`. In `rd_pipe_ffi` that is `ChannelWriter::close`, which calls `IWTSVirtualChannel::Close`. RDS then calls `OnClose`. A client that leaves without writing a message (`ReadEnd::ClientLeftSilently`) does not close the channel: the pump resets the instance and accepts the next client. A failed channel write also ends in `close`, after the writer has drained the queue as on `OnClose`.

Named-pipe ACL built from caller's **logon SID** via SDDL in `rd_pipe_core`'s `security.rs` (`logon_sid` + `SecurityAttributes::from_sddl`), so only the interactive user can connect.

Module map, `rd_pipe_core`:

- `lib.rs` — crate docs, `CLSID`, re-exports of `Bridge`, `pipe_name`, `Error` and, under `test-util`, `MockCtrl`.
- `bridge.rs` — `Bridge`, the `Pipe` instance enum (named pipe, or mock under `test-util`), pump/writer threads, writer queue budgets. **Core of the crate.**
- `mock.rs` — `MockCtrl` and the in-memory pipe instance; compiled only with the `test-util` feature (M-TEST-UTIL).
- `error.rs` — canonical `Error` struct (`ErrorKind`, `Backtrace`, `hresult()`).
- `registration.rs` — `Flags`, registry path constants, add/remove helpers for InprocServer, MSTS AddIns, Citrix modules.
- `config.rs` — `ChannelNames` and `LogLevel` readers.
- `overlapped.rs` — event creation into `std::os::windows::io::OwnedHandle` (sentinels checked via `HandleOrNull`/`HandleOrInvalid`), `Shutdown` signal, `wait_overlapped` (op event + shutdown event pair, `CancelIoEx` on shutdown), `run_overlapped` (issue op, consume sync completion or await pending).
- `security.rs` — logon SID lookup and SDDL → `SecurityAttributes` conversion (derefs to `SECURITY_ATTRIBUTES`; the descriptor is freed when the value drops).
- `bindings.rs` — generated `windows-bindgen` output (see Bindings above).

Module map, `rd_pipe_ffi`:

- `lib.rs` — DLL exports, logging, install dispatcher, `module_path()` (module handle from a code address via `GetModuleHandleExW`).
- `class_factory.rs` — `IClassFactory` impl producing `IWTSPlugin`.
- `plugin.rs` — plugin, listener callback, channel callback, `ChannelWriter`, `MtaGuard`, `com_error()`.
- `bindings.rs` — generated `windows-bindgen` output.

Concurrency: two `std` threads per connected channel (pump + writer), no runtime. COM interfaces crossed between threads are wrapped in `AgileReference`; the channel writer, created on the pump thread, holds a `CoIncrementMTAUsage` guard for the pump's lifetime. The pipe instance is an `Arc<Pipe>` (the named pipe's `OwnedHandle`) shared only by those two threads; the bridge keeps a `Weak` clone (to disconnect a stalled client without extending the instance's lifetime), so the instance closes promptly when the threads exit. The writer queue (`WriterQueue`: the only `Sender` plus queued-bytes/chunks counters) sits behind an `Arc<parking_lot::Mutex<Option<WriterQueue>>>`; taking it is the synchronous "pipe gone" signal for `Bridge::send` and what ends the writer's `recv` loop. The pump also holds `writer_kill`/`writer_done` events for the bounded close drain.

## Settled design decisions

Each entry below was adjudicated deliberately (adversarial weighing of both sides against code, git history and Win32 semantics). Do not re-litigate them in reviews or refactors unless new evidence matches the stated trade-off — findings that merely re-argue the rejected side are refuted, not fixed. The branch has historically flip-flopped when this rationale wasn't recorded.

- `Shutdown` is kernel-event-only — `signal()` = `SetEvent`, `is_signalled()` = 0-timeout wait (error arm fails toward shutdown). A mirroring atomic flag was rejected: a dual source of truth whose only benefit (~0.5 µs/call at ≤ kHz call rates) cannot justify a desync mode that leaks the pump and holds the pipe name forever.
- `Bridge::send` (called from `OnDataReceived`) copies the received chunk **before** taking `writer_slot` (flipped three times in b2984a6/57a3233/78c70fe — do not flip again). Copy-under-lock is rejected because the hot-path critical section must never contain server-sized unbounded work; sender-clone-out and check/copy/recheck variants are rejected because the slot must remain the sole `Sender` (writer drain liveness, stall-path TOCTOU). The disconnected-state wasted copy is µs-scale on an error path.
- On graceful `OnClose` the writer drains queued and in-flight data for up to `DRAIN_TIMEOUT_MS` (2 s) before the kill event. Pure discard is rejected (silently drops session-final data on the routine data-then-close sequence); unbounded drain and any `FlushFileBuffers` variant stay banned (a never-reading client would park the pump forever with no callback left to interrupt it — the 36a77ab hazard); mid-chunk truncation on kill is accepted residual loss for an already-stalled reader. Graceful `CloseHandle` preserves kernel-buffered bytes, so no flush is needed. A client-initiated disconnect still discards.
- The writer queue is an unbounded `mpsc::channel` gated in `Bridge::send` before send by `Relaxed` atomics — 4 MiB queued-bytes budget plus a 65536-chunk backstop (bounds per-chunk allocator overhead the byte counter can't see). Raising `sync_channel` was rejected (~2 MiB/channel idle slot-ring preallocation at any adequate cap, plus a redundant Full path); third-party queues were rejected (supply-chain surface in an mstsc-injected DLL). A single chunk of any size is still admitted while the backlog is under budget (issue #78 contract). Tripping returns `ERROR_PIPE_NOT_CONNECTED`: per the `OnDataReceived` documentation a failed call "results in no action" in mstsc's dvcman.
- Pipe creation is a single synchronous attempt in `OnNewChannelConnection` that refuses the channel on failure. Master's accept-then-retry-every-100ms loop was rejected after a source-level deep dive of both ends: the loop's founding transient (per-reconnect instance re-creation, b05dbef 2022) was eliminated by create-once in b101562; every remaining failure is persistent and the loop re-submits the same doomed pipe name forever (the name embeds the channel object's address), whereas a refusal fails the server-side `WTSVirtualChannelOpenEx` observably and the next open gets a fresh channel object and thus a fresh name — the only path that escapes a name collision. RDAccess (verified in LeonarddeR/rdAccess `main`) re-attempts opens event-driven (focus/unlock/startup rescans) and abandons an accepted channel after its 3 s timeout anyway, so the background retry can never rescue a channel; it only leaks zombie DVC handles server-side and spinning 10 Hz threads client-side. If field logs ever show a demonstrated transient (non-`ACCESS_DENIED`, e.g. `ERROR_NO_SYSTEM_RESOURCES`, where an immediate reopen succeeds), the sanctioned fix is a bounded in-place retry (≤3 attempts, ≤500 ms) for that error class only — never an unbounded loop, and never accepting the channel before the pipe exists.
- The bridge writes no bytes of its own to the channel. XON and XOFF were part of RDAccess's protocol. A client that needs a start byte writes it itself.
- A channel serves one pipe client. A gone client closes the channel, and the server opens a new one. A client that leaves without writing a message does not count, because an existence check such as `GetFileAttributesW` on the pipe path opens and closes the pipe. A stalled client closes the channel even when it wrote nothing. With mstsc, server reads and writes then fail with `ERROR_PIPE_NOT_CONNECTED`. mstsc's behavior is leading for `IWTSVirtualChannel::Close`.
- `IWTSVirtualChannel::Close` runs only on the pump thread, without `writer_slot` locked. RDS calls `OnClose` from `Close`, and `OnClose` takes that lock. Microsoft documents a deadlock for `Close` on the thread that calls `OnClose`, because its caller holds the channel list lock.
- The instance is dropped before `Close`. The pipe name embeds the channel object's address, which RDS can reuse once the channel is released.
- The pipe is a message pipe, so a client's write boundaries survive two writes in quick succession.

## Testing Notes

Unit tests across modules. Tests never mutate the live registry, never open real RDS channels. Full plugin lifecycle (`DllMain`, `DllInstall`, `IWTSPlugin::Initialize`) requires a live RDS session and is not covered by unit tests. The logon SID test in `rd_pipe_core`'s `security` module needs a logon session, as do the `dvc_emulation` tests that open a named pipe. See `TESTING.md` for per-module breakdown before adding tests.
