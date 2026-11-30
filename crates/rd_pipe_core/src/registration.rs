// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Registration module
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

//! Registers the plugin with COM, the Remote Desktop client and Citrix.
//!
//! Every function writes or removes keys below the key it is given, normally
//! `HKEY_CURRENT_USER` or `HKEY_LOCAL_MACHINE`. Each `add_*` function and
//! `remove_citrix` runs in a registry transaction and commits all of its
//! changes or none.
//!
//! - The COM in-process server lives under `SOFTWARE\Classes\CLSID\{CLSID}`,
//!   with the DLL path in `InprocServer32` and the channel names in the
//!   `ChannelNames` value.
//! - The Remote Desktop client add-in lives under
//!   `Software\Microsoft\Terminal Server Client\Default\AddIns\RdPipe`.
//! - The Citrix module (x86 only) lives under
//!   `SOFTWARE\Citrix\ICA Client\Engine\Configuration\Advanced\Modules`.

use std::fmt;
use tracing::{Level, event, instrument};
use windows_core::GUID;
use windows_registry::{Key, Transaction};

use crate::{CLSID, Error};

/// Name the plugin registers under: COM class name, add-in key and Citrix module.
const RD_PIPE_PLUGIN_NAME: &str = "RdPipe";
/// Key that holds COM class registrations.
const COM_CLS_FOLDER: &str = r"SOFTWARE\Classes\CLSID";
/// `REG_MULTI_SZ` value of the class key that lists the channel names.
pub(crate) const COM_CLS_CHANNEL_NAMES_VALUE_NAME: &str = "ChannelNames";
/// Subkey of the class key that names the in-process server DLL.
const COM_IMPROC_SERVER_FOLDER_NAME: &str = "InprocServer32";
/// Key that holds the Remote Desktop client's add-ins.
const TS_ADD_INS_FOLDER: &str = r"Software\Microsoft\Terminal Server Client\Default\AddIns";
/// Subkey of the add-ins key for this plugin.
const TS_ADD_IN_RD_PIPE_FOLDER_NAME: &str = RD_PIPE_PLUGIN_NAME;
/// Add-in value that holds the plugin's class identifier.
const TS_ADD_IN_NAME_VALUE_NAME: &str = "Name";
/// Add-in value that enables the add-in.
const TS_ADD_IN_VIEW_ENABLED_VALUE_NAME: &str = "View Enabled";
/// Key that holds the Citrix client's modules.
#[cfg(target_arch = "x86")]
const CTX_MODULES_FOLDER: &str =
	r"SOFTWARE\Citrix\ICA Client\Engine\Configuration\Advanced\Modules";
/// `DVCAdapter` value that lists the Citrix DVC plugins, comma-separated.
#[cfg(target_arch = "x86")]
const CTX_MODULE_DVC_ADAPTER_PLUGINS_VALUE_NAME: &str = "DvcPlugins";

/// Flag letter that selects the COM in-process server.
const CMD_COM_SERVER: char = 'c';
/// Flag letter that selects the Remote Desktop client add-in.
const CMD_MSTS: char = 'r';
/// Flag letter that selects the Citrix module.
const CMD_CITRIX: char = 'x';
/// Flag letter that selects `HKEY_LOCAL_MACHINE` instead of `HKEY_CURRENT_USER`.
const CMD_LOCAL_MACHINE: char = 'm';

/// Registrations selected by the flag string passed to `DllInstall`.
#[expect(clippy::struct_excessive_bools, reason = "one field per flag letter")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags {
	/// `c`: the COM in-process server.
	pub com_server: bool,
	/// `r`: the Remote Desktop client add-in.
	pub msts: bool,
	/// `x`: the Citrix module.
	pub citrix: bool,
	/// `m`: write to `HKEY_LOCAL_MACHINE` instead of `HKEY_CURRENT_USER`.
	pub local_machine: bool,
}

