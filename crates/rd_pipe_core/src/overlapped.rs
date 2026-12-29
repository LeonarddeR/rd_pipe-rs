// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Overlapped IO primitives: event creation, the shutdown signal and the overlapped wait/run helpers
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

use std::os::windows::io::{AsRawHandle, HandleOrNull, OwnedHandle};
use tracing::{Level, event};
use windows_core::{Error, Result, WIN32_ERROR};

use crate::bindings::Windows::Win32::{
	CancelIoEx, CreateEventW, ERROR_IO_PENDING, ERROR_MORE_DATA, GetOverlappedResult, HANDLE,
	INFINITE, OVERLAPPED, SetEvent, WAIT_TIMEOUT, WaitForMultipleObjects, WaitForSingleObject,
};

/// `WAIT_OBJECT_0` as the `i32` that wait results are matched against.
const WAIT_OBJECT_0: i32 = crate::bindings::Windows::Win32::WAIT_OBJECT_0.0;

/// Creates an unnamed manual-reset event; it stays signalled until reset.
#[expect(
	clippy::map_err_ignore,
	reason = "a null-handle error carries no detail; GetLastError holds the cause"
)]
pub fn create_event() -> Result<OwnedHandle> {
	// SAFETY: all pointer arguments are `None`.
	let handle = unsafe { CreateEventW(None, true, false, None) };
	// SAFETY: `handle` was just returned by `CreateEventW` and has no other owner.
	OwnedHandle::try_from(unsafe { HandleOrNull::from_raw_handle(handle) })
		.map_err(|_| Error::from_thread())
}

/// Shutdown signal shared across threads: a manual-reset event that stays
/// signalled once set, waking every pending overlapped wait.
#[derive(Debug)]
pub struct Shutdown {
	event: OwnedHandle,
}

impl Shutdown {
	pub fn new() -> Result<Self> {
		Ok(Self { event: create_event()? })
	}

	pub fn signal(&self) {
		// SAFETY: `self.event` is an open event handle.
		if let Err(e) = unsafe { SetEvent(self.event.as_raw_handle()) }.ok() {
			event!(
				name: "shutdown.signal.failure", Level::ERROR,
				error.message = %e,
				"signalling shutdown event failed: {{error.message}}"
			);
		}
	}

	pub fn is_signalled(&self) -> bool {
		self.wait(0)
	}

	/// Waits up to `ms` for the shutdown event; true if it fired.
	pub fn wait(&self, ms: u32) -> bool {
		// SAFETY: `self.event` is an open event handle.
		match unsafe { WaitForSingleObject(self.event.as_raw_handle(), ms) }.cast_signed() {
			WAIT_OBJECT_0 => true,
			WAIT_TIMEOUT => false,
			_ => {
				event!(
					name: "shutdown.wait.failure", Level::ERROR,
					error.message = %Error::from_thread(),
					"waiting on shutdown event failed: {{error.message}}"
				);
				true
			}
		}
	}
}

/// Outcome of waiting for a pending overlapped operation.
#[derive(Debug)]
pub enum OverlappedWait {
	/// Operation finished; carries the transferred byte count.
	Completed(u32),
	/// The shutdown event fired first; the operation has been cancelled and
	/// reaped, the buffer is safe to release.
	Shutdown,
}

/// Whether a read failed only because the message is larger than its buffer.
fn is_more_data(e: &Error) -> bool {
	e.code() == WIN32_ERROR(ERROR_MORE_DATA as u32).into()
}

/// Returns the byte count of a completed overlapped operation. A read that
/// got only the first part of a message counts as completed.
///
/// # Safety
/// `overlapped` must reference a completed operation on `handle`.
unsafe fn completed_bytes(handle: HANDLE, overlapped: &mut OVERLAPPED) -> Result<u32> {
	let mut bytes = 0u32;
	// SAFETY: guaranteed by the caller.
	match unsafe { GetOverlappedResult(handle, overlapped, &raw mut bytes, false) }.ok() {
		Err(e) if !is_more_data(&e) => Err(e),
		_ => Ok(bytes),
	}
}

