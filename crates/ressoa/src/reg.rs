//! Minimal registry access: the per-user `Run` value and the Windows uninstall entry (`install`).

use windows::core::{Result, HSTRING};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegSetValueExW, HKEY,
    KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};

/// Registry key handle, closed on drop.
pub struct Key(HKEY);

impl Key {
    /// Opens `path` under `root` for writing values, creating it when missing.
    pub fn create(root: HKEY, path: &str) -> Result<Key> {
        let mut h = HKEY::default();
        // SAFETY: valid NUL-terminated path; on success `h` is owned (and closed) by the returned `Key`.
        unsafe {
            RegCreateKeyExW(
                root,
                &HSTRING::from(path),
                None,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut h,
                None,
            )
            .ok()?;
        }
        Ok(Key(h))
    }

    pub fn set_string(&self, name: &str, value: &str) -> Result<()> {
        let bytes: Vec<u8> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        // SAFETY: valid value name and a byte slice that holds a NUL-terminated UTF-16 string.
        unsafe { RegSetValueExW(self.0, &HSTRING::from(name), None, REG_SZ, Some(&bytes)).ok() }
    }

    pub fn set_dword(&self, name: &str, value: u32) -> Result<()> {
        // SAFETY: valid value name and the four bytes of a DWORD.
        unsafe {
            RegSetValueExW(
                self.0,
                &HSTRING::from(name),
                None,
                REG_DWORD,
                Some(&value.to_le_bytes()),
            )
            .ok()
        }
    }

    /// Removes the value; a value that is already missing is fine.
    pub fn delete_value(&self, name: &str) {
        // SAFETY: valid value name; the error (usually "not found") is irrelevant.
        let _ = unsafe { RegDeleteValueW(self.0, &HSTRING::from(name)) };
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: closing the handle this value owns.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

/// Deletes `path` under `root` with everything below it; a key that is already missing is fine.
pub fn delete_tree(root: HKEY, path: &str) {
    // SAFETY: valid NUL-terminated path; the error (usually "not found") is irrelevant.
    let _ = unsafe { RegDeleteTreeW(root, &HSTRING::from(path)) };
}
