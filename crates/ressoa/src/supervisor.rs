//! Supervisor (`ressoa.exe` without arguments): keeps one `ressoa engine` child alive, restarts it after a crash and
//! puts the physical Windows defaults back when it gives up or when the session ends. Owner: supervisor/CLI task.

use crate::{cli, defaults, log};
use ressoa_win::{security, status};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_BASIC_LIMIT_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, TerminateProcess, CREATE_NO_WINDOW, PROCESS_TERMINATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, MSG,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_ENDSESSION, WNDCLASSW,
};

/// Engine exit codes the supervisor never retries (`engine.rs`): 3 Sonar running, 4 elevated, 5 driver missing,
/// 6 APO redirecting, 7 already running.
const EXIT_ELEVATED: i32 = 4;
const EXIT_ALREADY_RUNNING: i32 = 7;
/// Abnormal exits tolerated inside the window before the supervisor restores the defaults and stops.
const MAX_FAILURES: usize = 3;
const FAILURE_WINDOW: Duration = Duration::from_secs(30);
/// Shutdown budget: the engine gets `STOP_GRACE` to exit after the stop signal, then it is killed.
const STOP_GRACE: Duration = Duration::from_secs(3);
const KILL_GRACE: Duration = Duration::from_millis(1500);

/// Shutdown requested (Ctrl+C, console close, logoff, `WM_ENDSESSION`).
static STOP: AtomicBool = AtomicBool::new(false);
/// `supervise` returned: defaults are restored and the process is about to exit.
static DONE: AtomicBool = AtomicBool::new(false);
/// Pid of the running engine child, 0 when none.
static ENGINE_PID: AtomicU32 = AtomicU32::new(0);

pub fn run() -> i32 {
    cli::attach_console(); // lets Ctrl+C reach us when started from a terminal; harmless without one
    if security::is_elevated().unwrap_or(false) {
        log::warn("o Ressoa não roda elevado; abra-o sem administrador");
        return EXIT_ELEVATED;
    }
    let Some(_instance) = single_instance() else {
        return EXIT_ALREADY_RUNNING;
    };
    let Ok(exe) = std::env::current_exe() else {
        return 1;
    };
    restore_if_pointed(); // a previous process tree died with the defaults pointed at the virtual endpoints
    std::thread::spawn(message_loop);
    crate::atualizacao::iniciar(&exe);
    // SAFETY: registering a handler that only touches atomics and the status event.
    let _ = unsafe { SetConsoleCtrlHandler(Some(on_console_event), true) };
    let job = kill_on_close_job()
        .inspect_err(|e| log::warn(&format!("job object do motor: {e}")))
        .ok();
    let code = supervise(&exe, job);
    DONE.store(true, Ordering::SeqCst);
    code
}

/// What to do after an engine exit.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Finish(i32),
    RestoreAndFinish(i32),
    Restart,
}

/// Abnormal exits inside the sliding window.
#[derive(Default)]
struct Failures(Vec<Instant>);

impl Failures {
    /// Records a failure; true when it is the `MAX_FAILURES`-th inside `FAILURE_WINDOW`.
    fn record(&mut self, now: Instant) -> bool {
        self.0.push(now);
        self.0.retain(|&t| now.duration_since(t) <= FAILURE_WINDOW);
        self.0.len() >= MAX_FAILURES
    }
}

fn next_step(code: i32, stopping: bool, failures: &mut Failures, now: Instant) -> Step {
    match code {
        _ if stopping => Step::RestoreAndFinish(0),
        0 => Step::Finish(0),
        // Another engine owns the defaults: leave them alone.
        EXIT_ALREADY_RUNNING => Step::Finish(code),
        3..=6 => Step::RestoreAndFinish(code),
        _ if failures.record(now) => Step::RestoreAndFinish(code),
        _ => Step::Restart,
    }
}

fn supervise(exe: &Path, job: Option<HANDLE>) -> i32 {
    let mut failures = Failures::default();
    loop {
        if STOP.load(Ordering::SeqCst) {
            return 0;
        }
        let code = match launch(exe, job) {
            Ok(code) => code,
            Err(e) => {
                log::warn(&format!("falha ao iniciar o motor: {e}"));
                restore_if_pointed();
                return 1;
            }
        };
        match next_step(
            code,
            STOP.load(Ordering::SeqCst),
            &mut failures,
            Instant::now(),
        ) {
            Step::Finish(code) => return code,
            Step::RestoreAndFinish(code) => {
                restore_if_pointed();
                return code;
            }
            Step::Restart => log::warn(&format!(
                "o motor terminou com o código {code}; reiniciando"
            )),
        }
    }
}

/// Runs `<exe> engine` hidden, inside `job` when there is one, and waits for it.
fn launch(exe: &Path, job: Option<HANDLE>) -> std::io::Result<i32> {
    let mut child = Command::new(exe)
        .arg("engine")
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(job) = job {
        // SAFETY: both handles are valid; the job outlives the child (it is closed with the supervisor).
        let assigned = unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())) };
        if let Err(e) = assigned {
            log::warn(&format!("job object do motor: {e}"));
        }
    }
    ENGINE_PID.store(child.id(), Ordering::SeqCst);
    let status = child.wait();
    ENGINE_PID.store(0, Ordering::SeqCst);
    Ok(status?.code().unwrap_or(-1))
}