/// Waits for a pending overlapped operation (its event is
/// `overlapped.hEvent`) or the shutdown signal, whichever fires first. On
/// shutdown — and on a failed wait — the operation is cancelled via
/// `CancelIoEx` and reaped with a blocking `GetOverlappedResult` so the
/// kernel no longer references `overlapped` or the IO buffer when this
/// returns.
///
/// # Safety
/// `overlapped` must reference a pending operation on `handle` whose event
/// member is a valid manual-reset event, and the IO buffer must stay alive
/// until this function returns.
pub unsafe fn wait_overlapped(
	handle: HANDLE,
	overlapped: &mut OVERLAPPED,
	shutdown: &Shutdown,
) -> Result<OverlappedWait> {
	let handles = [overlapped.hEvent, shutdown.event.as_raw_handle()];
	let count = u32::try_from(handles.len()).unwrap_or(u32::MAX);
	// SAFETY: `handles` holds `count` open events: the operation's event and the shutdown event.
	let status = unsafe { WaitForMultipleObjects(count, handles.as_ptr(), false, INFINITE) };
	match status.cast_signed() {
		WAIT_OBJECT_0 => {
			// SAFETY: the wait saw the operation that `overlapped` describes on `handle` complete.
			unsafe { completed_bytes(handle, overlapped) }.map(OverlappedWait::Completed)
		}
		n if n == WAIT_OBJECT_0 + 1 => {
			// SAFETY: `overlapped` describes a pending operation on `handle`; the blocking
			// `GetOverlappedResult` reaps it before this function returns.
			unsafe {
				let _ = CancelIoEx(handle, Some(overlapped));
				let mut bytes = 0u32;
				let _ = GetOverlappedResult(handle, overlapped, &raw mut bytes, true);
			}
			Ok(OverlappedWait::Shutdown)
		}
		_ => {
			// Must run before CancelIoEx/GetOverlappedResult clobber the thread error.
			let e = Error::from_thread();
			// SAFETY: `overlapped` describes a pending operation on `handle`; the blocking
			// `GetOverlappedResult` reaps it before this function returns.
			unsafe {
				let _ = CancelIoEx(handle, Some(overlapped));
				let mut bytes = 0u32;
				let _ = GetOverlappedResult(handle, overlapped, &raw mut bytes, true);
			}
			Err(e)
		}
	}
}

/// Runs one overlapped op to completion: `start` issues the op against the
/// handle with an `OVERLAPPED` carrying `op_event` and returns the byte
/// count of a synchronous completion, which is consumed directly. On
/// `ERROR_IO_PENDING` the op is awaited via [`wait_overlapped`]. On
/// `ERROR_MORE_DATA` the op is complete with part of a message. Any other
/// start error is returned as-is. The IO buffer `start` hands to the kernel
/// must be borrowed from outside the closure so it stays alive until this
/// returns.
pub(crate) fn run_overlapped<F>(
	handle: &OwnedHandle,
	shutdown: &Shutdown,
	op_event: &OwnedHandle,
	start: F,
) -> Result<OverlappedWait>
where
	F: FnOnce(HANDLE, &mut OVERLAPPED) -> Result<u32>,
{
	let raw = handle.as_raw_handle();
	let mut ov = OVERLAPPED { hEvent: op_event.as_raw_handle(), ..Default::default() };
	match start(raw, &mut ov) {
		Ok(n) => return Ok(OverlappedWait::Completed(n)),
		Err(e) if e.code() == WIN32_ERROR(ERROR_IO_PENDING as u32).into() => {}
		Err(e) if is_more_data(&e) => {
			// SAFETY: `start` completed the operation on `handle` that `ov` describes.
			return unsafe { completed_bytes(raw, &mut ov) }.map(OverlappedWait::Completed);
		}
		Err(e) => return Err(e),
	}
	// SAFETY: `start` issued the operation on `handle` with `ov`, whose `hEvent` is the
	// manual-reset `op_event`; the I/O buffer is borrowed from outside `start`.
	unsafe { wait_overlapped(raw, &mut ov, shutdown) }
}

#[cfg(test)]
pub(crate) mod test_util {
	use crate::bindings::Windows::Win32::{
		CreateNamedPipeW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
		PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, PIPE_WAIT,
	};
	use std::os::windows::io::{HandleOrInvalid, OwnedHandle};
	use windows_core::{Error, HSTRING};

	pub(crate) fn make_server(addr: &str) -> OwnedHandle {
		// SAFETY: the name stays valid for the duration of the call; no security attributes.
		let handle = unsafe {
			CreateNamedPipeW(
				&HSTRING::from(addr),
				(FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE | PIPE_ACCESS_DUPLEX) as u32,
				(PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT) as u32,
				1,
				65536,
				65536,
				0,
				None,
			)
		};
		// SAFETY: `handle` was just returned by `CreateNamedPipeW` and has no other owner.
		OwnedHandle::try_from(unsafe { HandleOrInvalid::from_raw_handle(handle) })
			.unwrap_or_else(|_| panic!("CreateNamedPipeW failed: {:?}", Error::from_thread()))
	}

