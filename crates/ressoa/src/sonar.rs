//! Takes the SteelSeries Sonar out of the way for Ressoa (`switch`) and gives it back (`restore`). No admin rights.
//! `switch` turns the Sonar off in the GG settings (`sub_apps.is_enabled` in `ggez.db`: the GG launcher runs
//! elevated and reopens whatever is killed by force, but it ends a disabled Sonar and does not reopen it), closes the
//! GG through its own shutdown window, turns "start with Windows" off (`settings.shouldAutoStart`) and zeroes the APO
//! redirection switches, so the APO does not play the channels in the headset together with Ressoa.
//! The original state goes to `%LOCALAPPDATA%\Ressoa\backup-sonar.json`, written by the first switch only, in the
//! format of the old `trocar-sonar.ps1` (UTF-8 with BOM, registry paths in the PowerShell provider format).

use crate::checks::SONAR_EXE;
use crate::cli::io_text;
use crate::proc;
use crate::reg::Key;
use ressoa_config::paths;
use ressoa_win::com;
use ressoa_win::devices::{self, Flow};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Params};
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{fs, io};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::SystemInformation::GetLocalTime;

const GG_DATA: &str = r"C:\ProgramData\SteelSeries\GG";
const GG_LAUNCHER: &str = r"C:\Program Files\SteelSeries\GG\SteelSeriesGGEZ.exe";
const GG_EXE: &str = "SteelSeriesGG.exe";
/// Class of the window the GG closes itself through.
const SHUTDOWN_CLASS: &str = "steelseriesShutdownWindow";
/// How long the Sonar and then the GG get to exit.
const WAIT: Duration = Duration::from_secs(20);

const MAIN_DB: &str = "database.db";
const GGEZ_DB: &str = "ggez.db";
const SQL_AUTO_GET: &str = "select cast(value as text) from settings where key='shouldAutoStart'";
const SQL_AUTO_SET: &str = "update settings set value=?1 where key='shouldAutoStart'";
const SQL_SONAR_GET: &str = "select cast(is_enabled as text) from sub_apps where name='sonar'";
const SQL_SONAR_SET: &str = "update sub_apps set is_enabled=?1 where name='sonar'";

const APO_PATH: &str = r"HKEY_LOCAL_MACHINE\SOFTWARE\SteelSeries ApS\Sonar.APO";
/// How the PowerShell registry provider prefixes the paths it prints; the backup keeps them that way.
const PS_PROVIDER: &str = r"Microsoft.PowerShell.Core\Registry::";
/// The values the old script matched with `^kSet_(Capture)?StreamRedirectionState2?$`.
const REDIRECT_VALUES: [&str; 4] = [
    "kSet_StreamRedirectionState",
    "kSet_StreamRedirectionState2",
    "kSet_CaptureStreamRedirectionState",
    "kSet_CaptureStreamRedirectionState2",
];

/// One redirection value of the APO. The field names are the ones the old script's JSON used.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ApoValue {
    path: String,
    name: String,
    value: u32,
}

/// What the switch changes, as it was before. The GG settings stay text, as the old script saved them; empty when
/// the GG has no such row.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    data: String,
    apo: Vec<ApoValue>,
    should_auto_start: String,
    sonar_enabled: String,
}

/// The PC has the Sonar's virtual audio driver. The Sonar hides its endpoints when it exits, and Ressoa shows them
/// again, so the active and the disabled ones count; endpoints of a driver that was removed (not present) do not.
pub fn driver_present() -> bool {
    // Own thread: the COM apartment stays out of the caller, which needs a single-threaded one for the shortcuts.
    std::thread::spawn(|| {
        let _ = com::init_mta();
        [Flow::Render, Flow::Capture].into_iter().any(|flow| {
            devices::list(flow)
                .into_iter()
                .chain(devices::list_disabled(flow))
                .flatten()
                .any(|e| e.is_virtual())
        })
    })
    .join()
    .unwrap_or(false)
}

/// Turns the Sonar off, keeping the first backup. Does nothing for the parts that are not installed (no GG data
/// folder, no APO key). Safe to repeat.
pub fn switch() -> Result<(), String> {
    let gg = gg_installed();
    save_first(&backup_file(), || capture(gg))?;
    if gg {
        stop_sonar_and_gg()?;
        db_exec(&gg_db(MAIN_DB), SQL_AUTO_SET, ["false"])?;
    }
    for v in scan(APO_PATH).iter().filter(|v| v.value != 0) {
        set_value(v, 0)?;
    }
    Ok(())
}

