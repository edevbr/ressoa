//! `install`, `uninstall` and the internal `finish-uninstall`. Owner: supervisor/CLI task.
//! Per-user files in `%LOCALAPPDATA%\Programs\Ressoa`, the `HKCU` Run value, Start menu shortcuts and the entry of
//! Windows' installed apps. The audio driver (`driver`) is the one step that needs administrator rights: `install`
//! adds it when the PC has no Ressoa endpoints and `uninstall` removes it, each with one UAC prompt.
//! No scheduled task.

use crate::cli::{self, io_text};
use crate::reg::{self, Key};
use crate::{defaults, driver, log, proc};
use ressoa_config::paths;
use ressoa_config::presets::LIBRARY_FILE;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{env, fs, io};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Ressoa";
const EXE: &str = "ressoa.exe";
const UI_EXE: &str = "ressoa-ui.exe";
const RESTORE_LINK: &str = "Restaurar som.lnk";
const APP_LINK: &str = "Ressoa.lnk";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Ressoa";
/// The interface gets this long to close on its own before it is ended.
const UI_GRACE: Duration = Duration::from_secs(4);
/// The engine and its supervisor get this long to exit after the stop signal.
const EXIT_WAIT: Duration = Duration::from_secs(10);
/// `finish-uninstall` retries for this long while the stopping processes release their files.
const DELETE_TRIES: u32 = 50;
const DELETE_PAUSE: Duration = Duration::from_millis(200);

/// Runs `install`, `uninstall` or the internal `finish-uninstall`; `None` when `cmd` is not one of them.
pub fn dispatch(cmd: &str, args: &[&str]) -> Option<Result<(), String>> {
    Some(match (cmd, args) {
        ("install", []) => install(),
        ("uninstall", []) => uninstall(),
        ("finish-uninstall", [dir]) => finish_uninstall(dir),
        _ => return None,
    })
}

/// Installs the driver when the PC does not have it and stops what runs from an earlier install (nothing is copied
/// before this succeeds), then copies the exe, `ressoa-ui.exe` (when it sits next to it), `assets` and the driver
/// package into the install directory and registers the autostart value, the Start menu shortcuts and the
/// installed apps entry.
fn install() -> Result<(), String> {
    prepare()?;
    let exe = env::current_exe()
        .map_err(|e| format!("caminho do executável desconhecido: {}", io_text(&e)))?;
    let src = exe.parent().ok_or("caminho do executável inválido")?;
    let dir = install_dir()?;
    fs::create_dir_all(&dir)
        .map_err(|e| format!("não foi possível criar {}: {}", dir.display(), io_text(&e)))?;
    if !same_dir(src, &dir) {
        copy_payload(&exe, src, &dir).map_err(|e| {
            format!(
                "falha ao copiar os arquivos para {}: {}",
                dir.display(),
                io_text(&e)
            )
        })?;
    }
    register(&dir)?;
    println!("Ressoa instalado em {}.", dir.display());
    println!(
        "Ele inicia junto com o Windows; para iniciar agora, execute {}.",
        dir.join(EXE).display()
    );
    Ok(())
}

/// The autostart value, the Start menu shortcuts and the installed apps entry.
fn register(dir: &Path) -> Result<(), String> {
    Key::create(HKEY_CURRENT_USER, RUN_KEY)
        .and_then(|k| k.set_string(RUN_VALUE, &format!("\"{}\"", dir.join(EXE).display())))
        .map_err(|e| format!("falha ao registrar a inicialização com o Windows: {e}"))?;
    create_shortcuts(dir).map_err(|e| format!("falha ao criar os atalhos: {e}"))?;
    write_uninstall_entry(UNINSTALL_KEY, dir)
        .map_err(|e| format!("falha ao registrar o Ressoa em Aplicativos instalados: {e}"))
}

fn prepare() -> Result<(), String> {
    driver::ensure()?;
    stop_running()
}

/// Stops what runs from an earlier install, so the copy finds no locked file: the interface (asked to close, ended
/// after `UI_GRACE`) and the engine with its supervisor.
fn stop_running() -> Result<(), String> {
    proc::close_windows(&proc::pids(UI_EXE));
    if !proc::wait_gone(UI_EXE, UI_GRACE) {
        proc::pids(UI_EXE).into_iter().for_each(proc::terminate);
    }
    cli::stop_engine()?;
    if proc::wait_gone(EXE, EXIT_WAIT) {
        Ok(())
    } else {
        Err(format!(
            "o Ressoa continua em execução depois de {} s; feche-o e tente de novo",
            EXIT_WAIT.as_secs()
        ))
    }
}

