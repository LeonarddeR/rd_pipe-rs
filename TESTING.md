# Testing Documentation

## Overview

This document describes the test coverage for the RD Pipe project and provides guidance for running and extending tests.

## Test Coverage Summary

Unit tests cover the following modules. The registry writes in `crates/rd_pipe_core/src/registration.rs` and the DLL entry points in `crates/rd_pipe_ffi/src/lib.rs` have no tests: registry transactions fail on a private test hive.

### 1. Security Module (`crates/rd_pipe_core/src/security.rs`)
- **SDDL conversion**: valid SDDL strings convert to a security descriptor; invalid ones fail
- **Logon SID**: `logon_sid` returns a logon session SID (`S-1-5-5-X-Y`)
- **Pipe SDDL**: grants read/write to the logon SID only, never `GA`, and carries the medium integrity label
- **Redaction**: no TRACE event emitted while reading the logon SID or building the pipe security attributes contains the SID

### 2. Bridge Module (`crates/rd_pipe_core/src/bridge.rs`)
- **Synchronous completion**: `run_overlapped` consumes a synchronous completion without waiting
- **Disconnect classification**: `ERROR_OPERATION_ABORTED` counts as a client disconnect

### 3. Overlapped IO Module (`crates/rd_pipe_core/src/overlapped.rs`)
- **Completion path**: overlapped `ReadFile` against a real pipe pair completes via `wait_overlapped`
- **Shutdown path**: signalling the shutdown event cancels a pending read and returns `Shutdown`
- **Shutdown signal**: `Shutdown::signal` is observable via `is_signalled`/`wait`

### 4. Registration Module (`crates/rd_pipe_core/src/registration.rs`)
- **Flag parsing**: `Flags::parse` reads each flag letter, ignores case and ignores unknown letters

### 5. Class Factory Module (`crates/rd_pipe_ffi/src/class_factory.rs`)
- **LockServer**: succeeds for both lock and unlock

### 6. Core Integration Tests (`crates/rd_pipe_core/tests/`)

**`crates/rd_pipe_core/tests/bridge.rs`** drives a `Bridge` with an in-memory channel writer and a real named-pipe client: `send` without a client reports `is_not_connected()`; data flows both ways, and a client disconnect closes the channel and removes the pipe. A client that leaves without writing anything is skipped, also when it is gone before it is accepted. What such an early client did write still arrives. A stalled client closes the channel even when it wrote nothing. Each client write is one channel write, also when the message is larger than the read buffer.

**`crates/rd_pipe_core/tests/bridge_mock.rs`** drives a `Bridge::new_mocked` bridge through `MockCtrl`, behind the `test-util` feature. It injects the failures a real pipe rarely shows: a failed client connect closes the channel, and a client disconnect, a failed read and a short or failed write each disconnect the client and close the channel once. Closing the bridge with a client connected does not close the channel again. The `mock` module's unit tests check that the mocked pipe acts like a named pipe: data a client writes before it is accepted survives the accept, a client that closed before it is accepted fails the first read with `ERROR_BROKEN_PIPE`, and a bridge disconnect discards data the client has not read. A client still waiting to be accepted keeps its state across a bridge disconnect. When the instance closes, the connection ends, and the client can still read data already sent to it. Run them with `cargo test --all-features`.

### 7. DLL Integration Tests (`crates/rd_pipe_ffi/tests/`)

The `crates/rd_pipe_ffi/tests/` directory holds Cargo integration tests that load the built
`rd_pipe.dll` artifact and emulate the RDS host side end-to-end. Three
binaries:

- **`crates/rd_pipe_ffi/tests/dll_smoke.rs`** — confirms DLL exports resolve and
  `DllGetClassObject` rejects bad CLSID/IID with the expected HRESULTs.
  `VirtualChannelGetInstance` reports one plugin, and rejects an unknown
  interface, null arguments and an empty array.
  The version information in the DLL matches the crate version.
  Implicitly verifies `DllMain(DLL_PROCESS_ATTACH)` succeeded.
- **`crates/rd_pipe_ffi/tests/dvc_emulation.rs`** — drives the full plugin lifecycle:
  factory creation, `Initialize` against a fake `IWTSVirtualChannelManager`,
  `OnNewChannelConnection`, named-pipe data round-trips in both directions,
  channel close and pipe removal when the client disconnects or stalls at
  the queued-bytes budget (small chunks below it never trip), forwarding of
  a chunk larger than the pipe buffer, `OnClose` cleanup (draining accepted
  data to a reading client; severing a non-reading client after the drain
  timeout), graceful teardown on channel write failure (which also closes
  the channel) and on callback release without `OnClose`, and multi-channel listener creation. A plugin
  created through `VirtualChannelGetInstance` registers its listener too.
- **`crates/rd_pipe_ffi/tests/ironrdp.rs`** — loads the DLL by path with
  IronRDP's plugin loader (`ironrdp-dvc-com-plugin`), as its viewer does.
  Covers data in both directions and the graceful end-of-pipe on channel
  close. No RDP connection is involved.

