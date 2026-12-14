//! Current-user SID and a security descriptor that grants access only to that user (named objects).
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

fn token() -> crate::Result<HANDLE> {
    let mut h = HANDLE::default();
    // SAFETY: query token of our own process.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut h)? };
    Ok(h)
}

/// String SID of the current user, e.g. `S-1-5-21-...`.
pub fn user_sid() -> crate::Result<String> {
    let tok = token()?;
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: buffer is large enough for TOKEN_USER + SID (checked by the API through `len`).
    let res = unsafe {
        GetTokenInformation(
            tok,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            buf.len() as u32,
            &mut len,
        )
    };
    // SAFETY: closing our own handle.
    unsafe { CloseHandle(tok)? };
    res?;
    // SAFETY: buffer now holds a TOKEN_USER whose SID pointer points inside `buf`.
    unsafe {
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s)?;
        let out = s.to_string().unwrap_or_default();
        LocalFree(Some(HLOCAL(s.0.cast())));
        Ok(out)
    }
}

/// True when the current process runs elevated (Ressoa refuses to run elevated).
pub fn is_elevated() -> crate::Result<bool> {
    let tok = token()?;
    let mut e = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    // SAFETY: fixed-size output struct.
    let res = unsafe {
        GetTokenInformation(
            tok,
            TokenElevation,
            Some((&mut e as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    };
    // SAFETY: closing our own handle.
    unsafe { CloseHandle(tok)? };
    res?;
    Ok(e.TokenIsElevated != 0)
}

/// Owns a SECURITY_ATTRIBUTES whose DACL grants GENERIC_ALL to the current user only.
pub struct UserOnly {
    sd: PSECURITY_DESCRIPTOR,
    pub attrs: SECURITY_ATTRIBUTES,
}

impl UserOnly {
    pub fn new() -> crate::Result<UserOnly> {
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;{})", user_sid()?));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: SDDL string is valid; descriptor is freed in Drop.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &sddl,
                SDDL_REVISION_1,
                &mut sd,
                None,
            )?
        };
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        Ok(UserOnly { sd, attrs })
    }
}

impl Drop for UserOnly {
    fn drop(&mut self) {
        // SAFETY: `sd` was allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW with LocalAlloc.
        unsafe { LocalFree(Some(HLOCAL(self.sd.0))) };
    }
}
