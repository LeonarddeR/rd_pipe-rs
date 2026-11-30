// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Plugin settings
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

//! Reads the plugin's settings from the registry.
//!
//! The settings are values of the plugin's class key,
//! `SOFTWARE\Classes\CLSID\{D1F74DC7-9FDE-45BE-9251-FA72D4064DA3}`, below a
//! registry root such as `HKEY_CURRENT_USER`:
//!
//! - `ChannelNames` (`REG_MULTI_SZ`): the dynamic virtual channels to listen on.
//! - `LogLevel` (`REG_DWORD`): the log level, 1 (errors) to 5 (trace).

use std::collections::BTreeSet;
use tracing::instrument;
use windows_registry::Key;

use crate::Error;
use crate::registration::{COM_CLS_CHANNEL_NAMES_VALUE_NAME, clsid_key};

/// `REG_DWORD` value of the class key that holds the log level.
const LOG_LEVEL_VALUE_NAME: &str = "LogLevel";

/// Returns the channel names configured below `keys`, merged, without empty names.
///
/// A key without the setting contributes no names.
#[must_use]
pub fn channel_names(keys: &[&Key]) -> BTreeSet<String> {
	keys.iter()
		.flat_map(|key| read_channel_names(key).unwrap_or_default())
		.filter(|name| !name.is_empty())
		.collect()
}

#[instrument]
fn read_channel_names(parent_key: &Key) -> windows_core::Result<Vec<String>> {
	let sub_key = parent_key.open(clsid_key())?;
	sub_key.get_multi_string(COM_CLS_CHANNEL_NAMES_VALUE_NAME)
}

/// Reads the `LogLevel` value below `key`.
///
/// # Errors
///
/// Returns an error if the class key or the value is missing, or the value is
/// not a `REG_DWORD`.
pub fn log_level(key: &Key) -> Result<u32, Error> {
	let sub_key = key.open(clsid_key())?;
	Ok(sub_key.get_u32(LOG_LEVEL_VALUE_NAME)?)
}
