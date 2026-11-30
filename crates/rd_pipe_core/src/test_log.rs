// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Captures tracing output in unit tests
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

//! Captures tracing output in unit tests.

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

/// Runs `f` with every TRACE event on this thread formatted into the returned string.
pub(crate) fn capture_logs(f: impl FnOnce()) -> String {
	#[derive(Clone, Default)]
	struct Buffer(Arc<Mutex<Vec<u8>>>);

	impl Write for Buffer {
		fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
			self.0.lock().unwrap().extend_from_slice(buf);
			Ok(buf.len())
		}

		fn flush(&mut self) -> io::Result<()> {
			Ok(())
		}
	}

	let buffer = Buffer::default();
	let subscriber = tracing_subscriber::fmt()
		.with_max_level(tracing::Level::TRACE)
		.with_ansi(false)
		.with_writer({
			let buffer = buffer.clone();
			move || buffer.clone()
		})
		.finish();
	tracing::subscriber::with_default(subscriber, f);
	String::from_utf8(buffer.0.lock().unwrap().clone()).unwrap()
}
