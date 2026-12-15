//! `ressoa driver install` and `ressoa driver uninstall`: the RessoaAudio package (`driver\` next to `ressoa.exe`,
//! built by `scripts/gerar-driver.ps1`) and its root device `Root\RessoaAudio`, created the way `devcon install`
//! does. Both need administrator rights: without them the command starts itself again with the `runas` verb (one
//! UAC prompt), waits, and reports the exit code. The elevated copy has no console, so its errors go to the log.

use crate::log;
use ressoa_config::paths;
use ressoa_win::devices::{self, Flow};
use ressoa_win::{com, security};
use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, thread};
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DiUninstallDevice, SetupDiCallClassInstaller, SetupDiCreateDeviceInfoList,
    SetupDiCreateDeviceInfoW, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
    SetupDiGetClassDevsW, SetupDiGetDeviceRegistryPropertyW, SetupDiSetDeviceRegistryPropertyW,
    UpdateDriverForPlugAndPlayDevicesW, DICD_GENERATE_ID, DIF_REGISTERDEVICE, DIGCF_ALLCLASSES,
    GUID_DEVCLASS_MEDIA, HDEVINFO, INSTALLFLAG_FORCE, SPDRP_HARDWAREID, SP_DEVINFO_DATA,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HWND, WAIT_TIMEOUT};
