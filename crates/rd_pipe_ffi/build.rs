// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Build script: adds version information to rd_pipe.dll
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

use std::time::UNIX_EPOCH;
use winresource::{VersionInfo, WindowsResource};

const LANGUAGE_EN_US: u16 = 0x0409;
const VFT_DLL: u64 = 2;
/// Average length of a calendar year.
const SECONDS_PER_YEAR: u64 = 31_556_952;

fn main() -> std::io::Result<()> {
	let author = env!("CARGO_PKG_AUTHORS").split(" <").next().unwrap_or_default();
	let since_1970 = UNIX_EPOCH.elapsed().expect("clock is set before 1970");
	let year = 1970 + since_1970.as_secs() / SECONDS_PER_YEAR;

	WindowsResource::new()
		.set_language(LANGUAGE_EN_US)
		.set_version_info(VersionInfo::FILETYPE, VFT_DLL)
		.set("ProductName", "RD Pipe")
		.set("FileDescription", env!("CARGO_PKG_DESCRIPTION"))
		.set("CompanyName", author)
		.set("LegalCopyright", &format!("Copyright (C) 2022-{year} {author}"))
		.set("InternalName", "rd_pipe")
		.set("OriginalFilename", "rd_pipe.dll")
		.compile()
}