/// Stops the engine and the interface, restores the Windows defaults, removes the driver, the autostart value, the
/// shortcuts and the installed apps entry, then hands the deletion of the install directory to a copy of this exe in
/// `%TEMP%` (a running exe cannot delete itself).
fn uninstall() -> Result<(), String> {
    stop_running()?;
    restore_system();
    if let Ok(run) = Key::create(HKEY_CURRENT_USER, RUN_KEY) {
        run.delete_value(RUN_VALUE);
    }
    reg::delete_tree(HKEY_CURRENT_USER, UNINSTALL_KEY);
    let menu = start_menu_dir()?;
    for link in [RESTORE_LINK, APP_LINK] {
        let _ = fs::remove_file(menu.join(link));
    }
    let dir = install_dir()?;
    let helper = env::temp_dir().join(format!("ressoa-uninstall-{}.exe", std::process::id()));
    let exe = env::current_exe()
        .map_err(|e| format!("caminho do executável desconhecido: {}", io_text(&e)))?;
    fs::copy(&exe, &helper).map_err(|e| format!("falha ao preparar a remoção: {}", io_text(&e)))?;
    Command::new(&helper)
        .arg("finish-uninstall")
        .arg(&dir)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map_err(|e| format!("falha ao iniciar a remoção: {e}"))?;
    println!(
        "Ressoa desinstalado; os arquivos de {} saem em instantes.",
        dir.display()
    );
    Ok(())
}

/// Gives back what the install changed outside its directory: the Windows defaults (and the original names of the
/// endpoints), then the driver. A failure is shown, not fatal: the rest of the uninstall must still run.
fn restore_system() {
    if let Err(e) = defaults::restore() {
        warn(&e);
    }
    if let Err(e) = driver::uninstall() {
        warn(&format!("falha ao remover o driver do Ressoa: {e}"));
    }
}

/// Runs from `%TEMP%`: deletes the install directory, then its own exe. Only the real install directory is
/// accepted, whatever the command line says.
fn finish_uninstall(dir: &str) -> Result<(), String> {
    if Path::new(dir) != install_dir()? {
        return Err("diretório de instalação inesperado".to_string());
    }
    let removed = remove_dir(dir);
    delete_helper();
    removed
}

/// Retries while the stopping processes release their files.
fn remove_dir(dir: &str) -> Result<(), String> {
    for _ in 0..DELETE_TRIES {
        if !Path::new(dir).exists() || fs::remove_dir_all(dir).is_ok() {
            return Ok(());
        }
        std::thread::sleep(DELETE_PAUSE);
    }
    let msg = format!("não foi possível remover {dir}: arquivos em uso");
    log::warn(&msg);
    Err(msg)
}

/// A running exe cannot delete itself: a hidden `cmd` waits a couple of seconds (about three pings) and deletes it.
/// Only a `ressoa-uninstall-*.exe` in `%TEMP%` is ever deleted, never the installed exe.
fn delete_helper() {
    let Ok(exe) = env::current_exe() else { return };
    let is_helper = exe
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("ressoa-uninstall-"))
        && exe.parent().is_some_and(|p| same_dir(p, &env::temp_dir()));
    if is_helper {
        let _ = Command::new("cmd")
            .raw_arg(format!(
                r#"/c ping -n 3 127.0.0.1 >nul & del /f /q "{}""#,
                exe.display()
            ))
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn();
    }
}

fn install_dir() -> Result<PathBuf, String> {
    let base = env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .ok_or("LOCALAPPDATA não definido")?;
    Ok(PathBuf::from(base).join("Programs").join("Ressoa"))
}