impl Flags {
	/// Parses a flag string such as `"crm"`, ignoring case and unknown letters.
	#[must_use]
	pub fn parse(flags: &str) -> Self {
		let flags = flags.to_lowercase();
		Self {
			com_server: flags.contains(CMD_COM_SERVER),
			msts: flags.contains(CMD_MSTS),
			citrix: flags.contains(CMD_CITRIX),
			local_machine: flags.contains(CMD_LOCAL_MACHINE),
		}
	}
}

/// Returns the plugin's CLSID in braces, as the registry stores it.
fn clsid_braced() -> String {
	format!("{{{:?}}}", GUID::from_u128(CLSID))
}

/// Returns the plugin's class key path, relative to a registry root.
pub(crate) fn clsid_key() -> String {
	format!(r"{COM_CLS_FOLDER}\{}", clsid_braced())
}

/// Logs a value write at TRACE.
fn trace_set_value(value: &str) {
	event!(name: "registration.value.set", Level::TRACE, registry.value = value, "setting value {{registry.value}}");
}

/// Logs a key creation at TRACE.
fn trace_create_key(key: &dyn fmt::Display) {
	event!(name: "registration.key.create", Level::TRACE, registry.key = %key, "creating key {{registry.key}}");
}

/// Logs a key open at TRACE.
fn trace_open_key(key: &dyn fmt::Display) {
	event!(name: "registration.key.open", Level::TRACE, registry.key = %key, "opening key {{registry.key}}");
}

/// Logs a key tree removal at TRACE.
fn trace_remove_tree(key: &dyn fmt::Display) {
	event!(name: "registration.key.remove_tree", Level::TRACE, registry.key = %key, "removing key tree {{registry.key}}");
}

/// Registers the COM in-process server at `dll_path` with its channel names.
///
/// # Errors
///
/// Returns an error if a key or value cannot be written or the transaction
/// cannot be committed.
#[instrument(
	skip_all,
	fields(
		parent_key = ?parent_key,
		file.name = %std::path::Path::new(dll_path).file_name().unwrap_or_default().display(),
		channel.names = ?channel_names,
	)
)]
pub fn add_inproc_server(
	parent_key: &Key,
	dll_path: &str,
	channel_names: &[&str],
) -> Result<(), Error> {
	event!(
		name: "registration.inproc_server.add",
		Level::DEBUG,
		"adding COM in-process server registration"
	);
	event!(name: "registration.transaction.create", Level::TRACE, "creating registry transaction");
	let t = Transaction::new()?;
	let key_path = clsid_key();
	trace_create_key(&key_path);
	let key = parent_key.options().write().create().transaction(&t).open(&key_path)?;
	event!(name: "registration.value.set_default", Level::TRACE, "setting default value");
	key.set_string("", RD_PIPE_PLUGIN_NAME)?;
	trace_set_value(COM_CLS_CHANNEL_NAMES_VALUE_NAME);
	key.set_multi_string(COM_CLS_CHANNEL_NAMES_VALUE_NAME, channel_names)?;
	trace_create_key(&format_args!(r"{key_path}\{COM_IMPROC_SERVER_FOLDER_NAME}"));
	let key = key.options().write().create().transaction(&t).open(COM_IMPROC_SERVER_FOLDER_NAME)?;
	event!(name: "registration.value.set_default", Level::TRACE, "setting default value");
	key.set_string("", dll_path)?;
	trace_set_value("ThreadingModel");
	key.set_string("ThreadingModel", "Free")?;
	event!(name: "registration.transaction.commit", Level::TRACE, "committing registry transaction");
	Ok(t.commit()?)
}

/// Removes the COM in-process server registration.
///
/// # Errors
///
/// Returns an error if the class key cannot be opened or removed.
pub fn remove_inproc_server(parent_key: &Key) -> Result<(), Error> {
	delete_key(parent_key, COM_CLS_FOLDER, &clsid_braced())
}

