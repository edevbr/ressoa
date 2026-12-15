//! Engine status shared memory (`Local\Ressoa-<SID>-status`) and stop event (`Local\Ressoa-<SID>-stop`).
//! The engine creates both with a user-only DACL; the UI and the CLI open them read-only / signal-only.
use crate::security::{user_sid, UserOnly};
use std::sync::atomic::{AtomicU16, AtomicU32, Ordering};
use windows::core::HSTRING;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ,
    FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
};

pub const MAGIC: u32 = 0x5253_534F;
pub const VERSION: u32 = 1;
const SIZE: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum State {
    Stopped = 0,
    Starting = 1,
    Running = 2,
    Reconfiguring = 3,
    Degraded = 4,
    Stopping = 5,
}

pub mod flags {
    pub const OUTPUT_EXCLUSIVE: u32 = 1;
    pub const MIC_ACTIVE: u32 = 2;
    pub const MIC_EXCLUSIVE: u32 = 4;
    /// The Ressoa driver has no endpoints: the engine is degraded until the driver is installed.
    pub const DRIVER_MISSING: u32 = 8;
}

/// Shared layout. Counters only grow; text fields are UTF-16, NUL-terminated, stored as atomics so the
/// control thread can rewrite them while audio threads and readers hold `&Status`.
#[repr(C)]
pub struct Status {
    pub magic: u32,
    pub version: u32,
    pub pid: u32,
    pub state: AtomicU32,
    pub flags: AtomicU32,
    pub underrun: AtomicU32,
    pub overrun: AtomicU32,
    pub discontinuity: AtomicU32,
    pub late: AtomicU32,
    pub nonfinite: AtomicU32,
    pub mic_underrun: AtomicU32,
    pub mic_overrun: AtomicU32,
    pub mic_late: AtomicU32,
    pub latency_us: AtomicU32,
    pub output_name: [AtomicU16; 128],
    pub message: [AtomicU16; 256],
}

const _: () = assert!(std::mem::size_of::<Status>() <= SIZE);

fn name(kind: &str) -> crate::Result<HSTRING> {
    Ok(HSTRING::from(format!(
        "Local\\Ressoa-{}-{kind}",
        user_sid()?
    )))
}

