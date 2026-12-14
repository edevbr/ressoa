//! Audio sessions of an endpoint and real-time thread registration.
use std::path::Path;
use windows::core::{w, Interface, PWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Number of active sessions on endpoint `id` (for a capture endpoint: apps recording from it now).
pub fn active_sessions(id: &str) -> crate::Result<usize> {
    // SAFETY: documented COM calls on a live device; the enumerator is a snapshot.
    unsafe {
        let mgr: IAudioSessionManager2 = crate::devices::device(id)?.Activate(CLSCTX_ALL, None)?;
        let list = mgr.GetSessionEnumerator()?;
        let mut n = 0;
        for i in 0..list.GetCount()? {
            if list.GetSession(i)?.GetState()? == AudioSessionStateActive {
                n += 1;
            }
        }
        Ok(n)
    }
}

/// Apps with an active session on endpoint `id` (for a capture endpoint: apps recording from it now),
/// by executable name, in session order. A process that can't be read is skipped.
pub fn active_apps(id: &str) -> crate::Result<Vec<String>> {
    let mut names = Vec::new();
    // SAFETY: documented COM calls on a live device; the enumerator is a snapshot.
    unsafe {
        let mgr: IAudioSessionManager2 = crate::devices::device(id)?.Activate(CLSCTX_ALL, None)?;
        let list = mgr.GetSessionEnumerator()?;
        for i in 0..list.GetCount()? {
            let Ok(session) = list.GetSession(i) else {
                continue;
            };
            if session.GetState() == Ok(AudioSessionStateActive) {
                names.extend(session_app(&session));
            }
        }
    }
    Ok(tidy(names))
}

/// Executable name behind `session`; `None` for system sounds, this process or a process that can't be read.
fn session_app(session: &IAudioSessionControl) -> Option<String> {
    let session: IAudioSessionControl2 = session.cast().ok()?;
    // SAFETY: documented calls on a live session control.
    let pid = unsafe {
        if session.IsSystemSoundsSession() == S_OK {
            return None;
        }
        session.GetProcessId().ok()?
    };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    app_name(&process_path(pid)?)
}

/// Full image path of process `pid`.
fn process_path(pid: u32) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: limited query handle, closed before returning; `len` holds the size of `buf`, which outlives the call.
    let read = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        read
    };
    read.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// File name without folders or extension (`C:\Games\EscapeFromTarkov.exe` gives `EscapeFromTarkov`).
fn app_name(path: &str) -> Option<String> {
    Some(Path::new(path).file_stem()?.to_str()?.to_owned())
}

/// Drops repeated names (keeping the first) and Ressoa's own processes.
fn tidy(names: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(names.len());
    for name in names {
        let own = name.eq_ignore_ascii_case("ressoa") || name.eq_ignore_ascii_case("ressoa-ui");
        if !own && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Register the calling thread with MMCSS as "Pro Audio" (best effort; the handle lives as long as the thread).
pub fn pro_audio_thread() {
    let mut index = 0u32;
    // SAFETY: registers the current thread; on failure the thread simply keeps its normal priority.
    unsafe {
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_name_is_the_file_stem() {
        assert_eq!(
            app_name(r"C:\Games\EscapeFromTarkov.exe").as_deref(),
            Some("EscapeFromTarkov")
        );
        assert_eq!(app_name(r"C:\Tools\player").as_deref(), Some("player"));
        assert_eq!(app_name(""), None);
    }

    #[test]
    fn tidy_drops_repeats_and_ressoa() {
        let names = ["Discord", "RESSOA", "Spotify", "Discord", "ressoa-ui"].map(String::from);
        assert_eq!(tidy(names.to_vec()), ["Discord", "Spotify"]);
    }
}
