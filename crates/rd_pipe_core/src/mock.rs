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
use std::time::{Duration, Instant};
use windows_core::WIN32_ERROR;

use crate::bindings::Windows::Win32::{ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED};
use crate::bridge::PipeIo;
use crate::overlapped::Shutdown;

/// `ERROR_GEN_FAILURE`: the code of every injected failure.
const ERROR_GEN_FAILURE: u32 = 31;
/// How often a blocked mock operation rechecks its shutdown signal.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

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
		self.update(|s| s.client_waiting = true);
	}

	/// Writes `data` from the client to the bridge.
	pub fn write(&self, data: &[u8]) {
		self.update(|s| s.to_bridge.extend(data));
	}

	/// Returns the bytes the bridge wrote to the client, waiting up to `timeout` for any.
	#[must_use]
	pub fn read(&self, timeout: Duration) -> Vec<u8> {
		let deadline = Instant::now() + timeout;
		let mut state = self.inner.state.lock();
		while state.to_client.is_empty() && Instant::now() < deadline {
			self.inner.changed.wait_until(&mut state, deadline);
		}
		std::mem::take(&mut state.to_client)
	}

	/// Closes the client's end of the pipe.
	pub fn disconnect(&self) {
		self.update(|s| s.client_closed = true);
	}

	/// Whether the bridge has a client connected.
	#[must_use]
	pub fn is_connected(&self) -> bool {
		self.inner.state.lock().connected
	}

	/// Makes the bridge's next wait for a client fail.
	pub fn fail_next_connect(&self) {
		self.update(|s| s.fail_next_connect = true);
	}

	/// Makes the bridge's next read from the client fail.
	pub fn fail_next_read(&self) {
		self.update(|s| s.fail_next_read = true);
	}

	/// Makes the bridge's next write to the client fail.
	pub fn fail_next_write(&self) {
		self.update(|s| s.fail_next_write = true);
	}

	/// Makes the bridge's next write to the client transfer only half of its bytes.
	pub fn short_next_write(&self) {
		self.update(|s| s.short_next_write = true);
	}

	fn update(&self, change: impl FnOnce(&mut State)) {
		change(&mut self.inner.state.lock());
		self.inner.changed.notify_all();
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

/// Creates a mocked pipe and its controller.
pub(crate) fn pipe() -> (Pipe, MockCtrl) {
	let inner = Arc::new(Inner::default());
	(Pipe { inner: inner.clone() }, MockCtrl { inner })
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
				state.client_closed = false;
				state.to_bridge.clear();
				state.to_client.clear();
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
				return PipeIo::Done(n as u32);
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
		let mut state = self.inner.state.lock();
		let result = if std::mem::take(&mut state.fail_next_write) {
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
			PipeIo::Done(n as u32)
		};
		drop(state);
		self.inner.changed.notify_all();
		result
	}

	pub(crate) fn disconnect(&self) {
		let mut state = self.inner.state.lock();
		state.connected = false;
		state.client_closed = false;
		state.to_bridge.clear();
		drop(state);
		self.inner.changed.notify_all();
	}
}
