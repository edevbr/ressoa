//! Test signals: a tone player on its own thread and a Goertzel level meter over a capture stream.
use ressoa_win::devices::{list, Endpoint, Flow};
use ressoa_win::stream::{Capture, Format, Render};
use std::f64::consts::PI;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const AMP: f64 = 0.25;

/// Active endpoint whose name contains `needle` (case-insensitive).
pub fn find(flow: Flow, needle: &str) -> Option<Endpoint> {
    let n = needle.to_lowercase();
    list(flow)
        .ok()?
        .into_iter()
        .find(|e| e.name.to_lowercase().contains(&n) || e.id == needle)
}

/// The stream `latency` and `continuity` listen to at the destination: the loopback of the render endpoint `needle`
/// (name or id) or, when there is none, the input of the capture endpoint (the virtual microphone, fed by the
/// cable). Returns the endpoint name too.
pub fn open_dst(needle: &str, rate: u32) -> Option<(String, Capture)> {
    if let Some(e) = find(Flow::Render, needle) {
        return Capture::open_loopback(&e.id, rate, 2, 500_000)
            .ok()
            .map(|c| (e.name, c));
    }
    let e = find(Flow::Capture, needle)?;
    Capture::open_input(&e.id, rate, 2, 500_000, false)
        .ok()
        .map(|c| (e.name, c))
}

fn fill_sine(buf: &mut [f32], channels: usize, hz: f64, rate: f64, n: &mut u64) {
    for frame in buf.chunks_exact_mut(channels) {
        let s = ((2.0 * PI * hz * *n as f64 / rate).sin() * AMP) as f32;
        *n += 1;
        frame.fill(s);
    }
}

/// Feed `r` with a sine for `secs` (blocking).
pub fn play_on(r: &Render, secs: f64, hz: f64) {
    let ch = r.format.channels as usize;
    let rate = r.format.rate as f64;
    let mut buf = vec![0f32; r.buffer_frames as usize * ch];
    let mut n = 0u64;
    let total = (secs * rate) as u64;
    let _ = r.start();
    while n < total {
        let frames = r.writable().unwrap_or(0) as usize;
        if frames > 0 {
            fill_sine(&mut buf[..frames * ch], ch, hz, rate, &mut n);
            if r.write(&buf[..frames * ch], frames as u32).is_err() {
                break;
            }
        }
        if !r.wait(1000) {
            break;
        }
    }
}

/// Play a sine on render endpoint `id` (shared, or exclusive in `format`) on a new thread.
pub fn tone(
    id: String,
    secs: f64,
    hz: f64,
    exclusive: Option<Format>,
) -> JoinHandle<Result<(), String>> {
    std::thread::spawn(move || {
        ressoa_win::com::init_mta().map_err(|e| e.to_string())?;
        let r = match exclusive {
            Some(f) => Render::open_exclusive(&id, f, 100_000),
            None => Render::open_shared(&id, false, 200_000),
        }
        .map_err(|e| e.to_string())?;
        play_on(&r, secs, hz);
        Ok(())
    })
}

pub fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// Level (dBFS of a full-scale sine) of the `hz` component of `x`. Hann-windowed so a loud tone a few hundred
/// hertz away does not leak into the measured bin (unwindowed leakage is about -63 dB at 300 Hz over 1.5 s).
pub fn tone_db(x: &[f32], hz: f64, rate: f64) -> f64 {
    let coeff = 2.0 * (2.0 * PI * hz / rate).cos();
    let n = x.len().max(2);
    let (mut s1, mut s2) = (0f64, 0f64);
    for (i, &v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / (n - 1) as f64).cos();
        let s = v as f64 * w + coeff * s1 - s2;
        s2 = s1;
        s1 = s;
    }
    let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
    // Hann coherent gain is 0.5.
    db(2.0 * power.max(0.0).sqrt() / (0.5 * n as f64))
}

/// RMS of `x` in dBFS of a full-scale sine.
pub fn rms_db(x: &[f32]) -> f64 {
    let sum: f64 = x.iter().map(|&v| v as f64 * v as f64).sum();
    db((sum / x.len().max(1) as f64).sqrt() * 2f64.sqrt())
}

/// Channel 0 of `cap` over `secs`.
pub fn record(cap: &Capture, secs: f64) -> Vec<f32> {
    let ch = cap.format.channels as usize;
    let mut buf = vec![0f32; 48_000 * ch];
    let mut out = Vec::with_capacity((secs * cap.format.rate as f64) as usize);
    let _ = cap.start();
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < secs {
        while let Ok(Some(p)) = cap.read(&mut buf) {
            out.extend(buf[..p.frames as usize * ch].iter().step_by(ch));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    out
}

/// Tone level at `hz` and RMS of channel 0 over `secs`.
pub fn level(cap: &Capture, secs: f64, hz: f64) -> (f64, f64) {
    let x = record(cap, secs);
    (tone_db(&x, hz, cap.format.rate as f64), rms_db(&x))
}
