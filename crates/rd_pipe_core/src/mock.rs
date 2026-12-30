// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Mocked pipe instance for tests
// Copyright (C) 2026 Leonard de Ruijter <alderuijter@gmail.com>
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

//! In-memory stand-in for a named-pipe instance and its client.

use parking_lot::{Condvar, Mutex};
use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;
use windows_core::WIN32_ERROR;

use crate::bindings::Windows::Win32::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED};
use crate::bridge::PipeIo;
use crate::overlapped::Shutdown;

/// `ERROR_GEN_FAILURE`: the code of every injected failure.
const ERROR_GEN_FAILURE: u32 = 31;
/// How often a blocked mock operation rechecks its shutdown signal.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

#[expect(clippy::struct_excessive_bools, reason = "independent mock state switches")]
#[derive(Debug, Default)]
struct State {
	/// A client has opened the pipe and waits to be accepted.
	client_waiting: bool,
	/// The bridge has accepted a client and not disconnected it since.
	connected: bool,
	/// The accepted client has closed its end.
	client_closed: bool,
	/// Bytes the client wrote that the bridge has not read yet.
	to_bridge: VecDeque<u8>,
	/// Bytes the bridge wrote that the client has not read yet.
	to_client: Vec<u8>,
	fail_next_connect: bool,
	fail_next_read: bool,
	fail_next_write: bool,
	short_next_write: bool,
}

#[derive(Debug, Default)]
struct Inner {
	state: Mutex<State>,
	changed: Condvar,
}

impl Inner {
	/// Applies `change` to the state under the lock, then wakes every waiter.
	fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
		let result = change(&mut self.state.lock());
		self.changed.notify_all();
		result
	}
}

/// Controls the mocked pipe of a [`Bridge::new_mocked`](crate::Bridge::new_mocked) bridge.
///
/// It plays the pipe client and injects failures into the bridge's next pipe
/// operations. Clones control the same pipe.
#[derive(Clone, Debug)]
pub struct MockCtrl {
	inner: Arc<Inner>,
}

impl MockCtrl {
	/// Opens the pipe as a new client; the bridge accepts it when it next waits for one.
	pub fn connect(&self) {
		self.inner.update(|s| {
			s.client_waiting = true;
			s.client_closed = false;
			s.to_bridge.clear();
			s.to_client.clear();
		});
	}

	/// Writes `data` from the client to the bridge.
	pub fn write(&self, data: &[u8]) {
		self.inner.update(|s| s.to_bridge.extend(data));
	}

	/// Returns the bytes the bridge wrote to the client, waiting up to `timeout` for any.
	#[must_use]
	pub fn read(&self, timeout: Duration) -> Vec<u8> {
		let mut state = self.inner.state.lock();
		self.inner.changed.wait_while_for(&mut state, |s| s.to_client.is_empty(), timeout);
		std::mem::take(&mut state.to_client)
	}

	/// Closes the client's end of the pipe.
	pub fn disconnect(&self) {
		self.inner.update(|s| s.client_closed = true);
	}

	/// Whether the bridge has a client connected.
	#[must_use]
	pub fn is_connected(&self) -> bool {
		self.inner.state.lock().connected
	}

	/// Makes the bridge's next wait for a client fail.
	pub fn fail_next_connect(&self) {
		self.inner.update(|s| s.fail_next_connect = true);
	}

	/// Makes the bridge's next read from the client fail.
	pub fn fail_next_read(&self) {
		self.inner.update(|s| s.fail_next_read = true);
	}

	/// Makes the bridge's next write to the client fail.
	pub fn fail_next_write(&self) {
		self.inner.update(|s| s.fail_next_write = true);
	}

	/// Makes the bridge's next write to the client transfer only half of its bytes.
	pub fn short_next_write(&self) {
		self.inner.update(|s| s.short_next_write = true);
	}
}

/// The bridge's side of the mocked pipe.
pub(crate) struct Pipe {
	inner: Arc<Inner>,
}

impl fmt::Debug for Pipe {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("mock::Pipe").finish_non_exhaustive()
	}
}

/// Closing the instance ends the connection; unread bytes stay readable.
impl Drop for Pipe {
	fn drop(&mut self) {
		self.inner.update(|state| state.connected = false);
	}
}

/// Creates a mocked pipe and its controller.
pub(crate) fn pipe() -> (Pipe, MockCtrl) {
	let inner = Arc::new(Inner::default());
	(Pipe { inner: Arc::clone(&inner) }, MockCtrl { inner })
}

fn failed(code: u32) -> PipeIo {
	PipeIo::Failed(WIN32_ERROR(code).into())
}

impl Pipe {
	pub(crate) fn connect(&self, shutdown: &Shutdown) -> PipeIo {
		let mut state = self.inner.state.lock();
		loop {
			if std::mem::take(&mut state.fail_next_connect) {
				return failed(ERROR_GEN_FAILURE);
			}
			if std::mem::take(&mut state.client_waiting) {
				state.connected = true;
				return PipeIo::Done(0);
			}
			if shutdown.is_signalled() {
				return PipeIo::Shutdown;
			}
			self.inner.changed.wait_for(&mut state, POLL_INTERVAL);
		}
	}

