//! Coexistence checks used by the engine at start and while running. Owner: supervisor/CLI task.

use crate::proc;
use crate::reg::Key;
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;

pub const SONAR_EXE: &str = "SteelSeriesSonar.exe";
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
    !proc::pids(SONAR_EXE).is_empty()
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