A shared helper module `crates/rd_pipe_ffi/tests/common/mod.rs` provides:

- `dll_path()` — locates the cdylib for the current target. Run `cargo build --target <triple>` before `cargo test --target <triple>`; `cargo test` does not build the cdylib for these integration tests because they load the DLL via `libloading` at runtime (no link dependency).
- `HkcuOverride` — RAII guard that loads a private hive via
  `RegLoadAppKey` and redirects `HKEY_CURRENT_USER` to it via
  `RegOverridePredefKey`. The live registry is never read or written.
- `FakeChannelMgr`, `FakeListener`, `FakeVirtualChannel` — minimal
  `windows_core::implement` stubs for the host-side COM interfaces,
  with `Mutex`-guarded event logs for assertions. `#[implement]` types
  must be `Send + Sync`, so `FakeChannelMgr` stores each listener callback
  as an `AgileReference`. `FakeVirtualChannel::Close` calls `OnClose` on the
  channel callback, as RDS does.
- `bindings` — the generated `crates/rd_pipe_ffi/tests/common/bindings.rs` with the COM
  interfaces, registry functions and constants the tests use. Regenerate
  with `cargo bindgen` (`crates/rd_pipe_bindgen/tests.txt` lists the names).
- `connect_pipe_client` (a byte-mode pipe client is a plain
  `std::fs::File`), `read_exact_with_timeout`, `trigger_new_channel`,
  `channel_addr`, `pipe_address` — pipe and lifecycle plumbing.

Each `dvc_emulation` test is annotated `#[serial_test::serial]` because
`RegOverridePredefKey` is a process-wide setting.

## Running Tests

### Known Build Issues

The crate and its tests only build on Windows with the MSVC toolchain: `windows-core` and the generated bindings target Windows alone, so cross-platform build attempts fail. The `crates/rd_pipe_bindgen` generator itself is portable and runs in the Linux CI job.

### Prerequisites
- Rust toolchain (stable)
- Windows environment (tests are Windows-specific)
- Visual Studio Build Tools or MSVC compiler

### Run All Tests
```bash
cargo test --all-features
```

`--all-features` turns on `rd_pipe_core`'s `test-util` feature, which the mocked-pipe tests need.