	pub(crate) fn read(&self, shutdown: &Shutdown, buf: &mut [u8]) -> PipeIo {
		let mut state = self.inner.state.lock();
		loop {
			if std::mem::take(&mut state.fail_next_read) {
				return failed(ERROR_GEN_FAILURE);
			}
			if !state.connected {
				return failed(ERROR_PIPE_NOT_CONNECTED as u32);
			}
			if !state.to_bridge.is_empty() {
				let n = buf.len().min(state.to_bridge.len());
				for (slot, byte) in buf.iter_mut().zip(state.to_bridge.drain(..n)) {
					*slot = byte;
				}
				return PipeIo::Done(u32::try_from(n).unwrap_or(u32::MAX));
			}
			if state.client_closed {
				return failed(ERROR_BROKEN_PIPE as u32);
			}
			if shutdown.is_signalled() {
				return PipeIo::Shutdown;
			}
			self.inner.changed.wait_for(&mut state, POLL_INTERVAL);
		}
	}

	pub(crate) fn write(&self, data: &[u8]) -> PipeIo {
		self.inner.update(|state| {
			if std::mem::take(&mut state.fail_next_write) {
				failed(ERROR_GEN_FAILURE)
			} else if !state.connected {
				failed(ERROR_PIPE_NOT_CONNECTED as u32)
			} else if state.client_closed {
				failed(ERROR_NO_DATA as u32)
			} else {
				let n = if std::mem::take(&mut state.short_next_write) {
					data.len() / 2
				} else {
					data.len()
				};
				state.to_client.extend_from_slice(&data[..n]);
				PipeIo::Done(u32::try_from(n).unwrap_or(u32::MAX))
			}
		})
	}

	/// Resets the current connection; a client still waiting to be accepted keeps its state.
	pub(crate) fn disconnect(&self) {
		self.inner.update(|state| {
			state.connected = false;
			state.to_client.clear();
			if !state.client_waiting {
				state.client_closed = false;
				state.to_bridge.clear();
			}
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn early_client_write_survives_accept() {
		let (pipe, ctrl) = super::pipe();
		let shutdown = Shutdown::new().expect("shutdown event");
		ctrl.connect();
		ctrl.write(b"early");
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));

		shutdown.signal();
		let mut buf = [0u8; 8];
		assert!(matches!(pipe.read(&shutdown, &mut buf), PipeIo::Done(5)));
		assert_eq!(&buf[..5], b"early");
	}

	#[test]
	fn client_closed_before_accept_fails_read() {
		let (pipe, ctrl) = super::pipe();
		let shutdown = Shutdown::new().expect("shutdown event");
		ctrl.connect();
		ctrl.disconnect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));
		assert!(matches!(
			pipe.read(&shutdown, &mut [0u8; 8]),
			PipeIo::Failed(e) if e.code() == WIN32_ERROR(ERROR_BROKEN_PIPE as u32).into()
		));
	}

	#[test]
	fn bridge_disconnect_keeps_a_waiting_client_closed() {
		let (pipe, ctrl) = super::pipe();
		let shutdown = Shutdown::new().expect("shutdown event");
		ctrl.connect();
		ctrl.disconnect();
		ctrl.fail_next_connect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Failed(_)));
		pipe.disconnect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));
		assert!(matches!(
			pipe.read(&shutdown, &mut [0u8; 8]),
			PipeIo::Failed(e) if e.code() == WIN32_ERROR(ERROR_BROKEN_PIPE as u32).into()
		));
	}

	#[test]
	fn bridge_disconnect_keeps_a_waiting_client_input() {
		let (pipe, ctrl) = super::pipe();
		let shutdown = Shutdown::new().expect("shutdown event");
		ctrl.connect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));
		ctrl.connect();
		ctrl.write(b"early");
		pipe.disconnect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));

		shutdown.signal();
		let mut buf = [0u8; 8];
		assert!(matches!(pipe.read(&shutdown, &mut buf), PipeIo::Done(5)));
		assert_eq!(&buf[..5], b"early");
	}

	#[test]
	fn bridge_disconnect_discards_unread_client_data() {
		let (pipe, ctrl) = super::pipe();
		let shutdown = Shutdown::new().expect("shutdown event");
		ctrl.connect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));
		assert!(matches!(pipe.write(b"lost"), PipeIo::Done(4)));
		pipe.disconnect();
		assert_eq!(ctrl.read(Duration::ZERO), b"");
	}

	#[test]
	fn read_accepts_unbounded_timeout() {
		let (pipe, ctrl) = super::pipe();
		let shutdown = Shutdown::new().expect("shutdown event");
		ctrl.connect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));
		assert!(matches!(pipe.write(b"x"), PipeIo::Done(1)));
		assert_eq!(ctrl.read(Duration::MAX), b"x");
	}

	#[test]
	fn closing_the_instance_disconnects_the_client() {
		let (pipe, ctrl) = super::pipe();
		let shutdown = Shutdown::new().expect("shutdown event");
		ctrl.connect();
		assert!(matches!(pipe.connect(&shutdown), PipeIo::Done(_)));
		assert!(matches!(pipe.write(b"tail"), PipeIo::Done(4)));
		drop(pipe);
		assert!(!ctrl.is_connected());
		assert_eq!(ctrl.read(Duration::ZERO), b"tail");
	}
}