	/// The instance exists before this is called, so the open never races
	/// the server; the subsequent connect handles the resulting
	/// `ERROR_PIPE_CONNECTED`.
	pub(crate) fn open_client(addr: &str) -> std::fs::File {
		std::fs::OpenOptions::new().read(true).write(true).open(addr).expect("client open")
	}
}

#[cfg(test)]
mod tests {
	use super::test_util::{make_server, open_client};
	use super::*;
	use crate::bindings::Windows::Win32::{ConnectNamedPipe, ERROR_PIPE_CONNECTED, ReadFile};
	use std::io::Write;

	fn connect_server(server: &OwnedHandle, shutdown: &Shutdown) {
		let event = create_event().expect("event");
		let res = run_overlapped(server, shutdown, &event, |h, ov| {
			// SAFETY: `h` is the open pipe instance; `ov` stays valid until `run_overlapped` returns.
			match unsafe { ConnectNamedPipe(h, Some(ov)) }.ok() {
				Ok(()) => Ok(0),
				Err(e) if e.code() == WIN32_ERROR(ERROR_PIPE_CONNECTED as u32).into() => Ok(0),
				Err(e) => Err(e),
			}
		});
		match res {
			Ok(OverlappedWait::Completed(_)) => {}
			other => panic!("connect wait: {other:?}"),
		}
	}

	/// Issues an overlapped read; a synchronous completion still signals the
	/// event, so the caller awaits both non-error outcomes identically.
	fn start_read(server: &OwnedHandle, ov: &mut OVERLAPPED, buf: &mut [u8]) {
		// SAFETY: `buf` and `ov` outlive the read: every caller waits for it with `wait_overlapped`.
		let started = unsafe {
			ReadFile(
				server.as_raw_handle(),
				Some(buf.as_mut_ptr().cast()),
				u32::try_from(buf.len()).unwrap(),
				None,
				Some(std::ptr::from_mut(ov)),
			)
		};
		match started.ok() {
			Ok(()) => {}
			Err(e) if e.code() == WIN32_ERROR(ERROR_IO_PENDING as u32).into() => {}
			Err(e) => panic!("ReadFile: {e}"),
		}
	}

	#[test]
	fn wait_overlapped_completes_read() {
		let addr = r"\\.\pipe\rd_pipe_ov_test_read";
		let server = make_server(addr);
		let shutdown = Shutdown::new().expect("shutdown");

		let mut client = open_client(addr);
		connect_server(&server, &shutdown);
		client.write_all(b"ping").expect("client write");

		let event = create_event().expect("event");
		let mut ov = OVERLAPPED { hEvent: event.as_raw_handle(), ..Default::default() };
		let mut buf = [0u8; 16];
		start_read(&server, &mut ov, &mut buf);
		// SAFETY: `ov` describes the read just started on `server` with a manual-reset event;
		// `buf` lives until the wait returns.
		match unsafe { wait_overlapped(server.as_raw_handle(), &mut ov, &shutdown) } {
			Ok(OverlappedWait::Completed(n)) => {
				assert_eq!(&buf[..n as usize], b"ping");
			}
			other => panic!("read wait: {other:?}"),
		}
	}

	#[test]
	fn wait_overlapped_returns_shutdown_on_signal() {
		let addr = r"\\.\pipe\rd_pipe_ov_test_shutdown";
		let server = make_server(addr);
		let shutdown = Shutdown::new().expect("shutdown");

		// Client stays open without writing so the read below stays pending.
		let _client = open_client(addr);
		connect_server(&server, &shutdown);

		let event = create_event().expect("event");
		let mut ov = OVERLAPPED { hEvent: event.as_raw_handle(), ..Default::default() };
		let mut buf = [0u8; 16];
		start_read(&server, &mut ov, &mut buf);
		std::thread::scope(|s| {
			s.spawn(|| {
				std::thread::sleep(std::time::Duration::from_millis(50));
				shutdown.signal();
			});
			// SAFETY: `ov` describes the read just started on `server` with a manual-reset event;
			// `buf` lives until the wait returns.
			match unsafe { wait_overlapped(server.as_raw_handle(), &mut ov, &shutdown) } {
				Ok(OverlappedWait::Shutdown) => {}
				other => panic!("expected Shutdown, got {other:?}"),
			}
		});
	}

	#[test]
	fn shutdown_signal_sets_event() {
		let shutdown = Shutdown::new().expect("shutdown");
		assert!(!shutdown.is_signalled());
		assert!(!shutdown.wait(0));
		shutdown.signal();
		assert!(shutdown.is_signalled());
		assert!(shutdown.wait(0));
	}
}