CI uses [`cargo-nextest`](https://nexte.st/) for structured JUnit output and
parallel execution. To match CI locally:

```bash
cargo install cargo-nextest --locked
cargo build --target x86_64-pc-windows-msvc
cargo nextest run --target x86_64-pc-windows-msvc --profile ci --all-features
```

This emits `target/nextest/ci/junit.xml` consumed by the CI report step.

### Override the DLL path

Integration tests load `rd_pipe.dll` via `libloading` at runtime. By default
`crates/rd_pipe_ffi/tests/common/mod.rs::dll_path()` resolves the DLL from
`target/<triple>/<profile>/rd_pipe.dll`, then from `target/<profile>/rd_pipe.dll`.
`CARGO_TARGET_DIR` replaces `target`; a relative value is taken from the
workspace root. `<profile>` is the Cargo output
directory (`debug` or `release`, derived from `cfg!(debug_assertions)`), not
the `cargo nextest --profile` name. Set `RD_PIPE_DLL_PATH` to load a specific
DLL — used by CI to run tests against the release artifact (or the merged
ARM64X DLL):

```powershell
$env:RD_PIPE_DLL_PATH = "C:\path\to\rd_pipe.dll"
cargo nextest run --target aarch64-pc-windows-msvc --profile ci --all-features
```

### Run Tests for Specific Module
```bash
cargo test -p rd_pipe_core --lib security
cargo test -p rd_pipe_core --lib bridge
```

### Run Tests with Output
```bash
cargo test -- --nocapture
```

### Run Tests with Specific Target
```bash
cargo test --target x86_64-pc-windows-msvc --all-features
```

## Test Limitations and Considerations

### Windows-Specific Tests
All tests are designed for Windows environments only. They will not compile or run on Linux or macOS.

### Security Context Requirements
`test_get_logon_sid_returns_string` needs a logon session, as do the `dvc_emulation` tests that open a named pipe.

### Registry Access
No test reads or writes the live registry. Registration code has no automated tests.

### COM Interface Testing
Full COM interface testing requires:
- Proper COM runtime initialization
- Windows Remote Desktop Services environment
- Active RDS session

These are not easily testable in unit tests and require integration testing in a live environment.

## Areas Needing Additional Coverage

### Now Covered
1. **Integration Tests**: End-to-end tests via `crates/rd_pipe_ffi/tests/dll_smoke.rs` and `crates/rd_pipe_ffi/tests/dvc_emulation.rs`
2. **Named Pipe Tests**: Pipe server creation and client communication exercised in scenarios 4–8
3. **Channel Callback Tests**: Virtual channel data flow in scenarios 5–8

### High Priority
1. **DllInstall registration paths** — would mutate live registry; live-environment only
2. **Citrix module registration** — x86-only, no ARM host runner exercises it
3. **Real RDS session lifecycle** — `Connected`/`Disconnected`/`Terminated` under load

### Medium Priority
1. **Error Handling**: More comprehensive error path testing
2. **Concurrent Access**: Multi-threaded access patterns
3. **Memory Leak Tests**: Verify proper cleanup in all code paths

### Low Priority (Requires Live Environment)
1. **DllMain Tests**: Full DLL lifecycle testing
2. **DllGetClassObject Tests**: COM object creation and querying
3. **DllInstall Tests**: Registry modification testing
4. **IWTSPlugin Interface Tests**: Full plugin lifecycle with RDS

## Adding New Tests

### Test Structure
Follow this pattern for new tests:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_descriptive_name() {
        // Arrange: Set up test data
        let test_value = "test";

        // Act: Execute the code being tested
        let result = function_under_test(test_value);

        // Assert: Verify the results
        assert_eq!(result, expected_value);
    }
}
```

### Test Guidelines
1. **Be descriptive**: Test names should clearly indicate what is being tested
2. **Test one thing**: Each test should focus on a single behavior
3. **Clean up resources**: Always free allocated memory (LocalFree, etc.)
4. **Handle platform differences**: Use conditional compilation where needed
5. **Document limitations**: Add comments explaining test constraints

## CI/CD Integration

The CI pipeline runs tests in a single `test` job with six matrix entries
covering all shipped binaries:

| Name | Runner | Test target | DLL artifact |
|------|--------|-------------|--------------|
| `x86` | windows-latest | i686-pc-windows-msvc | rd_pipe-x86 |
| `x64` | windows-latest | x86_64-pc-windows-msvc | rd_pipe-x64 |
| `arm64` | windows-11-arm | aarch64-pc-windows-msvc | rd_pipe-arm64 |
| `arm64ec` | windows-11-arm | arm64ec-pc-windows-msvc | rd_pipe-arm64ec |
| `arm64x-on-arm64` | windows-11-arm | aarch64-pc-windows-msvc | rd_pipe-arm64x |
| `arm64x-on-arm64ec` | windows-11-arm | arm64ec-pc-windows-msvc | rd_pipe-arm64x |

Each matrix entry downloads its release DLL artifact and points the
integration tests at it via `RD_PIPE_DLL_PATH`. The job depends on
`build` and `build-arm64x` so all six entries can pull from a single
artifact set. The cdylib is not rebuilt in the test job — `cargo
nextest run` still compiles the unit + integration test binaries from
source, but the `rd_pipe.dll` they exercise is the shipped release
artifact.

Tests run via `cargo-nextest` with the `ci` profile defined in
`.config/nextest.toml`. JUnit XML is consumed by
`mikepenz/action-junit-report@v5`, which:

1. Publishes a per-entry check run named `Tests (<name>)`.
2. Annotates failing tests inline on the PR diff (file + line).
3. Writes a detailed pass/fail summary table to the workflow run's
   Summary tab via `$GITHUB_STEP_SUMMARY`.

Tests run automatically on:
- Pull requests to master branch
- Pushes to master branch
- Manual workflow triggers

## Test Metrics

Current test coverage by module:
- `security.rs`: unit tests (SDDL conversion, logon SID, pipe SDDL, SID redaction)
- `overlapped.rs`: unit tests (overlapped completion, shutdown cancellation, shutdown signal)
- `bridge.rs`: unit tests (synchronous overlapped completion, disconnect classification)
- `registration.rs`: unit tests (flag parsing)
- `class_factory.rs`: unit tests (LockServer)

**Total**: 26 unit tests + 45 integration tests covering core functionality and end-to-end COM/pipe lifecycle

- `crates/rd_pipe_core/tests/bridge.rs`: 10 integration tests (no client, failing channel writer, data both ways until the client disconnects, client gone before it is accepted with and without a message, client that writes nothing, stalled client, writer flush, message boundaries, large message)
- `crates/rd_pipe_core/tests/bridge_mock.rs`: 6 integration tests (connect failure, client disconnect, short write, write failure, read failure, close)
- `crates/rd_pipe_ffi/tests/dll_smoke.rs`: 10 integration tests (DLL load, exports, version information, bad CLSID/IID, `VirtualChannelGetInstance` count and rejections, FakeVirtualChannel smoke, HkcuOverride smoke)
- `crates/rd_pipe_ffi/tests/dvc_emulation.rs`: 18 integration tests (full plugin lifecycle scenarios)
- `crates/rd_pipe_ffi/tests/ironrdp.rs`: 1 integration test (IronRDP's plugin loader)

## Future Improvements

1. **Code Coverage Reporting**: Integrate tools like tarpaulin or grcov
2. **Benchmark Tests**: Performance testing for critical paths
3. **Mock Objects**: Create mock COM objects for isolated testing
4. **Property-Based Tests**: Use proptest for fuzzing inputs
5. **Integration Test Suite**: Separate integration tests requiring full RDS environment

## Contributing

When contributing new features:
1. Add unit tests for all new functions
2. Update this document with new test descriptions
3. Ensure tests pass in CI before submitting PR
4. Consider edge cases and error conditions
5. Document any test limitations or requirements
