// SPDX-License-Identifier: GPL-3.0-or-later
//! The two registry values the app reads: where the installer put
//! Macronaut (so an installed copy updates through the installer and Add or
//! Remove Programs keeps the right version), and which Windows release this
//! is (for crash reports). Nothing here writes to the registry.

use std::path::PathBuf;

use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::HSTRING;

/// The installer's permanent AppId, as the Inno Setup script spells it.
pub const APP_ID: &str = "{2C3F7A48-9E31-4B6D-9C57-5A0E1D4F8B22}";

/// The uninstall key Inno Setup writes for a per-user install of `app_id`.
pub fn uninstall_key(app_id: &str) -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{app_id}_is1")
}

/// A `REG_SZ` value, or `None` when the key or value is missing or not a
/// string.
fn read_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(subkey), HSTRING::from(value));
    let mut bytes = 0u32;
    // SAFETY: both names are NUL-terminated and outlive the call; a null
    // buffer with a size pointer asks for the size in bytes.
    let r = unsafe {
        RegGetValueW(
            root,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if r != ERROR_SUCCESS && r != ERROR_MORE_DATA {
        return None;
    }
    // A value can grow between the two calls; one retry with the new size
    // covers it.
    for _ in 0..2 {
        let mut buf = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        let mut size = u32::try_from(buf.len() * 2).ok()?;
        // SAFETY: `buf` is writable for `size` bytes, which is passed along.
        let r = unsafe {
            RegGetValueW(
                root,
                &key,
                &name,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if r == ERROR_MORE_DATA {
            bytes = size;
            continue;
        }
        if r != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        return Some(String::from_utf16_lossy(buf.get(..end)?));
    }
    None
}

/// A `REG_DWORD` value.
fn read_dword(root: HKEY, subkey: &str, value: &str) -> Option<u32> {
    let (key, name) = (HSTRING::from(subkey), HSTRING::from(value));
    let mut data = 0u32;
    let mut size = 4u32;
    // SAFETY: `data` is a writable u32 and `size` says so.
    let r = unsafe {
        RegGetValueW(
            root,
            &key,
            &name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut data).cast()),
            Some(&mut size),
        )
    };
    (r == ERROR_SUCCESS).then_some(data)
}

/// The folder the installer registered for Macronaut, if it was ever
/// installed for this user. A blank value counts as none.
pub fn install_location() -> Option<PathBuf> {
    read_string(HKEY_CURRENT_USER, &uninstall_key(APP_ID), "InstallLocation")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// The Windows release by name, as 2.x crash reports gave it: `11` from
/// build 22000 on, otherwise the major version (`10`). Empty when unknown.
pub fn windows_release() -> String {
    const KEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let build = read_string(HKEY_LOCAL_MACHINE, KEY, "CurrentBuildNumber")
        .and_then(|b| b.trim().parse::<u32>().ok());
    let major = read_dword(HKEY_LOCAL_MACHINE, KEY, "CurrentMajorVersionNumber");
    release_name(major, build)
}

/// [`windows_release`] from the two registry facts.
pub fn release_name(major: Option<u32>, build: Option<u32>) -> String {
    match (major, build) {
        (Some(10), Some(b)) if b >= 22_000 => "11".into(),
        (Some(m), _) => m.to_string(),
        (None, Some(b)) if b >= 22_000 => "11".into(),
        (None, Some(_)) => "10".into(),
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uninstall_key_is_the_one_inno_setup_writes() {
        assert_eq!(
            uninstall_key(APP_ID),
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\\
             {2C3F7A48-9E31-4B6D-9C57-5A0E1D4F8B22}_is1"
        );
    }

    #[test]
    fn windows_11_is_build_22000_and_later() {
        assert_eq!(release_name(Some(10), Some(26_100)), "11");
        assert_eq!(release_name(Some(10), Some(19_045)), "10");
        assert_eq!(release_name(None, Some(22_000)), "11");
        assert_eq!(release_name(Some(6), None), "6");
        assert_eq!(release_name(None, None), "");
    }

    #[test]
    fn this_machine_reads_back_a_release_and_a_missing_value_is_none() {
        assert!(["10", "11"].contains(&windows_release().as_str()));
        assert_eq!(
            read_string(HKEY_CURRENT_USER, "Software\\Macronaut-test-absent", "x"),
            None
        );
    }
}