/// Text of a status field (a torn read while the engine rewrites it is harmless: it is redrawn next poll).
pub fn read_text(field: &[AtomicU16]) -> String {
    let units: Vec<u16> = field
        .iter()
        .map(|c| c.load(Ordering::Relaxed))
        .take_while(|&c| c != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

fn write_text(field: &[AtomicU16], text: &str) {
    let mut i = 0;
    for c in text.encode_utf16().take(field.len() - 1) {
        field[i].store(c, Ordering::Relaxed);
        i += 1;
    }
    field[i].store(0, Ordering::Relaxed);
}

/// Engine side: owns the mapping and the stop event.
pub struct StatusWriter {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    pub stop_event: HANDLE,
}

// SAFETY: after `create`, the shared view is accessed only through atomics.
unsafe impl Send for StatusWriter {}
unsafe impl Sync for StatusWriter {}

/// Outcome of creating the engine objects.
pub enum Created {
    Ok(StatusWriter),
    AlreadyRunning,
}

impl StatusWriter {
    pub fn create() -> crate::Result<Created> {
        let sa = UserOnly::new()?;
        // SAFETY: anonymous (pagefile-backed) named mapping with a user-only DACL.
        let map = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                Some(&sa.attrs),
                PAGE_READWRITE,
                0,
                SIZE as u32,
                &name("status")?,
            )?
        };
        // SAFETY: GetLastError right after the create call.
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // SAFETY: closing our handle to the existing mapping.
            unsafe { CloseHandle(map)? };
            return Ok(Created::AlreadyRunning);
        }
        // SAFETY: mapping the whole object read-write.
        let view = unsafe { MapViewOfFile(map, FILE_MAP_WRITE | FILE_MAP_READ, 0, 0, SIZE) };
        if view.Value.is_null() {
            let e = windows::core::Error::from_thread();
            // SAFETY: closing our handle to the mapping we just created.
            unsafe { CloseHandle(map)? };
            return Err(e);
        }
        // SAFETY: event with the same DACL; manual reset so every waiter sees it.
        let stop_event = unsafe { CreateEventW(Some(&sa.attrs), true, false, &name("stop")?)? };
        let w = StatusWriter {
            map,
            view,
            stop_event,
        };
        let p = w.raw();
        // SAFETY: nobody else has the view yet (we just created the mapping).
        unsafe {
            (*p).magic = MAGIC;
            (*p).version = VERSION;
            (*p).pid = std::process::id();
        }
        Ok(Created::Ok(w))
    }

    pub fn status(&self) -> &Status {
        // SAFETY: view is SIZE bytes, page-aligned and zero-initialized by the OS; Status fits (const assert).
        unsafe { &*(self.view.Value as *const Status) }
    }

    fn raw(&self) -> *mut Status {
        self.view.Value as *mut Status
    }

    pub fn set_state(&self, s: State) {
        self.status().state.store(s as u32, Ordering::Release);
    }

    pub fn set_flag(&self, flag: u32, on: bool) {
        let f = &self.status().flags;
        if on {
            f.fetch_or(flag, Ordering::AcqRel);
        } else {
            f.fetch_and(!flag, Ordering::AcqRel);
        }
    }

    pub fn set_output_name(&self, text: &str) {
        write_text(&self.status().output_name, text);
    }

    pub fn set_message(&self, text: &str) {
        write_text(&self.status().message, text);
    }

    /// Wait up to `ms` for the stop event; true when a stop was requested.
    pub fn wait_stop(&self, ms: u32) -> bool {
        // SAFETY: our own event handle, valid for the writer's lifetime.
        unsafe { WaitForSingleObject(self.stop_event, ms) == WAIT_OBJECT_0 }
    }
}

/// Add `n` to a status counter (relaxed; readers only display it).
pub fn bump(counter: &AtomicU32, n: u32) {
    if n > 0 {
        counter.fetch_add(n, Ordering::Relaxed);
    }
}

impl Drop for StatusWriter {
    fn drop(&mut self) {
        self.set_state(State::Stopped);
        // SAFETY: releasing our own view and handles.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.map);
            let _ = CloseHandle(self.stop_event);
        }
    }
}

/// UI / CLI side: read-only view; `None` when no engine is running.
pub struct StatusReader {
    map: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl StatusReader {
    pub fn open() -> Option<StatusReader> {
        let n = name("status").ok()?;
        // SAFETY: opening an existing named mapping read-only.
        let map = unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, &n).ok()? };
        // SAFETY: read-only view of the whole object.
        let view = unsafe { MapViewOfFile(map, FILE_MAP_READ, 0, 0, SIZE) };
        if view.Value.is_null() {
            // SAFETY: closing our handle.
            unsafe {
                let _ = CloseHandle(map);
            }
            return None;
        }
        let r = StatusReader { map, view };
        (r.status().magic == MAGIC && r.status().version == VERSION).then_some(r)
    }

    pub fn status(&self) -> &Status {
        // SAFETY: see StatusWriter::status; read-only access through atomics and text copies.
        unsafe { &*(self.view.Value as *const Status) }
    }
}

impl Drop for StatusReader {
    fn drop(&mut self) {
        // SAFETY: releasing our own view and handle.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.map);
        }
    }
}

/// Ask a running engine to stop. Returns false when none is running.
pub fn signal_stop() -> bool {
    let Ok(n) = name("stop") else { return false };
    // SAFETY: open with modify rights only, signal, close.
    unsafe {
        match OpenEventW(EVENT_MODIFY_STATE, false, &n) {
            Ok(h) => {
                let ok = SetEvent(h).is_ok();
                let _ = CloseHandle(h);
                ok
            }
            Err(_) => false,
        }
    }
}
