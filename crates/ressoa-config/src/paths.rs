//! Where Ressoa keeps its files: per-user data in `%LOCALAPPDATA%\Ressoa`, read-only assets next to the exe.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

const APP_DIR: &str = "Ressoa";

/// `RESSOA_DATA_DIR` when set and not empty (tests and portable use); otherwise `%LOCALAPPDATA%\Ressoa`
/// (without `LOCALAPPDATA`, i.e. not Windows, under the temp dir). Created when missing.
pub fn data_dir() -> PathBuf {
    let dir = data_dir_in(env::var_os("RESSOA_DATA_DIR"), env::var_os("LOCALAPPDATA"));
    // Best effort: `store::save` reports the real I/O error if the directory still cannot be used.
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_file() -> PathBuf {
    data_dir().join("config.toml")
}

pub fn user_presets_file() -> PathBuf {
    data_dir().join("presets.toml")
}

/// Game cover downloaded from Steam: `<data dir>\capas\<appid>.jpg` (the folder is created by whoever saves the cover).
pub fn cover_file(appid: u32) -> PathBuf {
    cover_file_in(&data_dir(), appid)
}

/// `<exe dir>\assets` when it exists; otherwise the repo's `assets` (searched upward from the exe and from the
/// crate's source dir, for development); otherwise the exe dir itself.
pub fn assets_dir() -> PathBuf {
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    resolve_assets_dir(exe_dir.as_deref(), Path::new(env!("CARGO_MANIFEST_DIR")))
}

fn data_dir_in(override_dir: Option<OsString>, local_app_data: Option<OsString>) -> PathBuf {
    if let Some(dir) = override_dir.filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    let base = local_app_data
        .filter(|v| !v.is_empty())
        .map_or_else(env::temp_dir, PathBuf::from);
    base.join(APP_DIR)
}

fn cover_file_in(data_dir: &Path, appid: u32) -> PathBuf {
    data_dir.join("capas").join(format!("{appid}.jpg"))
}

fn resolve_assets_dir(exe_dir: Option<&Path>, manifest_dir: &Path) -> PathBuf {
    if let Some(next_to_exe) = exe_dir.map(|d| d.join("assets")).filter(|d| d.is_dir()) {
        return next_to_exe;
    }
    for start in exe_dir.into_iter().chain(std::iter::once(manifest_dir)) {
        if let Some(found) = start
            .ancestors()
            .map(|d| d.join("assets"))
            .find(|d| looks_like_assets(d))
        {
            return found;
        }
    }
    exe_dir.map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Guards the upward search against an unrelated `assets` folder.
fn looks_like_assets(dir: &Path) -> bool {
    dir.join("presets.toml").is_file() || dir.join("hrtf").is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Tmp(PathBuf);

    impl Tmp {
        fn new() -> Tmp {
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = env::temp_dir().join(format!(
                "ressoa-paths-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Tmp(dir)
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn data_dir_is_app_folder_under_local_app_data() {
        let local = || Some(OsString::from(r"C:\Users\x\AppData\Local"));
        assert_eq!(
            data_dir_in(None, local()),
            PathBuf::from(r"C:\Users\x\AppData\Local").join("Ressoa")
        );
        assert!(data_dir_in(None, None).ends_with("Ressoa"));
        assert!(data_dir_in(None, Some(OsString::new())).starts_with(env::temp_dir()));
    }

    #[test]
    fn ressoa_data_dir_replaces_the_whole_folder_when_not_empty() {
        let local = Some(OsString::from(r"C:\Users\x\AppData\Local"));
        assert_eq!(
            data_dir_in(Some(OsString::from(r"D:\teste")), local.clone()),
            PathBuf::from(r"D:\teste")
        );
        assert_eq!(
            data_dir_in(Some(OsString::new()), local.clone()),
            PathBuf::from(r"C:\Users\x\AppData\Local").join("Ressoa"),
            "variável vazia é ignorada"
        );
    }

    #[test]
    fn cover_is_cached_as_appid_jpg_under_capas() {
        let data = Path::new(r"C:\Users\x\AppData\Local\Ressoa");
        assert_eq!(
            cover_file_in(data, 1921480),
            data.join("capas").join("1921480.jpg")
        );
    }

    #[test]
    fn assets_next_to_exe_win() {
        let tmp = Tmp::new();
        let exe = tmp.0.join("bin");
        fs::create_dir_all(exe.join("assets")).expect("mkdir");
        assert_eq!(resolve_assets_dir(Some(&exe), &tmp.0), exe.join("assets"));
    }

    #[test]
    fn assets_found_upward_from_manifest_dir() {
        let tmp = Tmp::new();
        let manifest = tmp.0.join("repo").join("crates").join("x");
        fs::create_dir_all(&manifest).expect("mkdir");
        fs::create_dir_all(tmp.0.join("repo").join("assets").join("hrtf")).expect("mkdir");
        let exe = tmp.0.join("elsewhere");
        fs::create_dir_all(&exe).expect("mkdir");
        assert_eq!(
            resolve_assets_dir(Some(&exe), &manifest),
            tmp.0.join("repo").join("assets")
        );
    }

    #[test]
    fn unmarked_assets_folder_is_ignored_and_exe_dir_is_the_last_resort() {
        let tmp = Tmp::new();
        let exe = tmp.0.join("bin");
        fs::create_dir_all(&exe).expect("mkdir");
        fs::create_dir_all(tmp.0.join("assets")).expect("mkdir"); // no presets.toml, no hrtf/
        let manifest = tmp.0.join("src");
        assert_eq!(resolve_assets_dir(Some(&exe), &manifest), exe);
        assert_eq!(resolve_assets_dir(None, &manifest), PathBuf::from("."));
    }
}
