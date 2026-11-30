// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Error type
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

use std::backtrace::{Backtrace, BacktraceStatus};
use std::fmt;
use std::io;
use windows_core::WIN32_ERROR;

use crate::bindings::Windows::Win32::{E_UNEXPECTED, ERROR_PIPE_NOT_CONNECTED};

/// An error from a bridge, the registry or a Windows API call.
///
/// [`Error::hresult`] gives the `HRESULT` that represents the error over COM.
#[derive(Debug)]
pub struct Error {
	kind: ErrorKind,
	backtrace: Backtrace,
}

#[derive(Debug)]
enum ErrorKind {
	/// A Windows API call failed.
	Windows(windows_core::Error),
	/// No pipe client is connected to receive data.
	NotConnected,
	/// A thread could not be spawned.
	Spawn(io::Error),
}

impl Error {
	fn new(kind: ErrorKind) -> Self {
		Self { kind, backtrace: Backtrace::capture() }
	}

	pub(crate) fn not_connected() -> Self {
		Self::new(ErrorKind::NotConnected)
	}

	pub(crate) fn spawn(error: io::Error) -> Self {
		Self::new(ErrorKind::Spawn(error))
	}

	/// Whether no pipe client was connected to receive the data.
	#[must_use]
	pub fn is_not_connected(&self) -> bool {
		matches!(self.kind, ErrorKind::NotConnected)
	}

	/// Returns the `HRESULT` that represents this error.
	///
	/// A failed Windows API call keeps its own code. A missing pipe client is
	/// `HRESULT_FROM_WIN32(ERROR_PIPE_NOT_CONNECTED)` and a failed thread spawn
	/// is `E_UNEXPECTED`.
	#[must_use]
	pub fn hresult(&self) -> i32 {
		match &self.kind {
			ErrorKind::Windows(e) => e.code().0,
			ErrorKind::NotConnected => WIN32_ERROR(ERROR_PIPE_NOT_CONNECTED as u32).to_hresult().0,
			ErrorKind::Spawn(_) => E_UNEXPECTED.0,
		}
	}
}

impl fmt::Display for Error {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		match &self.kind {
			ErrorKind::Windows(e) => write!(f, "Windows API call failed: {e}")?,
			ErrorKind::NotConnected => f.write_str("no pipe client is connected")?,
			ErrorKind::Spawn(e) => write!(f, "failed to spawn a thread: {e}")?,
		}
		if self.backtrace.status() == BacktraceStatus::Captured {
			write!(f, "\n{}", self.backtrace)?;
		}
		Ok(())
	}
}

impl std::error::Error for Error {
	fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
		match &self.kind {
			ErrorKind::Windows(e) => Some(e),
			ErrorKind::Spawn(e) => Some(e),
			ErrorKind::NotConnected => None,
		}
	}
}

impl From<windows_core::Error> for Error {
	fn from(error: windows_core::Error) -> Self {
		Self::new(ErrorKind::Windows(error))
	}
}
