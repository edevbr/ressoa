//! Coexistence checks used by the engine at start and while running. Owner: supervisor/CLI task.

use crate::reg::Key;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const SONAR_EXE: &str = "SteelSeriesSonar.exe";
/// One subkey per audio-graph repository (Game, Media, Aux, ChatRender, ChatCapture), each with `Settings\...`.
const APO_ROOT: &str = r"SOFTWARE\SteelSeries ApS\Sonar.APO";
/// Redirection switches of the SteelSeries APO: render repositories use the first two, ChatRender the capture one.
const REDIRECT_VALUES: [&str; 3] = [
    "kSet_StreamRedirectionState",
    "kSet_StreamRedirectionState2",
    "kSet_CaptureStreamRedirectionState",
];

/// `SteelSeriesSonar.exe` is running (any session: the driver and the APO are machine wide).
pub fn sonar_running() -> bool {
    // SAFETY: Toolhelp snapshot of the process list; the handle is closed below and `entry` is a valid,
    // `dwSize`-initialized buffer for every call.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        let mut found = false;
        while more && !found {
            found = is_sonar(&entry.szExeFile);
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

fn is_sonar(exe_file: &[u16]) -> bool {
    let end = exe_file
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(exe_file.len());
    String::from_utf16_lossy(&exe_file[..end]).eq_ignore_ascii_case(SONAR_EXE)
}

/// The SteelSeries APO is redirecting any virtual stream to the headset (any store has
/// `kSet_StreamRedirectionState`, `kSet_StreamRedirectionState2` or `kSet_CaptureStreamRedirectionState` = 1).
/// Read-only; a missing key means no redirection.
pub fn apo_redirecting() -> bool {
    let Some(root) = Key::open_read(HKEY_LOCAL_MACHINE, APO_ROOT) else {
        return false;
    };
    store_paths(&root).iter().any(|path| {
        Key::open_read(HKEY_LOCAL_MACHINE, path)
            .is_some_and(|store| REDIRECT_VALUES.iter().any(|v| store.dword(v) == Some(1)))
    })
}

/// Every `Store` key of every repository: `GlobalControl`, `Profiles\{guid}` and `Applications\<exe>`.
fn store_paths(root: &Key) -> Vec<String> {
    let mut paths = Vec::new();
    for repo in root.subkeys() {
        let settings = format!(r"{APO_ROOT}\{repo}\Settings");
        paths.push(format!(r"{settings}\GlobalControl\Store"));
        for group in ["Profiles", "Applications"] {
            let dir = format!(r"{settings}\{group}");
            if let Some(key) = Key::open_read(HKEY_LOCAL_MACHINE, &dir) {
                paths.extend(
                    key.subkeys()
                        .into_iter()
                        .map(|child| format!(r"{dir}\{child}\Store")),
                );
            }
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        let mut v: Vec<u16> = s.encode_utf16().collect();
        v.resize(260, 0);
        v
    }

    #[test]
    fn matches_the_sonar_exe_case_insensitively_up_to_the_nul() {
        assert!(is_sonar(&wide("SteelSeriesSonar.exe")));
        assert!(is_sonar(&wide("steelseriessonar.EXE")));
        assert!(!is_sonar(&wide("SteelSeriesGG.exe")));
        assert!(!is_sonar(&wide("SteelSeriesSonar.exe.bak")));
        assert!(is_sonar(&wide("SteelSeriesSonar.exe")[..20]));
    }
}