/// Gives back what `switch` changed, opens the GG and deletes the backup. Without a backup there is nothing to do.
pub fn restore() -> Result<(), String> {
    let file = backup_file();
    let Some(backup) = read_backup(&file)? else {
        return Ok(());
    };
    for v in &backup.apo {
        set_value(v, v.value)?;
    }
    restore_gg(&backup)?;
    // The GG launcher is resident and elevated, so it may not take the request: then the GG and the Sonar are back
    // at the next logon (the GG's own Run key). A failure to start it is not worth failing the restore.
    let _ = Command::new(GG_LAUNCHER)
        .raw_arg(format!(r#"-dataPath="{GG_DATA}" -dbEnv=production"#))
        .spawn();
    fs::remove_file(&file).map_err(|e| {
        format!(
            "não foi possível apagar o backup {}: {}",
            file.display(),
            io_text(&e)
        )
    })
}

fn gg_installed() -> bool {
    Path::new(GG_DATA).join("db").is_dir()
}

fn gg_db(name: &str) -> PathBuf {
    Path::new(GG_DATA).join("db").join(name)
}

fn backup_file() -> PathBuf {
    paths::data_dir().join("backup-sonar.json")
}

fn capture(gg: bool) -> Result<Backup, String> {
    let (should_auto_start, sonar_enabled) = if gg {
        (
            db_text(&gg_db(MAIN_DB), SQL_AUTO_GET)?,
            db_text(&gg_db(GGEZ_DB), SQL_SONAR_GET)?,
        )
    } else {
        Default::default()
    };
    Ok(Backup {
        data: now(),
        apo: scan(APO_PATH),
        should_auto_start,
        sonar_enabled,
    })
}

/// Writes the backup `make` builds unless `file` exists: the first one has the state before any switch.
fn save_first(file: &Path, make: impl FnOnce() -> Result<Backup, String>) -> Result<(), String> {
    if file.exists() {
        return Ok(());
    }
    // A file that stays half written would never be replaced, so it goes through a temporary name.
    let json = serde_json::to_string_pretty(&make()?).map_err(|e| e.to_string())?;
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, format!("\u{feff}{json}"))
        .and_then(|()| fs::rename(&tmp, file))
        .map_err(|e| {
            format!(
                "não foi possível gravar o backup {}: {}",
                file.display(),
                io_text(&e)
            )
        })
}

/// `None` when there is no backup file.
fn read_backup(file: &Path) -> Result<Option<Backup>, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "não foi possível ler {}: {}",
                file.display(),
                io_text(&e)
            ))
        }
    };
    // The old script wrote a BOM, which the JSON parser does not accept.
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map(Some)
        .map_err(|e| format!("backup do Sonar ilegível ({}): {e}", file.display()))
}

/// Local time as `2026-12-14T01:03:41`, the old script's `Get-Date -Format s`.
fn now() -> String {
    // SAFETY: plain query of the local clock, no pointers involved.
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// Registry root and subkey of a path in the form `HKEY_LOCAL_MACHINE\SOFTWARE\...`, with or without the PowerShell
/// provider prefix. HKEY_CURRENT_USER is accepted too, so the tests can use a scratch key.
fn split_path(path: &str) -> Option<(HKEY, &str)> {
    let (root, sub) = path
        .strip_prefix(PS_PROVIDER)
        .unwrap_or(path)
        .split_once('\\')?;
    let root = match root {
        "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        _ => return None,
    };
    Some((root, sub))
}

/// Every redirection value below the key `path`, at any depth, as the backup records it.
fn scan(path: &str) -> Vec<ApoValue> {
    let Some(key) = split_path(path).and_then(|(root, sub)| Key::open_read(root, sub)) else {
        return Vec::new();
    };
    let mut found: Vec<ApoValue> = REDIRECT_VALUES
        .iter()
        .filter_map(|name| {
            key.dword(name).map(|value| ApoValue {
                path: format!("{PS_PROVIDER}{path}"),
                name: (*name).to_string(),
                value,
            })
        })
        .collect();
    for child in key.subkeys() {
        found.extend(scan(&format!(r"{path}\{child}")));
    }
    found
}

/// Sets a recorded value to `value`. A key that is gone has nothing to change.
fn set_value(v: &ApoValue, value: u32) -> Result<(), String> {
    let (root, sub) = split_path(&v.path)
        .ok_or_else(|| format!("caminho de registro inesperado no backup: {}", v.path))?;
    let fail =
        |e: windows::core::Error| format!("não foi possível gravar {} em {sub}: {e}", v.name);
    match Key::open_write(root, sub) {
        Ok(key) => key.set_dword(&v.name, value).map_err(fail),
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(()),
        Err(e) => Err(fail(e)),
    }
}

fn stop_sonar_and_gg() -> Result<(), String> {
    db_exec(&gg_db(GGEZ_DB), SQL_SONAR_SET, [0])?;
    wait_gone(SONAR_EXE)?;
    proc::close_windows(&proc::pids(GG_EXE), Some(SHUTDOWN_CLASS));
    wait_gone(GG_EXE)
}

fn wait_gone(exe: &str) -> Result<(), String> {
    if proc::wait_gone(exe, WAIT) {
        Ok(())
    } else {
        Err(format!("{exe} não fechou em {} s", WAIT.as_secs()))
    }
}

/// The GG settings `switch` changed. An empty value means the GG had no such row, so there is nothing to put back.
fn restore_gg(backup: &Backup) -> Result<(), String> {
    if !gg_installed() {
        return Ok(());
    }
    if !backup.should_auto_start.is_empty() {
        let auto = backup.should_auto_start.as_str();
        db_exec(&gg_db(MAIN_DB), SQL_AUTO_SET, [auto])?;
    }
    if let Ok(enabled) = backup.sonar_enabled.parse::<i64>() {
        db_exec(&gg_db(GGEZ_DB), SQL_SONAR_SET, [enabled])?;
    }
    Ok(())
}

/// First column of the first row of `sql` as text; empty when there is no row or it is NULL. Read only.
fn db_text(db: &Path, sql: &str) -> Result<String, String> {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| {
            c.query_row(sql, [], |r| r.get::<_, Option<String>>(0))
                .optional()
        })
        .map(|v| v.flatten().unwrap_or_default())
        .map_err(|e| db_error(db, &e))
}