/// Registers the plugin as a Remote Desktop client add-in.
///
/// # Errors
///
/// Returns an error if a key or value cannot be written or the transaction
/// cannot be committed.
#[instrument]
pub fn add_msts(parent_key: &Key) -> Result<(), Error> {
	event!(
		name: "registration.msts.add",
		Level::DEBUG,
		"adding Remote Desktop client add-in registration"
	);
	event!(name: "registration.transaction.create", Level::TRACE, "creating registry transaction");
	let t = Transaction::new()?;
	let key_path = format!(r"{TS_ADD_INS_FOLDER}\{TS_ADD_IN_RD_PIPE_FOLDER_NAME}");
	trace_create_key(&key_path);
	let key = parent_key.options().write().create().transaction(&t).open(&key_path)?;
	trace_set_value(TS_ADD_IN_NAME_VALUE_NAME);
	key.set_string(TS_ADD_IN_NAME_VALUE_NAME, clsid_braced())?;
	trace_set_value(TS_ADD_IN_VIEW_ENABLED_VALUE_NAME);
	key.set_u32(TS_ADD_IN_VIEW_ENABLED_VALUE_NAME, 1)?;
	event!(name: "registration.transaction.commit", Level::TRACE, "committing registry transaction");
	Ok(t.commit()?)
}

/// Removes the Remote Desktop client add-in registration.
///
/// # Errors
///
/// Returns an error if the add-ins key cannot be opened or the add-in removed.
pub fn remove_msts(parent_key: &Key) -> Result<(), Error> {
	delete_key(parent_key, TS_ADD_INS_FOLDER, TS_ADD_IN_RD_PIPE_FOLDER_NAME)
}

#[instrument]
fn delete_key(parent_key: &Key, reg_path: &str, sub_key: &str) -> Result<(), Error> {
	event!(
		name: "registration.key.delete",
		Level::DEBUG,
		registry.key = %format_args!(r"{reg_path}\{sub_key}"),
		"deleting key {{registry.key}}"
	);
	trace_open_key(&reg_path);
	let key = parent_key.options().read().write().open(reg_path)?;
	trace_remove_tree(&format_args!(r"{reg_path}\{sub_key}"));
	Ok(key.remove_tree(sub_key)?)
}

/// Registers the plugin as a Citrix DVC adapter module.
///
/// # Errors
///
/// Returns an error if the Citrix modules key is missing, a key or value
/// cannot be written, or the transaction cannot be committed.
#[cfg(target_arch = "x86")]
#[instrument]
pub fn add_citrix(parent_key: &Key) -> Result<(), Error> {
	event!(name: "registration.citrix.add", Level::DEBUG, "adding Citrix module registration");
	event!(name: "registration.transaction.create", Level::TRACE, "creating registry transaction");
	let t = Transaction::new()?;
	trace_open_key(&CTX_MODULES_FOLDER);
	let modules_key = parent_key.options().read().transaction(&t).open(CTX_MODULES_FOLDER)?;
	let key_name = format!("DVCPlugin_{}", RD_PIPE_PLUGIN_NAME);
	trace_create_key(&key_name);
	let key = modules_key.options().read().write().create().transaction(&t).open(key_name)?;
	trace_set_value("DvcNames");
	key.set_string("DvcNames", RD_PIPE_PLUGIN_NAME)?;
	trace_set_value("PluginClassId");
	key.set_string("PluginClassId", clsid_braced())?;
	trace_open_key(&"DVCAdapter");
	let key = modules_key.options().read().write().transaction(&t).open("DVCAdapter")?;
	let plugins: String = key.get_string(CTX_MODULE_DVC_ADAPTER_PLUGINS_VALUE_NAME)?;
	event!(
		name: "registration.citrix.plugins",
		Level::TRACE,
		registry.data = %plugins,
		"current DVC adapter plugins: {{registry.data}}"
	);
	let mut plugins_list = plugins.split(',').collect::<Vec<&str>>();
	if !plugins_list.contains(&RD_PIPE_PLUGIN_NAME) {
		event!(
			name: "registration.citrix.plugin_add",
			Level::DEBUG,
			registry.data = ?plugins_list,
			"adding RdPipe to DVC adapter plugins {{registry.data}}"
		);
		plugins_list.push(RD_PIPE_PLUGIN_NAME);
		trace_set_value(CTX_MODULE_DVC_ADAPTER_PLUGINS_VALUE_NAME);
		key.set_string(CTX_MODULE_DVC_ADAPTER_PLUGINS_VALUE_NAME, plugins_list.join(","))?;
	}
	event!(name: "registration.transaction.commit", Level::TRACE, "committing registry transaction");
	Ok(t.commit()?)
}