use windows::Win32::System::Com::{
    CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, WaitForSingleObject, CREATE_NO_WINDOW,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// Hardware id of the root device (`Root\RessoaAudio` in the INF).
const HARDWARE_ID: &str = r"Root\RessoaAudio";
/// Folder of the package next to `ressoa.exe`, and the INF inside it (also the original name `pnputil` lists).
pub const PACKAGE_DIR: &str = "driver";
const INF: &str = "RessoaAudio.inf";
/// The elevated copy gets this long (UAC prompt included) before the wait gives up.
const ELEVATED_WAIT_MS: u32 = 10 * 60 * 1000;

/// Runs `driver install` or `driver uninstall`; `None` when `cmd` is not one of them.
pub fn dispatch(cmd: &str, args: &[&str]) -> Option<Result<(), String>> {
    Some(match (cmd, args) {
        ("driver", ["install"]) => install(),
        ("driver", ["uninstall"]) => uninstall(),
        _ => return None,
    })
}

/// The Ressoa driver has endpoints on this PC (active or turned off). The endpoints are what the engine uses, so
/// a package or a device without them does not count.
pub fn present() -> bool {
    // Own thread: the COM apartment stays out of the caller, which needs a single-threaded one for the shortcuts.
    thread::spawn(|| {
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

/// Installs the driver unless it is already there.
pub fn ensure() -> Result<(), String> {
    if present() {
        Ok(())
    } else {
        install()
    }
}

/// Adds the package to the driver store and creates the root device when it does not exist. Safe to repeat. The
/// package is looked for before asking for administrator rights, so a missing one fails without a prompt.
pub fn install() -> Result<(), String> {
    let inf = package_inf()?;
    run("install", || {
        add_package(&inf)?;
        if device_count()? == 0 {
            add_device(&inf)?;
        }
        Ok(())
    })?;
    println!("Driver do Ressoa instalado.");
    Ok(())
}

/// Removes the devices with the Ressoa hardware id and the package from the driver store. Safe to repeat; with
/// nothing installed it does not even ask for administrator rights.
pub fn uninstall() -> Result<(), String> {
    if !security::is_elevated().unwrap_or(false) && device_count()? == 0 && published()?.is_empty()
    {
        println!("O driver do Ressoa não está instalado.");
        return Ok(());
    }
    run("uninstall", || {
        remove_devices()?;
        published()?
            .iter()
            .try_for_each(|name| delete_package(name))
    })?;
    println!("Driver do Ressoa removido.");
    Ok(())
}

/// Runs `work` with administrator rights: here when elevated, else in an elevated copy of this exe.
fn run(action: &str, work: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if security::is_elevated().unwrap_or(false) {
        return work().inspect_err(|e| log::warn(&format!("driver {action}: {e}")));
    }
    let exe = env::current_exe().map_err(|e| format!("caminho do executável desconhecido: {e}"))?;
    let params = format!("driver {action}");
    // Own thread: the shell wants a single-threaded COM apartment, which the caller may not have.
    let code = thread::spawn(move || run_elevated(&exe, &params))
        .join()
        .map_err(|_| "falha ao pedir permissão de administrador".to_string())??;
    match code {
        0 => Ok(()),
        code => Err(format!(
            "o comando do driver terminou com o código {code}; os detalhes estão em {}",
            paths::data_dir().join("engine.log").display()
        )),
    }
}

/// Starts `exe params` with the `runas` verb (UAC prompt), waits and returns its exit code.
fn run_elevated(exe: &Path, params: &str) -> Result<u32, String> {
    let file = HSTRING::from(exe.to_string_lossy().as_ref());
    let params = HSTRING::from(params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` is initialized with its size and its strings outlive the calls; the process handle that
    // `SEE_MASK_NOCLOSEPROCESS` returns is waited on and closed here.
    unsafe {
        // The shell wants a single-threaded apartment; a thread that already has another one keeps it.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        ShellExecuteExW(&mut info).map_err(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                "a permissão de administrador foi negada".to_string()
            } else {
                format!("não foi possível pedir permissão de administrador: {e}")
            }
        })?;
        let wait = WaitForSingleObject(info.hProcess, ELEVATED_WAIT_MS);
        let mut code = 0u32;
        let read = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if wait == WAIT_TIMEOUT {
            return Err("o comando do driver não terminou em 10 minutos".to_string());
        }
        read.map_err(|e| format!("código de saída do comando do driver: {e}"))?;
        Ok(code)
    }
}

/// The INF in `driver\` next to this exe.
fn package_inf() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let inf = exe
        .parent()
        .ok_or("caminho do executável inválido")?
        .join(PACKAGE_DIR)
        .join(INF);
    if inf.is_file() {
        Ok(inf)
    } else {
        Err(format!(
            "pacote do driver não encontrado em {}; gere com scripts\\gerar-driver.ps1",
            inf.display()
        ))
    }
}

/// `pnputil` arguments that publish the package and install it on the matching devices.
fn add_args(inf: &Path) -> Vec<OsString> {
    vec!["/add-driver".into(), inf.into(), "/install".into()]
}

/// `pnputil` arguments that drop a published package (`oemNN.inf`) and uninstall it from its devices.
fn delete_args(published: &str) -> Vec<OsString> {
    ["/delete-driver", published, "/uninstall", "/force"]
        .map(OsString::from)
        .to_vec()
}

/// Output of `pnputil` (text; the names it prints are ASCII whatever the language). From the system folder the
/// Windows API reports, never from `%SystemRoot%`: this process may be elevated, and the environment comes from the
/// user, so a changed variable would run someone else's `pnputil` as administrator.
fn pnputil(args: &[OsString]) -> Result<String, String> {
    let out = Command::new(system_dir()?.join("pnputil.exe"))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|e| format!("não foi possível rodar o pnputil: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!(
            "pnputil terminou com o código {}: {}",
            out.status.code().unwrap_or(-1),
            text.trim()
        ))
    }
}
/// `C:\Windows\System32` as Windows reports it.
fn system_dir() -> Result<PathBuf, String> {
    let mut buf = [0u16; 260];
    // SAFETY: the buffer outlives the call; the returned length is checked against its size.
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return Err("pasta de sistema do Windows desconhecida".to_string());
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

/// The package must be in the driver store afterwards, whatever code `pnputil` ends with (it is not the same
/// when the package was already there or when no device was waiting for it).
fn add_package(inf: &Path) -> Result<(), String> {
    let added = pnputil(&add_args(inf));
    if published()?.is_empty() {
        return Err(added
            .err()
            .unwrap_or_else(|| "o pnputil não publicou o pacote do driver".to_string()));
    }
    Ok(())
}

fn delete_package(published: &str) -> Result<(), String> {
    pnputil(&delete_args(published)).map(|_| ())
}

/// Published names (`oemNN.inf`) of the Ressoa packages in the driver store.
fn published() -> Result<Vec<String>, String> {
    pnputil(&["/enum-drivers".into()]).map(|listing| published_infs(&listing))
}

/// `oemNN.inf` of every entry of `pnputil /enum-drivers` whose original name is `RessoaAudio.inf`. An entry is a
/// run of lines up to a blank line; the labels are translated ("Published Name", "Nome publicado"), the file
/// names are not.
fn published_infs(listing: &str) -> Vec<String> {
    let mut entries = vec![String::new()];
    for line in listing.lines() {
        match (line.trim().is_empty(), entries.last_mut()) {
            (true, _) => entries.push(String::new()),
            (false, Some(entry)) => {
                entry.push_str(line);
                entry.push(' ');
            }
            (false, None) => {}
        }
    }
    entries.iter().filter_map(|e| published_name(e)).collect()
}

fn published_name(entry: &str) -> Option<String> {
    let words = || entry.split(|c: char| c.is_whitespace() || c == ':');
    words().any(|w| w.eq_ignore_ascii_case(INF)).then_some(())?;
    words()
        .find(|w| is_published_name(w))
        .map(str::to_lowercase)
}

/// `oem` + digits + `.inf`, the name the driver store gives a package.
fn is_published_name(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    lower
        .strip_prefix("oem")
        .and_then(|rest| rest.strip_suffix(".inf"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The hardware id as a REG_MULTI_SZ value: the string, its NUL and the NUL that ends the list.
fn hardware_id_multi_sz() -> Vec<u8> {
    HARDWARE_ID
        .encode_utf16()
        .chain([0, 0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// A REG_MULTI_SZ value (UTF-16 bytes) that lists the Ressoa hardware id, compared without case.
fn lists_hardware_id(multi_sz: &[u8]) -> bool {
    let units: Vec<u16> = multi_sz
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    units
        .split(|&u| u == 0)
        .any(|id| String::from_utf16_lossy(id).eq_ignore_ascii_case(HARDWARE_ID))
}

/// Device information set that is destroyed on drop.
struct DevInfo(HDEVINFO);

impl Drop for DevInfo {
    fn drop(&mut self) {
        // SAFETY: the set was created by SetupAPI and is destroyed once.
        let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn setup(e: windows::core::Error) -> String {
    e.to_string()
}

fn blank_device() -> SP_DEVINFO_DATA {
    SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
        ..Default::default()
    }
}

/// Calls `visit` for every device of the root enumerator that has the Ressoa hardware id (present or not) and
/// returns how many there were.
fn for_each_device(
    mut visit: impl FnMut(HDEVINFO, &SP_DEVINFO_DATA) -> Result<(), String>,
) -> Result<usize, String> {
    // SAFETY: SetupAPI enumeration over a set that lives until `set` drops; `data` is initialized each round.
    unsafe {
        let set =
            DevInfo(SetupDiGetClassDevsW(None, w!("ROOT"), None, DIGCF_ALLCLASSES).map_err(setup)?);
        let mut count = 0;
        for index in 0.. {
            let mut data = blank_device();
            if SetupDiEnumDeviceInfo(set.0, index, &mut data).is_err() {
                break;
            }
            let mut ids = [0u8; 512];
            let read = SetupDiGetDeviceRegistryPropertyW(
                set.0,
                &data,
                SPDRP_HARDWAREID,
                None,
                Some(&mut ids),
                None,
            );
            if read.is_ok() && lists_hardware_id(&ids) {
                count += 1;
                visit(set.0, &data)?;
            }
        }
        Ok(count)
    }
}

fn device_count() -> Result<usize, String> {
    for_each_device(|_, _| Ok(()))
}

fn remove_devices() -> Result<(), String> {
    let mut reboot = BOOL(0);
    for_each_device(|set, data| {
        // SAFETY: `set` and `data` come from the live enumeration that calls this.
        unsafe { DiUninstallDevice(HWND::default(), set, data, 0, Some(&mut reboot)) }
            .map_err(setup)
    })?;
    if reboot.as_bool() {
        println!("Reinicie o Windows para concluir a remoção do driver.");
    }
    Ok(())
}

/// Creates `Root\RessoaAudio` (class MEDIA) and binds the package to it.
fn add_device(inf: &Path) -> Result<(), String> {
    // SAFETY: SetupAPI calls on a set that lives until `set` drops, a device record initialized with its size
    // and strings that outlive the calls.
    unsafe {
        let set =
            DevInfo(SetupDiCreateDeviceInfoList(Some(&GUID_DEVCLASS_MEDIA), None).map_err(setup)?);
        let mut data = blank_device();
        SetupDiCreateDeviceInfoW(
            set.0,
            w!("MEDIA"),
            &GUID_DEVCLASS_MEDIA,
            PCWSTR::null(),
            None,
            DICD_GENERATE_ID,
            Some(&mut data),
        )
        .map_err(setup)?;
        SetupDiSetDeviceRegistryPropertyW(
            set.0,
            &mut data,
            SPDRP_HARDWAREID,
            Some(&hardware_id_multi_sz()),
        )
        .map_err(setup)?;
        SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set.0, Some(&data)).map_err(setup)?;
        UpdateDriverForPlugAndPlayDevicesW(
            None,
            &HSTRING::from(HARDWARE_ID),
            &HSTRING::from(inf.to_string_lossy().as_ref()),
            INSTALLFLAG_FORCE,
            None,
        )
        .map_err(|e| format!("não foi possível instalar o driver no dispositivo: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "Microsoft PnP Utility\r\n\r\n\
Published Name:     oem3.inf\r\n\
Original Name:      realtek.inf\r\n\
Provider Name:      Realtek\r\n\r\n\
Published Name:     oem12.inf\r\n\
Original Name:      ressoaaudio.inf\r\n\
Provider Name:      Ressoa\r\n\
Class Name:         Sound, video and game controllers\r\n\r\n";

    const PORTUGUESE: &str = "Utilitario PnP da Microsoft\r\n\r\n\
Nome publicado:     OEM7.INF\r\n\
Nome original:      RessoaAudio.inf\r\n\
Nome do provedor:   Ressoa\r\n\r\n\
Nome publicado:     oem8.inf\r\n\
Nome original:      outro.inf\r\n";

    #[test]
    fn the_published_name_is_found_in_any_language() {
        assert_eq!(published_infs(ENGLISH), ["oem12.inf"]);
        assert_eq!(published_infs(PORTUGUESE), ["oem7.inf"]);
    }

    #[test]
    fn every_version_of_the_package_is_found_and_other_drivers_are_not() {
        let two = format!("{ENGLISH}{PORTUGUESE}");
        assert_eq!(published_infs(&two), ["oem12.inf", "oem7.inf"]);
        assert!(published_infs("").is_empty());
        assert!(published_infs("Published Name: oem1.inf\nOriginal Name: x.inf\n").is_empty());
        // The original name alone, without a published name, is not a package.
        assert!(published_infs("Original Name: ressoaaudio.inf\n").is_empty());
    }

    #[test]
    fn only_oem_numbers_are_published_names() {
        for good in ["oem0.inf", "OEM123.INF"] {
            assert!(is_published_name(good), "{good}");
        }
        for bad in [
            "oem.inf",
            "oem1.sys",
            "oemx.inf",
            "xoem1.inf",
            "ressoaaudio.inf",
            "",
        ] {
            assert!(!is_published_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_hardware_id_is_compared_without_case_inside_a_multi_string() {
        let own = hardware_id_multi_sz();
        assert_eq!(own[own.len() - 4..], [0, 0, 0, 0]);
        assert!(lists_hardware_id(&own));
        let mut mixed: Vec<u8> = "ROOT\\OTHER"
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(!lists_hardware_id(&mixed));
        mixed.extend(
            "root\\ressoaaudio"
                .encode_utf16()
                .chain([0, 0])
                .flat_map(u16::to_le_bytes),
        );
        assert!(lists_hardware_id(&mixed));
        assert!(!lists_hardware_id(&[]));
        assert!(!lists_hardware_id(&[0, 0, 0, 0]));
    }

    #[test]
    fn the_pnputil_command_lines() {
        let add = add_args(Path::new(r"C:\Ressoa\driver\RessoaAudio.inf"));
        assert_eq!(
            add,
            [
                "/add-driver",
                r"C:\Ressoa\driver\RessoaAudio.inf",
                "/install"
            ]
            .map(OsString::from)
        );
        assert_eq!(
            delete_args("oem12.inf"),
            ["/delete-driver", "oem12.inf", "/uninstall", "/force"].map(OsString::from)
        );
    }

    #[test]
    fn unknown_driver_commands_are_not_ours() {
        assert!(dispatch("driver", &[]).is_none());
        assert!(dispatch("driver", &["x"]).is_none());
        assert!(dispatch("install", &[]).is_none());
    }
}
