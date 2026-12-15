//! Audio sessions of an endpoint and real-time thread registration.
use std::path::Path;
use windows::core::{w, Interface, PWSTR};
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateInactive, IAudioSessionControl,
    IAudioSessionControl2, IAudioSessionManager2,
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

/// A process with an audio session on an endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSession {
    pub pid: u32,
    /// Executable name without folders or extension.
    pub name: String,
    /// Playing (for a capture endpoint: recording) now; `false` for a paused or idle session.
    pub active: bool,
}

/// Processes with a session on endpoint `id`, in session order: the active ones, plus the idle ones when
/// `include_inactive`. System sounds, Ressoa's own processes and processes that can't be read are skipped.
pub fn apps(id: &str, include_inactive: bool) -> crate::Result<Vec<AppSession>> {
    let mut found = Vec::new();
    // SAFETY: documented COM calls on a live device; the enumerator is a snapshot.
    unsafe {
        let mgr: IAudioSessionManager2 = crate::devices::device(id)?.Activate(CLSCTX_ALL, None)?;
        let list = mgr.GetSessionEnumerator()?;
        for i in 0..list.GetCount()? {
            let Ok(session) = list.GetSession(i) else {
                continue;
            };
            let Some(active) = session_active(&session, include_inactive) else {
                continue;
            };
            found.extend(session_app(&session).map(|(pid, name)| AppSession { pid, name, active }));
        }
    }
    Ok(found)
}

/// Apps with an active session on endpoint `id` (for a capture endpoint: apps recording from it now),
/// by executable name, in session order. A process that can't be read is skipped.
pub fn active_apps(id: &str) -> crate::Result<Vec<String>> {
    Ok(active_names(&apps(id, false)?))
}

/// Names of the active sessions, without repeats (the first position is kept).
pub fn active_names(sessions: &[AppSession]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(sessions.len());
    for s in sessions.iter().filter(|s| s.active) {
        if !out.contains(&s.name) {
            out.push(s.name.clone());
        }
    }
    out
}

/// `Some(true)` for an active session, `Some(false)` for an idle one when `include_inactive`, `None` otherwise
/// (including expired sessions, whose process is gone).
fn session_active(session: &IAudioSessionControl, include_inactive: bool) -> Option<bool> {
    // SAFETY: documented call on a live session control.
    let state = unsafe { session.GetState() };
    if state == Ok(AudioSessionStateActive) {
        Some(true)
    } else if include_inactive && state == Ok(AudioSessionStateInactive) {
        Some(false)
    } else {
        None
    }
}

/// Process id and executable name behind `session`; `None` for system sounds, Ressoa's own processes or a process
/// that can't be read.
fn session_app(session: &IAudioSessionControl) -> Option<(u32, String)> {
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
    let name = app_name(&process_path(pid)?)?;
    (!is_own(&name)).then_some((pid, name))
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

/// Ressoa's own processes (the engine and the interface), which are never listed as apps.
fn is_own(name: &str) -> bool {
    name.eq_ignore_ascii_case("ressoa") || name.eq_ignore_ascii_case("ressoa-ui")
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

    fn session(pid: u32, name: &str, active: bool) -> AppSession {
        AppSession {
            pid,
            name: name.into(),
            active,
        }
    }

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
    fn active_names_skip_idle_sessions_and_repeats() {
        let list = [
            session(1, "Discord", true),
            session(2, "Spotify", false),
            session(3, "Discord", true),
            session(4, "chrome", true),
        ];
        assert_eq!(active_names(&list), ["Discord", "chrome"]);
    }

    #[test]
    fn ressoa_processes_are_never_apps() {
        assert!(is_own("RESSOA") && is_own("ressoa-ui"));
        assert!(!is_own("Discord") && !is_own("ressoa-bench"));
    }
}