/// Removes the Citrix DVC adapter module registration.
///
/// # Errors
///
/// Returns an error if the Citrix modules key is missing, a key or value
/// cannot be changed, or the transaction cannot be committed.
#[cfg(target_arch = "x86")]
#[instrument]
pub fn remove_citrix(parent_key: &Key) -> Result<(), Error> {
	event!(name: "registration.citrix.remove", Level::DEBUG, "removing Citrix module registration");
	event!(name: "registration.transaction.create", Level::TRACE, "creating registry transaction");
	let t = Transaction::new()?;
	trace_open_key(&CTX_MODULES_FOLDER);
	let modules_key =
		parent_key.options().read().write().transaction(&t).open(CTX_MODULES_FOLDER)?;
	trace_open_key(&"DVCAdapter");
	let key = modules_key.options().read().write().transaction(&t).open("DVCAdapter")?;
	let plugins = key.get_string(CTX_MODULE_DVC_ADAPTER_PLUGINS_VALUE_NAME)?;
	event!(
		name: "registration.citrix.plugins",
		Level::TRACE,
		registry.data = %plugins,
		"current DVC adapter plugins: {{registry.data}}"
	);
	let mut plugins_list = plugins.split(',').collect::<Vec<&str>>();
	if plugins_list.contains(&RD_PIPE_PLUGIN_NAME) {
		event!(
			name: "registration.citrix.plugin_remove",
			Level::DEBUG,
			registry.data = ?plugins_list,
			"removing RdPipe from DVC adapter plugins {{registry.data}}"
		);
		plugins_list.retain(|s| s != &RD_PIPE_PLUGIN_NAME);
		trace_set_value(CTX_MODULE_DVC_ADAPTER_PLUGINS_VALUE_NAME);
		key.set_string(CTX_MODULE_DVC_ADAPTER_PLUGINS_VALUE_NAME, plugins_list.join(","))?;
	}
	let key_name = format!("DVCPlugin_{}", RD_PIPE_PLUGIN_NAME);
	trace_remove_tree(&key_name);
	modules_key.remove_tree(key_name)?;
	event!(name: "registration.transaction.commit", Level::TRACE, "committing registry transaction");
	Ok(t.commit()?)
}

#[cfg(test)]
mod tests {
	use super::Flags;

	#[test]
	fn parse_reads_each_flag() {
		assert_eq!(Flags::parse("c"), Flags { com_server: true, ..Flags::default() });
		assert_eq!(Flags::parse("r"), Flags { msts: true, ..Flags::default() });
		assert_eq!(Flags::parse("x"), Flags { citrix: true, ..Flags::default() });
		assert_eq!(Flags::parse("m"), Flags { local_machine: true, ..Flags::default() });
	}

	#[test]
	fn parse_ignores_case() {
		let all = Flags { com_server: true, msts: true, citrix: true, local_machine: true };
		assert_eq!(Flags::parse("CrXm"), all);
	}

	#[test]
	fn parse_ignores_unknown_letters() {
		assert_eq!(Flags::parse("zq"), Flags::default());
		assert_eq!(Flags::parse("c?r"), Flags { com_server: true, msts: true, ..Flags::default() });
	}
}
