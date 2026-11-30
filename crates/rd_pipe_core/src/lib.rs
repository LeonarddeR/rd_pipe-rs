// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Core library entrypoint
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

//! Bridges Remote Desktop dynamic virtual channels to named pipes.
//!
//! A [`Bridge`] serves one named-pipe instance for one open dynamic virtual
//! channel. Bytes a pipe client writes go to the channel writer, and bytes
//! passed to [`Bridge::send`] go to the pipe client. The bridge writes XON
//! (`0x11`) to the channel when a client connects and XOFF (`0x13`) when the
//! client disconnects while the channel is open.
//!
//! [`pipe_name`] builds the pipe path. The pipe accepts only the logon session
//! of the current process token. Pipe I/O is overlapped Win32 I/O on two
//! threads per bridge: a pump that accepts clients and reads from them, and a
//! writer that drains queued channel data into the pipe.
//!
//! [`registration`] adds and removes the COM, Remote Desktop client and Citrix
//! registrations. [`config`] reads the plugin's registry settings.
//!
//! # Examples
//!
//! ```no_run
//! use rd_pipe_core::{Bridge, pipe_name};
//!
//! # fn main() -> Result<(), rd_pipe_core::Error> {
//! let pipe = pipe_name("Example", 1);
//! let bridge = Bridge::new(&pipe, || Ok(std::io::sink()))?;
//! // Data received on the channel goes to the connected pipe client.
//! if let Err(e) = bridge.send(b"hello") {
//!     assert!(e.is_not_connected());
//! }
//! bridge.close();
//! # Ok(())
//! # }
//! ```

#[expect(
	non_snake_case,
	non_camel_case_types,
	non_upper_case_globals,
	clippy::upper_case_acronyms,
	clippy::too_many_arguments,
	clippy::ptr_as_ptr,
	clippy::cast_possible_wrap,
	clippy::unreadable_literal
)]
mod bindings;
mod bridge;
pub mod config;
mod error;
#[cfg(feature = "test-util")]
mod mock;
mod overlapped;
pub mod registration;
mod security;
#[cfg(test)]
mod test_log;

#[doc(inline)]
pub use bridge::{Bridge, pipe_name};
#[doc(inline)]
pub use error::Error;
#[cfg(feature = "test-util")]
#[doc(inline)]
pub use mock::MockCtrl;

/// Class identifier of the plugin's COM class, `{D1F74DC7-9FDE-45BE-9251-FA72D4064DA3}`.
pub const CLSID: u128 = 0xD1F7_4DC7_9FDE_45BE_9251_FA72_D406_4DA3;

const _: () = {
	const fn assert_send_sync<T: Send + Sync>() {}
	assert_send_sync::<Bridge>();
	assert_send_sync::<Error>();
};
