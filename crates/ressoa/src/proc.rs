//! Process helpers shared by `checks`, `sonar` and `install`: find by exe name, ask windows to close, terminate, wait.

use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
};

const POLL: Duration = Duration::from_millis(100);

/// Ids of the running processes whose exe file is `exe` (any session), except this one.
pub fn pids(exe: &str) -> Vec<u32> {
    let mut found = Vec::new();
    // SAFETY: Toolhelp snapshot of the process list; the handle is closed below and `entry` is a valid,
    // `dwSize`-initialized buffer for every call.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more {
            if is_exe(&entry.szExeFile, exe) && entry.th32ProcessID != std::process::id() {
                found.push(entry.th32ProcessID);
            }
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    found
}

fn is_exe(exe_file: &[u16], exe: &str) -> bool {
    let end = exe_file
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(exe_file.len());
    String::from_utf16_lossy(&exe_file[..end]).eq_ignore_ascii_case(exe)
}

/// Windows of `pids` that `close_windows` posts `WM_CLOSE` to.
struct Target<'a> {
    pids: &'a [u32],
    /// Only windows of this class; `None`: every top-level window of those processes.
    class: Option<&'a str>,
}

unsafe extern "system" fn close_if_target(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `&Target` that `close_windows` keeps alive for the whole `EnumWindows` call.
    unsafe {
        let target = &*(lparam.0 as *const Target);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        let wanted = target
            .class
            .is_none_or(|c| String::from_utf16_lossy(&class[..len]) == c);
        if wanted && target.pids.contains(&pid) {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    BOOL(1)
}

/// Posts `WM_CLOSE` to the top-level windows of `pids` (only the ones of `class` when given): the polite way out.
pub fn close_windows(pids: &[u32], class: Option<&str>) {
    let target = Target { pids, class };
    // SAFETY: the callback only reads `target`, which outlives the call.
    let _ = unsafe {
        EnumWindows(
            Some(close_if_target),
            LPARAM(&target as *const Target as isize),
        )
    };
}

/// Ends the process at once. A process that is already gone is fine.
pub fn terminate(pid: u32) {
    // SAFETY: a handle with terminate rights only, closed right after use.
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(handle, 1);
            let _ = CloseHandle(handle);
        }
    }
}

/// Waits until no other process runs `exe`; `false` when some still does after `limit`.
pub fn wait_gone(exe: &str, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    while !pids(exe).is_empty() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows::Win32::System::Threading::CREATE_NO_WINDOW;

    fn wide(s: &str) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.resize(260, 0);
        v
    }

    #[test]
    fn matches_the_exe_case_insensitively_up_to_the_nul() {
        let sonar = "SteelSeriesSonar.exe";
        assert!(is_exe(&wide("SteelSeriesSonar.exe"), sonar));
        assert!(is_exe(&wide("steelseriessonar.EXE"), sonar));
        assert!(!is_exe(&wide("SteelSeriesGG.exe"), sonar));
        assert!(!is_exe(&wide("SteelSeriesSonar.exe.bak"), sonar));
        assert!(is_exe(&wide("SteelSeriesSonar.exe")[..20], sonar));
    }

    #[test]
    fn finds_and_terminates_a_running_process() {
        let mut child = Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .unwrap();
        assert!(pids("ping.exe").contains(&child.id()));
        terminate(child.id());
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(1));
        assert!(!pids("ping.exe").contains(&child.id()));
    }
}
