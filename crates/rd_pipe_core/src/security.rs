// RD Pipe: Windows Remote Desktop Services Dynamic Virtual Channel implementation using named pipes, written in Rust
// Security descriptor helper module
// Copyright (C) 2025 Leonard de Ruijter <alderuijter@gmail.com>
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

use std::ops::Deref;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use tracing::{Level, event, instrument};
use windows_core::{BOOL, HSTRING, PWSTR, Result, WIN32_ERROR};

use crate::bindings::Windows::Win32::{
	ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, ERROR_NOT_FOUND,
	GetCurrentProcess, GetTokenInformation, HANDLE, HLOCAL, LocalFree, OpenProcessToken,
	PSECURITY_DESCRIPTOR, SDDL_REVISION_1, SE_GROUP_LOGON_ID, SECURITY_ATTRIBUTES,
	SID_AND_ATTRIBUTES, TOKEN_GROUPS, TOKEN_QUERY, TokenGroups,
};

/// Memory allocated by Win32 on the local heap; freed with `LocalFree` on drop.
struct LocalMem(HLOCAL);

impl Drop for LocalMem {
	fn drop(&mut self) {
		// SAFETY: `self.0` was allocated by Win32 on the local heap and is freed only here.
		unsafe {
			LocalFree(self.0);
		}
	}
}

/// Size of `SECURITY_ATTRIBUTES` in bytes, for its `nLength` member.
#[expect(clippy::cast_possible_truncation, reason = "the struct is a few dozen bytes")]
const SECURITY_ATTRIBUTES_SIZE: u32 = size_of::<SECURITY_ATTRIBUTES>() as u32;

/// `SECURITY_ATTRIBUTES` whose security descriptor is freed when the value drops.
pub(crate) struct SecurityAttributes {
	attributes: SECURITY_ATTRIBUTES,
	_descriptor: LocalMem,
}

impl SecurityAttributes {
	/// Converts an SDDL string into security attributes.
	#[instrument(skip_all)]
	pub(crate) fn from_sddl(sddl: &str) -> Result<Self> {
		event!(name: "security.sddl.convert", Level::TRACE, "converting SDDL to security descriptor");
		let mut security_descriptor: PSECURITY_DESCRIPTOR = PSECURITY_DESCRIPTOR::default();
		// SAFETY: the SDDL string and the out pointer are valid for the duration of the call.
		unsafe {
			ConvertStringSecurityDescriptorToSecurityDescriptorW(
				&HSTRING::from(sddl),
				SDDL_REVISION_1 as u32,
				&raw mut security_descriptor,
				None,
			)
		}
		.ok()?;
		Ok(Self {
			attributes: SECURITY_ATTRIBUTES {
				nLength: SECURITY_ATTRIBUTES_SIZE,
				lpSecurityDescriptor: security_descriptor.0,
				bInheritHandle: BOOL::from(false),
			},
			_descriptor: LocalMem(HANDLE(security_descriptor.0)),
		})
	}
}

impl Deref for SecurityAttributes {
	type Target = SECURITY_ATTRIBUTES;

	fn deref(&self) -> &SECURITY_ATTRIBUTES {
		&self.attributes
	}
}

/// Builds the pipe SDDL: read/write for `logon_sid` only, medium integrity label.
pub(crate) fn pipe_sddl(logon_sid: &str) -> String {
	format!("D:(A;;GRGW;;;{logon_sid})S:(ML;;NRNW;;;ME)")
}