fn start_menu_dir() -> Result<PathBuf, String> {
    let base = env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .ok_or("APPDATA não definido")?;
    Ok(PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"))
}

fn same_dir(a: &Path, b: &Path) -> bool {
    matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

fn copy_payload(exe: &Path, src: &Path, dir: &Path) -> io::Result<()> {
    fs::copy(exe, dir.join(EXE))?;
    if src.join(UI_EXE).is_file() {
        fs::copy(src.join(UI_EXE), dir.join(UI_EXE))?;
    }
    let assets = paths::assets_dir();
    if assets.join(LIBRARY_FILE).is_file() {
        copy_tree(&assets, &dir.join("assets"))?;
    }
    let package = src.join(driver::PACKAGE_DIR);
    if package.is_dir() {
        copy_tree(&package, &dir.join(driver::PACKAGE_DIR))?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// "Restaurar som" (always) and "Ressoa" (when the UI exe was installed).
fn create_shortcuts(dir: &Path) -> Result<(), String> {
    let menu = start_menu_dir()?;
    fs::create_dir_all(&menu).map_err(|e| e.to_string())?;
    // SAFETY: COM apartment for this thread, needed by the shell link object.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?
    };
    shortcut(
        &menu.join(RESTORE_LINK),
        &dir.join(EXE),
        "restore-defaults",
        "Restaurar o som do Windows",
    )
    .map_err(|e| e.to_string())?;
    let ui = dir.join(UI_EXE);
    if ui.is_file() {
        shortcut(&menu.join(APP_LINK), &ui, "", "Ressoa").map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn shortcut(
    link_file: &Path,
    target: &Path,
    args: &str,
    description: &str,
) -> windows::core::Result<()> {
    // SAFETY: COM calls on an initialized apartment with valid wide strings that outlive each call.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.to_string_lossy().as_ref()))?;
        link.SetArguments(&HSTRING::from(args))?;
        link.SetDescription(&HSTRING::from(description))?;
        if let Some(parent) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(parent.to_string_lossy().as_ref()))?;
        }
        link.cast::<IPersistFile>()?
            .Save(&HSTRING::from(link_file.to_string_lossy().as_ref()), true)
    }
}

/// A step of the uninstall that failed but must not stop it: logged and shown.
fn warn(msg: &str) {
    log::warn(msg);
    eprintln!("ressoa: {msg}");
}

/// The entry of Windows' installed apps (per user): `ressoa uninstall` is its uninstaller.
fn write_uninstall_entry(key_path: &str, dir: &Path) -> windows::core::Result<()> {
    let exe = dir.join(EXE);
    let ui = dir.join(UI_EXE);
    let icon = if ui.is_file() { &ui } else { &exe };
    let kb = u32::try_from(dir_size(dir) / 1024).unwrap_or(u32::MAX);
    let key = Key::create(HKEY_CURRENT_USER, key_path)?;
    for (name, value) in [
        ("DisplayName", "Ressoa".to_string()),
        ("DisplayIcon", icon.display().to_string()),
        ("Publisher", "Evandro".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("InstallLocation", dir.display().to_string()),
        (
            "UninstallString",
            format!("\"{}\" uninstall", exe.display()),
        ),
    ] {
        key.set_string(name, &value)?;
    }
    for (name, value) in [("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", kb)] {
        key.set_dword(name, value)?;
    }
    Ok(())
}

/// Bytes of the files below `dir`.
fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
        .map(|(path, meta)| {
            if meta.is_dir() {
                dir_size(&path)
            } else {
                meta.len()
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_tree_copies_nested_files() {
        let root = env::temp_dir().join(format!("ressoa-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (from, to) = (root.join("from"), root.join("to"));
        fs::create_dir_all(from.join("games")).unwrap();
        fs::write(from.join("presets.toml"), "a").unwrap();
        fs::write(from.join("games").join("x.jpg"), "bb").unwrap();
        copy_tree(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(to.join("presets.toml")).unwrap(), "a");
        assert_eq!(
            fs::read_to_string(to.join("games").join("x.jpg")).unwrap(),
            "bb"
        );
        assert!(same_dir(&from, &from.join("games").join("..")));
        assert!(!same_dir(&from, &to));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn finish_uninstall_refuses_any_other_directory() {
        let victim = env::temp_dir().join(format!("ressoa-keep-{}", std::process::id()));
        fs::create_dir_all(&victim).unwrap();
        assert!(finish_uninstall(victim.to_str().unwrap()).is_err());
        assert!(victim.exists());
        let _ = fs::remove_dir_all(&victim);
    }

    #[test]
    fn the_uninstall_entry_has_what_windows_needs_and_goes_away() {
        let root = env::temp_dir().join(format!("ressoa-entry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join(EXE), vec![0u8; 3000]).unwrap();
        fs::write(root.join("assets").join("x.toml"), vec![0u8; 2500]).unwrap();
        let key_path = format!(r"Software\RessoaTest-install-{}", std::process::id());
        write_uninstall_entry(&key_path, &root).unwrap();
        let query = || {
            Command::new("reg")
                .args(["query", &format!(r"HKCU\{key_path}")])
                .creation_flags(CREATE_NO_WINDOW.0)
                .output()
                .unwrap()
        };
        let out = query();
        assert!(out.status.success());
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("NoModify    REG_DWORD    0x1"));
        assert!(text.contains("NoRepair    REG_DWORD    0x1"));
        assert!(text.contains("EstimatedSize    REG_DWORD    0x5"));
        assert!(text.contains(&format!("\"{}\" uninstall", root.join(EXE).display())));
        assert!(text.contains(&format!("InstallLocation    REG_SZ    {}", root.display())));
        assert!(text.contains("DisplayName    REG_SZ    Ressoa"));
        // No ressoa-ui.exe in the folder: the icon is the exe.
        assert!(text.contains(&format!(
            "DisplayIcon    REG_SZ    {}",
            root.join(EXE).display()
        )));
        reg::delete_tree(HKEY_CURRENT_USER, &key_path);
        assert!(!query().status.success());
        let _ = fs::remove_dir_all(&root);
    }
}