/// Runs one statement on an existing database (it is never created).
fn db_exec(db: &Path, sql: &str, params: impl Params) -> Result<(), String> {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|c| c.execute(sql, params))
        .map(|_| ())
        .map_err(|e| db_error(db, &e))
}

fn db_error(db: &Path, e: &rusqlite::Error) -> String {
    format!("falha no banco do GG ({}): {e}", db.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reg::delete_tree;
    use std::env;

    /// `%LOCALAPPDATA%\Ressoa\backup-sonar.json` of the author's PC, as `trocar-sonar.ps1` wrote it (BOM first).
    const OLD_SCRIPT_BACKUP: &str = concat!(
        "\u{feff}",
        r#"{
    "data":  "2026-12-14T01:03:41",
    "apo":  [
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\Aux\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_StreamRedirectionState",
                    "Value":  1
                },
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\Aux\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_StreamRedirectionState2",
                    "Value":  1
                },
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\ChatRender\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_CaptureStreamRedirectionState",
                    "Value":  1
                },
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\ChatRender\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_CaptureStreamRedirectionState2",
                    "Value":  1
                },
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\Game\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_StreamRedirectionState",
                    "Value":  1
                },
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\Game\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_StreamRedirectionState2",
                    "Value":  1
                },
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\Media\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_StreamRedirectionState",
                    "Value":  1
                },
                {
                    "Path":  "Microsoft.PowerShell.Core\\Registry::HKEY_LOCAL_MACHINE\\SOFTWARE\\SteelSeries ApS\\Sonar.APO\\Media\\Settings\\GlobalControl\\Store",
                    "Name":  "kSet_StreamRedirectionState2",
                    "Value":  1
                }
            ],
    "shouldAutoStart":  "true",
    "sonarEnabled":  "1"
}
"#
    );

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("ressoa-sonar-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_backup_the_old_script_wrote() {
        let dir = scratch_dir("backup");
        let file = dir.join("backup-sonar.json");
        fs::write(&file, OLD_SCRIPT_BACKUP).unwrap();
        let backup = read_backup(&file).unwrap().unwrap();
        assert_eq!(backup.data, "2026-12-14T01:03:41");
        assert_eq!(backup.should_auto_start, "true");
        assert_eq!(backup.sonar_enabled, "1");
        assert_eq!(backup.apo.len(), 8);
        assert_eq!(backup.apo[3].name, "kSet_CaptureStreamRedirectionState2");
        assert!(backup.apo.iter().all(|v| v.value == 1));
        assert!(backup
            .apo
            .iter()
            .all(|v| split_path(&v.path).is_some_and(|(root, _)| root == HKEY_LOCAL_MACHINE)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn splits_powershell_and_plain_registry_paths() {
        let ps = r"Microsoft.PowerShell.Core\Registry::HKEY_LOCAL_MACHINE\SOFTWARE\SteelSeries ApS\Sonar.APO\Aux";
        assert_eq!(
            split_path(ps),
            Some((
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\SteelSeries ApS\Sonar.APO\Aux"
            ))
        );
        assert_eq!(
            split_path(r"HKEY_LOCAL_MACHINE\SOFTWARE\x"),
            Some((HKEY_LOCAL_MACHINE, r"SOFTWARE\x"))
        );
        assert_eq!(
            split_path(r"HKEY_CURRENT_USER\Software\x"),
            Some((HKEY_CURRENT_USER, r"Software\x"))
        );
        assert_eq!(split_path(r"HKEY_CLASSES_ROOT\x"), None);
        assert_eq!(split_path("HKEY_LOCAL_MACHINE"), None);
        assert_eq!(split_path(""), None);
    }

    fn sample() -> Backup {
        Backup {
            data: "2026-12-14T10:00:00".to_string(),
            apo: vec![ApoValue {
                path: format!(r"{PS_PROVIDER}HKEY_LOCAL_MACHINE\SOFTWARE\x\Store"),
                name: "kSet_StreamRedirectionState".to_string(),
                value: 1,
            }],
            should_auto_start: "true".to_string(),
            sonar_enabled: "1".to_string(),
        }
    }

    #[test]
    fn writes_the_backup_once_and_reads_it_back() {
        let dir = scratch_dir("roundtrip");
        let file = dir.join("backup-sonar.json");
        assert_eq!(read_backup(&file), Ok(None));
        save_first(&file, || Ok(sample())).unwrap();
        assert!(fs::read(&file).unwrap().starts_with(&[0xEF, 0xBB, 0xBF]));
        assert!(!file.with_extension("json.tmp").exists());
        assert_eq!(read_backup(&file), Ok(Some(sample())));
        // A second switch must keep the first backup, which has the state before Ressoa.
        save_first(&file, || panic!("the backup must not be rebuilt")).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_backup_that_is_not_json_is_an_error_naming_the_file() {
        let dir = scratch_dir("broken");
        let file = dir.join("backup-sonar.json");
        fs::write(&file, "\u{feff}{\"data\":").unwrap();
        let err = read_backup(&file).unwrap_err();
        assert!(err.starts_with("backup do Sonar ilegível") && err.contains("backup-sonar.json"));
        let _ = fs::remove_dir_all(&dir);
    }

    /// A scratch tree in HKCU, deleted when dropped.
    struct Scratch(String);

    impl Scratch {
        fn new() -> Self {
            Scratch(format!(
                r"Software\RessoaTest-sonar-{}\Sonar.APO",
                std::process::id()
            ))
        }

        fn path(&self) -> String {
            format!(r"HKEY_CURRENT_USER\{}", self.0)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let top = self.0.split('\\').next().unwrap();
            delete_tree(HKEY_CURRENT_USER, top);
        }
    }

    fn put(scratch: &Scratch, sub: &str, name: &str, value: u32) {
        Key::create(HKEY_CURRENT_USER, &format!(r"{}\{sub}", scratch.0))
            .unwrap()
            .set_dword(name, value)
            .unwrap();
    }

    fn found(scratch: &Scratch) -> Vec<(String, String, u32)> {
        let mut all: Vec<_> = scan(&scratch.path())
            .into_iter()
            .map(|v| {
                let sub = v.path.rsplit_once("Sonar.APO").unwrap().1.to_string();
                (sub, v.name, v.value)
            })
            .collect();
        all.sort();
        all
    }

    #[test]
    fn finds_only_the_redirection_values_at_any_depth_and_zeroes_and_restores_them() {
        let scratch = Scratch::new();
        let store = r"Game\Settings\GlobalControl\Store";
        let profile = r"Game\Settings\Profiles\{guid}\Store";
        put(&scratch, store, "kSet_StreamRedirectionState", 1);
        put(&scratch, store, "kSet_StreamRedirectionState2", 0);
        put(&scratch, store, "kSet_CaptureStreamRedirectionState2", 1);
        put(&scratch, store, "kSet_Volume", 1);
        put(&scratch, profile, "kSet_StreamRedirectionState", 1);
        put(&scratch, r"Media", "kSet_StreamRedirectionStateX", 1);
        // Same name but not a DWORD: left alone.
        Key::create(HKEY_CURRENT_USER, &format!(r"{}\Aux", scratch.0))
            .unwrap()
            .set_string("kSet_StreamRedirectionState", "1")
            .unwrap();
        let expected = |a: u32, b: u32, c: u32| {
            vec![
                (
                    format!(r"\{store}"),
                    "kSet_CaptureStreamRedirectionState2".to_string(),
                    b,
                ),
                (
                    format!(r"\{store}"),
                    "kSet_StreamRedirectionState".to_string(),
                    a,
                ),
                (
                    format!(r"\{store}"),
                    "kSet_StreamRedirectionState2".to_string(),
                    0,
                ),
                (
                    format!(r"\{profile}"),
                    "kSet_StreamRedirectionState".to_string(),
                    c,
                ),
            ]
        };
        let before = scan(&scratch.path());
        assert_eq!(found(&scratch), expected(1, 1, 1));
        assert!(before
            .iter()
            .all(|v| v.path.starts_with(PS_PROVIDER) && v.path.contains("Sonar.APO")));

        for v in before.iter().filter(|v| v.value != 0) {
            set_value(v, 0).unwrap();
        }
        assert_eq!(found(&scratch), expected(0, 0, 0));
        let unrelated =
            Key::open_read(HKEY_CURRENT_USER, &format!(r"{}\{store}", scratch.0)).unwrap();
        assert_eq!(unrelated.dword("kSet_Volume"), Some(1));

        for v in &before {
            set_value(v, v.value).unwrap();
        }
        assert_eq!(found(&scratch), expected(1, 1, 1));

        // A key that vanished is skipped, not an error.
        let gone = ApoValue {
            path: format!(r"HKEY_CURRENT_USER\{}\Missing\Store", scratch.0),
            name: "kSet_StreamRedirectionState".to_string(),
            value: 1,
        };
        assert_eq!(set_value(&gone, 0), Ok(()));
        // A root the backup should never hold is an error.
        let bad = ApoValue {
            path: r"HKEY_USERS\x".to_string(),
            ..gone
        };
        assert!(set_value(&bad, 0).is_err());
    }

    #[test]
    fn a_missing_apo_key_scans_to_nothing() {
        assert!(scan(r"HKEY_CURRENT_USER\Software\RessoaTest-does-not-exist").is_empty());
    }

    #[test]
    fn reads_and_writes_the_gg_settings_with_their_column_types() {
        let dir = scratch_dir("gg");
        let (main, ggez) = (dir.join(MAIN_DB), dir.join(GGEZ_DB));
        Connection::open(&main)
            .unwrap()
            .execute_batch(
                "CREATE TABLE settings (key TEXT NOT NULL PRIMARY KEY, value TEXT NOT NULL,
                 updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP);
                 INSERT INTO settings (key, value) VALUES ('shouldAutoStart', 'true');",
            )
            .unwrap();
        Connection::open(&ggez)
            .unwrap()
            .execute_batch(
                "CREATE TABLE sub_apps (id INTEGER PRIMARY KEY AUTOINCREMENT UNIQUE, name TEXT NOT NULL UNIQUE,
                 is_enabled BOOLEAN NOT NULL DEFAULT 0);
                 INSERT INTO sub_apps (name, is_enabled) VALUES ('sonar', 1), ('other', 1);",
            )
            .unwrap();
        assert_eq!(db_text(&main, SQL_AUTO_GET).unwrap(), "true");
        assert_eq!(db_text(&ggez, SQL_SONAR_GET).unwrap(), "1");

        db_exec(&main, SQL_AUTO_SET, ["false"]).unwrap();
        db_exec(&ggez, SQL_SONAR_SET, [0]).unwrap();
        assert_eq!(db_text(&main, SQL_AUTO_GET).unwrap(), "false");
        assert_eq!(db_text(&ggez, SQL_SONAR_GET).unwrap(), "0");
        // Only the Sonar row changes.
        let other = db_text(
            &ggez,
            "select cast(is_enabled as text) from sub_apps where name='other'",
        );
        assert_eq!(other.unwrap(), "1");

        db_exec(&ggez, SQL_SONAR_SET, [1]).unwrap();
        assert_eq!(db_text(&ggez, SQL_SONAR_GET).unwrap(), "1");
        // No row: empty text and a statement that changes nothing.
        db_exec(&main, "delete from settings", []).unwrap();
        assert_eq!(db_text(&main, SQL_AUTO_GET).unwrap(), "");
        db_exec(&main, SQL_AUTO_SET, ["true"]).unwrap();
        // A database that does not exist is an error, and it is not created.
        let missing = dir.join("none.db");
        assert!(db_exec(&missing, SQL_AUTO_SET, ["x"])
            .unwrap_err()
            .contains("none.db"));
        assert!(!missing.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