/// A job object that kills its processes when the last handle closes, i.e. when the supervisor dies. A killed
/// supervisor then never leaves an orphan engine that still holds the headset in exclusive mode (the next
/// supervisor restores the defaults assuming no engine is alive).
fn kill_on_close_job() -> windows::core::Result<HANDLE> {
    let info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
        BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
            LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: unnamed job; `info` is a valid struct of the stated size; the handle is kept until the process exits.
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null())?;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if let Err(e) = set {
            let _ = CloseHandle(job);
            return Err(e);
        }
        Ok(job)
    }
}

fn restore_if_pointed() {
    if defaults::marker_present() {
        if let Err(e) = defaults::restore() {
            log::warn(&e);
        }
    }
}

/// Only one supervisor per user: a second one would undo the live engine's defaults at start.
fn single_instance() -> Option<HANDLE> {
    let name = HSTRING::from(format!(
        "Local\\Ressoa-{}-supervisor",
        security::user_sid().unwrap_or_default()
    ));
    // SAFETY: named mutex kept until the process exits; GetLastError is read right after the call.
    unsafe {
        let mutex = CreateMutexW(None, false, &name).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            return None;
        }
        Some(mutex)
    }
}

/// Stops the engine and waits for `supervise` to finish its cleanup; a stuck engine is killed.
fn shutdown() {
    STOP.store(true, Ordering::SeqCst);
    if !wait_done(STOP_GRACE, true) {
        kill_engine();
        wait_done(KILL_GRACE, false);
    }
}

/// Waits for `DONE`; with `signal` the stop event is raised every round, since a freshly spawned engine has not
/// created it yet.
fn wait_done(limit: Duration, signal: bool) -> bool {
    let end = Instant::now() + limit;
    while !DONE.load(Ordering::SeqCst) {
        if Instant::now() >= end {
            return false;
        }
        if signal {
            status::signal_stop();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

fn kill_engine() {
    let pid = ENGINE_PID.load(Ordering::SeqCst);
    if pid == 0 {
        return;
    }
    // SAFETY: open with terminate rights only, terminate, close.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
        }
    }
}

/// Ctrl+C, Ctrl+Break, console close, logoff and shutdown: all end in a clean stop.
unsafe extern "system" fn on_console_event(_kind: u32) -> BOOL {
    shutdown();
    BOOL(1)
}

/// Hidden top-level window that exists only to receive `WM_ENDSESSION` (message-only windows get no broadcasts).
fn message_loop() {
    // SAFETY: standard window class registration, window creation and message pump on this thread.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module.into(),
            lpszClassName: w!("RessoaSupervisor"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        let made = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            w!("Ressoa"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        );
        if made.is_err() {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ENDSESSION && wparam.0 != 0 {
        shutdown();
        return LRESULT(0);
    }
    // SAFETY: default handling of every other message with the arguments we were given.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_failure_inside_thirty_seconds_gives_up() {
        let t0 = Instant::now();
        let mut f = Failures::default();
        assert!(!f.record(t0));
        assert!(!f.record(t0 + Duration::from_secs(10)));
        assert!(f.record(t0 + Duration::from_secs(30)));
    }

    #[test]
    fn failures_older_than_the_window_do_not_count() {
        let t0 = Instant::now();
        let mut f = Failures::default();
        f.record(t0);
        f.record(t0 + Duration::from_secs(10));
        assert!(
            !f.record(t0 + Duration::from_secs(31)),
            "the first failure left the window"
        );
        assert!(
            !f.record(t0 + Duration::from_secs(45)),
            "10 s fell out too: only 31 s and 45 s remain"
        );
        assert!(f.record(t0 + Duration::from_secs(50)));
    }

    #[test]
    fn exit_codes_follow_the_supervisor_contract() {
        let now = Instant::now();
        let mut f = Failures::default();
        assert_eq!(next_step(0, false, &mut f, now), Step::Finish(0));
        for code in [3, 4, 5, 6] {
            assert_eq!(
                next_step(code, false, &mut f, now),
                Step::RestoreAndFinish(code)
            );
        }
        assert_eq!(
            next_step(7, false, &mut f, now),
            Step::Finish(7),
            "the other engine owns the defaults"
        );
        assert_eq!(next_step(1, false, &mut f, now), Step::Restart);
        assert_eq!(
            next_step(-1073740791, false, &mut f, now),
            Step::Restart,
            "abort() crash"
        );
        assert_eq!(
            next_step(2, false, &mut f, now),
            Step::RestoreAndFinish(2),
            "third failure in a row"
        );
    }

    #[test]
    fn a_requested_stop_never_restarts() {
        let mut f = Failures::default();
        assert_eq!(
            next_step(1, true, &mut f, Instant::now()),
            Step::RestoreAndFinish(0)
        );
        assert_eq!(
            next_step(0, true, &mut f, Instant::now()),
            Step::RestoreAndFinish(0)
        );
    }
}
