//! Command line (`ressoa <comando>`): dispatch, console attachment and the engine control commands.
//! Owner: supervisor/CLI task. Configuration commands are in `config_cmd`, install/uninstall in `install`.

use crate::{checks, config_cmd, defaults, install, log};
use ressoa_win::status::{self, State, StatusReader};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE, STILL_ACTIVE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
    STD_OUTPUT_HANDLE,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// How long `stop` waits for the engine to disappear.
const STOP_WAIT: Duration = Duration::from_secs(5);

const USAGE: &str = "\
Uso: ressoa [comando]

Sem comando, o Ressoa roda em segundo plano (supervisor).

Comandos:
  --version, -V               mostra a versão
  atualizacao                 procura versão nova agora (avisa e grava o estado, como o supervisor)
  status                      mostra o estado do motor
  set <caminho> <valor>       altera a configuração (ex.: channels.game.sound.bass_db 3)
  preset <canal> <nome>       aplica um preset ao canal (game, chat, media ou aux)
  mic-preset                  lista os presets de microfone (cadeia de voz do G HUB)
  mic-preset <nome>           aplica um preset de microfone
  mic-preset importar-ghub    traz os presets de microfone do G HUB instalado
  output <id ou nome>         escolhe o dispositivo de saída (fone) preferido
  import <configs.json>       importa os presets do Sonar
  restore-defaults            devolve os padrões de áudio do Windows aos dispositivos físicos
  stop                        para o motor
  install                     instala para o usuário atual (sem administrador)
  uninstall                   desinstala";

/// The exe is a windows-subsystem program: connect it to the console of the shell that started it, if any.
/// Redirected standard handles are left alone.
pub fn attach_console() {
    // SAFETY: console and handle calls on our own process; the CONOUT$ handle stays open for the process lifetime.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return;
        }
        let Ok(out) = CreateFileW(
            w!("CONOUT$"),
            GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        ) else {
            return;
        };
        for std in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if GetStdHandle(std).map_or(true, |h| h.is_invalid()) {
                let _ = SetStdHandle(std, out);
            }
        }
    }
}

/// Runs a console command. `args[0]` is the command name.
pub fn run(args: &[String]) -> i32 {
    attach_console();
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    let result = match (args[0].as_str(), rest.as_slice()) {
        ("--version" | "-V", []) => Some(version_command()),
        ("atualizacao", []) => Some(crate::atualizacao::checar_agora()),
        ("status", []) => Some(status_command()),
        ("stop", []) => Some(stop_engine()),
        ("restore-defaults", []) => Some(restore_defaults()),
        (cmd, rest) => config_cmd::dispatch(cmd, rest).or_else(|| install::dispatch(cmd, rest)),
    };
    match result {
        Some(Ok(())) => 0,
        Some(Err(e)) => {
            eprintln!("ressoa: {e}");
            1
        }
        None => {
            eprintln!("{USAGE}");
            2
        }
    }
}

fn version_command() -> Result<(), String> {
    println!("Ressoa {}", ressoa_config::VERSAO);
    Ok(())
}

fn restore_defaults() -> Result<(), String> {
    defaults::restore().inspect_err(|e| log::warn(e))?;
    println!("Padrões de áudio do Windows restaurados.");
    Ok(())
}

/// Windows error codes that users meet while installing or importing, in Portuguese; others keep the OS text.
pub fn io_text(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(2 | 3) => "arquivo ou pasta não encontrado".to_string(),
        Some(5) => "acesso negado".to_string(),
        Some(32) => "arquivo em uso por outro processo".to_string(),
        _ => e.to_string(),
    }
}

/// Asks the engine to stop and waits until it is gone. No engine running is not an error.
pub fn stop_engine() -> Result<(), String> {
    if !status::signal_stop() {
        println!("O Ressoa não está em execução.");
        return Ok(());
    }
    let deadline = Instant::now() + STOP_WAIT;
    while engine_alive() {
        if Instant::now() >= deadline {
            return Err(format!("o motor não parou em {} s", STOP_WAIT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("Ressoa parado.");
    Ok(())
}

/// The engine's status mapping, only while its process is alive (a UI that keeps the mapping open outlives a crash).
fn live_engine() -> Option<StatusReader> {
    StatusReader::open().filter(|r| process_alive(r.status().pid))
}

fn process_alive(pid: u32) -> bool {
    // SAFETY: query-only process handle, closed before returning.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut code = 0u32;
        let running =
            GetExitCodeProcess(handle, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let _ = CloseHandle(handle);
        running
    }
}

/// A live engine that does not say `Stopped` yet.
fn engine_alive() -> bool {
    live_engine().is_some_and(|r| r.status().state.load(Ordering::Acquire) != State::Stopped as u32)
}

fn status_command() -> Result<(), String> {
    match live_engine() {
        Some(reader) => print!("{}", describe(&reader)),
        None => {
            println!("parado");
            println!("Sonar em execução: {}", yes_no(checks::sonar_running()));
            println!(
                "APO da SteelSeries redirecionando: {}",
                yes_no(checks::apo_redirecting())
            );
        }
    }
    Ok(())
}

fn describe(reader: &StatusReader) -> String {
    use status::flags;
    let s = reader.status();
    let flag = |bit: u32| s.flags.load(Ordering::Relaxed) & bit != 0;
    let count = |c: &std::sync::atomic::AtomicU32| c.load(Ordering::Relaxed);
    let exclusive = if flag(flags::OUTPUT_EXCLUSIVE) {
        "sim (proteção do compartilhamento de tela ativa)"
    } else {
        "não (o Discord pode capturar o áudio na tela inteira)"
    };
    let mic = match (flag(flags::MIC_ACTIVE), flag(flags::MIC_EXCLUSIVE)) {
        (false, _) => "inativo",
        (true, false) => "ativo",
        (true, true) => "ativo, exclusivo",
    };
    let latency_ms = format!("{:.1}", f64::from(count(&s.latency_us)) / 1000.0).replace('.', ",");
    let mut out = format!(
        "Estado: {}\nSaída: {}\nSaída exclusiva: {exclusive}\nMicrofone: {mic}\nLatência: {latency_ms} ms\n",
        state_name(s.state.load(Ordering::Acquire)),
        status::read_text(&s.output_name),
    );
    out.push_str(&format!(
        "Contadores (saída): subfluxo {}, estouro {}, descontinuidade {}, atraso {}, não finito {}\n",
        count(&s.underrun),
        count(&s.overrun),
        count(&s.discontinuity),
        count(&s.late),
        count(&s.nonfinite)
    ));
    out.push_str(&format!(
        "Contadores (microfone): subfluxo {}, estouro {}, atraso {}\n",
        count(&s.mic_underrun),
        count(&s.mic_overrun),
        count(&s.mic_late)
    ));
    let message = status::read_text(&s.message);
    if !message.is_empty() {
        out.push_str(&format!("Mensagem: {message}\n"));
    }
    out
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "sim"
    } else {
        "não"
    }
}

fn state_name(raw: u32) -> &'static str {
    match raw {
        1 => "iniciando",
        2 => "rodando",
        3 => "reconfigurando",
        4 => "degradado",
        5 => "parando",
        _ => "parado",
    }
}
