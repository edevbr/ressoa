//! COM apartment helpers.
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::core::PWSTR;

/// Join the multithreaded apartment on the calling thread (idempotent; `S_FALSE` is fine).
pub fn init_mta() -> crate::Result<()> {
    // SAFETY: plain COM initialization for the calling thread.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
}

/// Copy a COM-allocated wide string and free it.
pub fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: `p` is a valid, NUL-terminated string allocated with CoTaskMemAlloc by the callee.
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}
