# RD Pipe

RD Pipe is a Windows-only library that bridges Remote Desktop Services [Dynamic Virtual Channels](https://docs.microsoft.com/en-us/windows/win32/termserv/dynamic-virtual-channels) (DVCs) to [named pipes](https://docs.microsoft.com/en-us/windows/win32/ipc/named-pipes).

Data written to the named pipe is sent over the virtual channel to the server, and data received from the server can be read from the named pipe.

```
RDP/Citrix client ── COM (IWTSPlugin) ── rd_pipe.dll ── named pipe ── your app (Python/C#/…)
```

## Why this library

Microsoft exposes two sets of APIs for Dynamic Virtual Channels. The [server APIs](https://docs.microsoft.com/en-us/windows/win32/termserv/dvc-server-apis) are easy to implement, as they are based on file I/O. The [client APIs](https://docs.microsoft.com/en-us/windows/win32/termserv/dvc-client-apis) are much less trivial, since they require implementing a COM server — significant overhead in languages that don't compile to native code.

RD Pipe implements the COM server, exposing a named pipe that can be consumed easily from C#, Python, and similar languages.

## Pipe path

For each open channel, RD Pipe creates one named pipe:

```
\\.\pipe\RDPipe_<channel-name>_<id>
```

`<id>` is a number that differs for every channel instance, so a client finds the pipe by its `RDPipe_<channel-name>_` prefix.

The pipe ACL is built from the caller's logon SID, so only the interactive user owning the session can connect.

## Pipe behavior

- The pipe is a message-type pipe. Each write by the pipe client becomes one message on the channel.
- RD Pipe adds nothing of its own to the channel or the pipe.
- Each channel serves a single pipe client. If that client disconnects, or stops reading while more than 4 MiB is queued for it, RD Pipe closes both the pipe and the channel. If a client leaves without writing anything, the pipe waits for the next one. A program that only checks whether the pipe exists does not end the channel.
- Closing the channel can cancel messages that are still on their way to the server. If its last message has to arrive, a client should wait for an answer before it disconnects.
- After the channel closes, the pipe client can still read the data received so far before it reaches the end of the pipe.
- IronRDP does not yet tell the server that the channel was closed. See [Devolutions/IronRDP#2973](https://github.com/Devolutions/IronRDP/issues/2973).

## Building from source

Requires the MSVC Rust toolchain on Windows, version 1.98 or newer. Cross-platform builds are not supported.

```
cargo build
cargo build --release --target x86_64-pc-windows-msvc
cargo test --all-features
```

CI targets: `i686`, `x86_64`, `aarch64`, `arm64ec` (all `*-pc-windows-msvc`). Citrix registration is x86-only.

## Registration

CLSID: `{D1F74DC7-9FDE-45BE-9251-FA72D4064DA3}`.

Register via `regsvr32` calling `DllInstall`. The first argument is a flag string; remaining arguments are channel names.

```
regsvr32 /i:"cr ChannelOne ChannelTwo" rd_pipe.dll
```

Flags:

| Flag | Effect |
|------|--------|
| `c` | Register COM in-proc server (requires channel names) |
| `r` | Register as RDP/MSTS add-in |
| `x` | Register as Citrix module (x86 only) |
| `m` | Write to `HKLM` instead of `HKCU` |

Clients that load a plugin by DLL path, such as IronRDP's viewer with `--dvc-plugin`, use the `VirtualChannelGetInstance` export and need no add-in registration. The channel names still come from the registry, so register with the `c` flag:

```
regsvr32 /i:"c ChannelOne ChannelTwo" rd_pipe.dll
```

Uninstall:

```
regsvr32 /u /i:"crm" rd_pipe.dll
```

## Logging

Log level is read from `LogLevel` (REG_DWORD, 1–5) under the CLSID key in `HKCU` (fallback `HKLM`), mapped to `tracing` levels. Output is written to `%TEMP%\RdPipe.log`.

## Releasing

Releases are driven by [cargo-release](https://github.com/crate-ci/cargo-release)
(`cargo install cargo-release`). The crate is not published to crates.io; the
tag is what CI builds and publishes.

1. Record notable changes under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md).
2. From `master`, run a dry run, then execute:

   ```
   cargo release patch --dry-run   # or minor | major | <x.y.z>
   cargo release patch --execute
   ```

   cargo-release runs `cargo fmt --check`, bumps `Cargo.toml`, updates
   `Cargo.lock`, stamps `CHANGELOG.md`, commits, tags `vX.Y.Z`, and pushes.
3. The pushed tag triggers CI, which builds all targets and publishes the GitHub
   release.

## License

AGPL-3.0-or-later. See [LICENSE](LICENSE).