/// Returns the logon session SID of the process token as a string.
#[instrument]
pub(crate) fn logon_sid() -> Result<String> {
	// SAFETY: `token` owns the handle from `OpenProcessToken`. `buffer` is u64-aligned and
	// holds the `TOKEN_GROUPS` header and the `GroupCount` entries that `GetTokenInformation`
	// wrote. The SID string stays valid until `_sid_mem` frees it, after it is copied.
	unsafe {
		let mut token: HANDLE = HANDLE::default();
		event!(name: "security.token.open", Level::TRACE, "opening process token");
		OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY as u32, &raw mut token).ok()?;
		let token = OwnedHandle::from_raw_handle(token.0);
		let token = HANDLE(token.as_raw_handle());

		let mut len: u32 = 0;
		event!(name: "security.token_groups.size", Level::TRACE, "getting token group information size");
		let _ = GetTokenInformation(token, TokenGroups, None, 0, &raw mut len);

		// u64-backed buffer keeps the TOKEN_GROUPS cast below properly aligned
		let mut buffer = vec![0u64; (len as usize).div_ceil(size_of::<u64>())];
		event!(
			name: "security.token_groups.read", Level::TRACE,
			security.token_groups.bytes = len,
			"reading {{security.token_groups.bytes}} bytes of token group information"
		);
		GetTokenInformation(
			token,
			TokenGroups,
			Some(buffer.as_mut_ptr().cast()),
			len,
			&raw mut len,
		)
		.ok()?;

		let groups = buffer.as_ptr().cast::<TOKEN_GROUPS>();
		let group_count = (*groups).GroupCount;
		let group_slice = std::slice::from_raw_parts(
			(&raw const (*groups).Groups).cast::<SID_AND_ATTRIBUTES>(),
			group_count as usize,
		);
		event!(
			name: "security.token_groups.count", Level::DEBUG,
			security.token_groups.count = group_count,
			"token has {{security.token_groups.count}} groups"
		);

		for group in group_slice {
			if group.Attributes & SE_GROUP_LOGON_ID != 0 {
				event!(name: "security.logon_sid.found", Level::DEBUG, "found logon SID");
				let mut sid_str: PWSTR = PWSTR::default();
				ConvertSidToStringSidW(group.Sid, &raw mut sid_str).ok()?;
				let _sid_mem = LocalMem(HANDLE(sid_str.0.cast()));
				return Ok(sid_str.to_string()?);
			}
		}
		event!(name: "security.logon_sid.missing", Level::ERROR, "logon SID not found");
		Err(WIN32_ERROR(ERROR_NOT_FOUND as u32).into())
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::test_log::capture_logs;

	#[test]
	fn logon_sid_stays_out_of_logs() {
		let sid = logon_sid().expect("logon SID");
		let sddl = pipe_sddl(&sid);
		let logs = capture_logs(|| {
			logon_sid().expect("logon SID");
			SecurityAttributes::from_sddl(&sddl).expect("security attributes");
			let pipe = crate::pipe_name("redaction", std::process::id() as usize);
			drop(crate::Bridge::new(pipe, || Ok(std::io::sink())).expect("bridge"));
		});
		assert!(!logs.is_empty(), "no events captured");
		assert!(!logs.contains(&sid), "logon SID in logs:\n{logs}");
	}

	#[test]
	fn test_security_attributes_from_sddl_valid() {
		// Test with a basic valid SDDL string
		let sddl = "D:(A;;GA;;;WD)"; // Allow generic all to World
		let result = SecurityAttributes::from_sddl(sddl);

		assert!(result.is_ok());
		let attrs = result.unwrap();
		assert_eq!(
			attrs.nLength,
			u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>()).unwrap()
		);
		assert!(!attrs.lpSecurityDescriptor.is_null());
		assert!(!attrs.bInheritHandle.as_bool());
	}

	#[test]
	fn test_security_attributes_from_sddl_invalid() {
		// Test with an invalid SDDL string
		let sddl = "INVALID_SDDL_STRING";
		let result = SecurityAttributes::from_sddl(sddl);

		// Should fail to convert invalid SDDL
		assert!(result.is_err());
	}

	#[test]
	fn test_security_attributes_from_sddl_with_sid() {
		// Test with SDDL containing a specific SID format
		let sid = "S-1-5-21-0-0-0-500"; // Administrator SID format
		let sddl = format!("D:(A;;GA;;;{sid})");
		let result = SecurityAttributes::from_sddl(&sddl);

		assert!(result.is_ok());
		let attrs = result.unwrap();
		assert!(!attrs.lpSecurityDescriptor.is_null());
	}

	#[test]
	fn test_security_attributes_from_sddl_with_dacl_and_sacl() {
		let sddl = "D:(A;;GRGW;;;S-1-5-5-0-12345)S:(ML;;NRNW;;;ME)";
		let result = SecurityAttributes::from_sddl(sddl);

		assert!(result.is_ok());
		let attrs = result.unwrap();
		assert!(!attrs.lpSecurityDescriptor.is_null());
	}

	#[test]
	fn test_get_logon_sid_returns_string() {
		let sid = logon_sid().expect("logon SID");
		assert!(sid.starts_with("S-1-5-5-"), "not a logon session SID: {sid}");
		assert_eq!(sid.split('-').count(), 6, "not a logon session SID: {sid}");
	}

	#[test]
	fn test_build_pipe_sddl_grants_read_write_only() {
		let sddl = pipe_sddl("S-1-5-5-0-12345");
		assert!(sddl.contains("(A;;GRGW;;;S-1-5-5-0-12345)"));
		assert!(!sddl.contains("GA"));
	}

	#[test]
	fn test_build_pipe_sddl_has_medium_integrity_label() {
		let sddl = pipe_sddl("S-1-5-5-0-12345");
		assert!(sddl.contains("S:(ML;;NRNW;;;ME)"));
	}
}
