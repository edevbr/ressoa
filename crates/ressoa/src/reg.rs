//! Minimal registry access: read-only walk of the Sonar APO stores (`checks`) and the per-user `Run` value (`install`).

use windows::core::{Result, HSTRING, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};

/// Registry key handle, closed on drop.
pub struct Key(HKEY);

impl Key {
    /// Opens `path` under `root` for reading. `None` when it does not exist or cannot be read.
    pub fn open_read(root: HKEY, path: &str) -> Option<Key> {
        let mut h = HKEY::default();
        // SAFETY: valid NUL-terminated path; on success `h` is a handle owned (and closed) by the returned `Key`.
        let rc = unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut h) };
        (rc == ERROR_SUCCESS).then_some(Key(h))
    }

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

    /// Names of the direct subkeys.
    pub fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut buf = [0u16; 256];
        for index in 0.. {
            let mut len = buf.len() as u32;
            // SAFETY: `buf` is writable for `len` UTF-16 units; the callee updates `len` to the name length.
            let rc = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if rc != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        names
    }

    /// Value `name` when it exists and is a `REG_DWORD`.
    pub fn dword(&self, name: &str) -> Option<u32> {
        let mut kind = REG_VALUE_TYPE::default();
        let mut data = [0u8; 4];
        let mut len = data.len() as u32;
        // SAFETY: `data` is writable for `len` bytes; a larger value makes the call fail instead of overflowing.
        let rc = unsafe {
            RegQueryValueExW(
                self.0,
                &HSTRING::from(name),
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut len),
            )
        };
        (rc == ERROR_SUCCESS && kind == REG_DWORD && len == 4).then(|| u32::from_le_bytes(data))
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
