//! `latency <origem> <destino> [segundos]`: clicks played on render endpoint `origem`; the loopback of `origem` and the loopback
//! of `destino` (or, for the virtual microphone, its capture stream) are read together and click onsets compared by
//! packet QPC timestamps. Measures the delay a mixer adds between a virtual endpoint and the device (P6 baseline), or
//! the segment of the microphone cable.
//! `hold <quadros> <segundos> <endpoint>...`: asks the engine of each endpoint for a short period and keeps it.
use crate::sig::{find, open_dst};
use ressoa_win::devices::Flow;
use ressoa_win::stream::{Capture, KeepAlive, Render};
use std::time::{Duration, Instant};

const RATE: f64 = 48_000.0;
/// A destination click belongs to a source click when it follows within this many seconds: half the 250 ms between
/// clicks. A click lost at the destination must not be paired with the next one (that reads as 250 ms of delay).
const PAIR_WINDOW: f64 = 0.125;

/// Clicks (2 ms bursts of 1 kHz) every 250 ms for `secs` on endpoint `id`.
fn clicks(id: String, secs: f64) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = ressoa_win::com::init_mta();
        let Ok(r) = Render::open_shared(&id, false, 200_000) else {
            return;
        };
        let ch = r.format.channels as usize;
        let mut buf = vec![0f32; r.buffer_frames as usize * ch];
        let (mut n, total) = (0u64, (secs * RATE) as u64);
        let _ = r.start();
        while n < total && r.wait(1000) {
            let frames = r.writable().unwrap_or(0) as usize;
            for f in buf[..frames * ch].chunks_exact_mut(ch) {
                let k = n % 12_000;
                let s = if k < 96 {
                    0.5 * (std::f64::consts::TAU * 1000.0 * k as f64 / RATE).sin()
                } else {
                    0.0
                };
                f.fill(s as f32);
                n += 1;
            }
            let _ = r.write(&buf[..frames * ch], frames as u32);
        }
    })
}

/// (time in seconds from QPC, sample) of channel 0.
fn collect(caps: &[Capture], secs: f64) -> Vec<Vec<(f64, f32)>> {
    let mut out = vec![Vec::new(); caps.len()];
    let mut buf = vec![0f32; 4096 * 2];
    for c in caps {
        let _ = c.start();
    }
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < secs {
        for (c, o) in caps.iter().zip(out.iter_mut()) {
            while let Ok(Some(p)) = c.read(&mut buf) {
                let base = p.qpc as f64 * 1e-7;
                o.extend((0..p.frames as usize).map(|i| (base + i as f64 / RATE, buf[i * 2])));
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    out
}

/// Onset times: first sample above 30 % of the stream peak after at least 100 ms below it.
fn onsets(s: &[(f64, f32)]) -> Vec<f64> {
    let peak = s.iter().map(|x| x.1.abs()).fold(0.0, f32::max);
    let th = peak * 0.3;
    let mut last = f64::NEG_INFINITY;
    let mut v = Vec::new();
    for &(t, x) in s {
        if x.abs() > th && peak > 1e-4 {
            if t - last > 0.1 {
                v.push(t);
            }
            last = t;
        }
    }
    v
}

pub fn run(src: &str, dst: &str, secs: f64) -> i32 {
    let (Some(a), Some((b_name, dst_cap))) = (find(Flow::Render, src), open_dst(dst, RATE as u32))
    else {
        eprintln!("endpoint não encontrado ou fluxo recusado");
        return 2;
    };
    let Ok(src_cap) = Capture::open_loopback(&a.id, RATE as u32, 2, 500_000) else {
        eprintln!("loopback recusado");
        return 2;
    };
    let caps = [src_cap, dst_cap];
    let player = clicks(a.id.clone(), secs);
    let data = collect(&caps, secs + 0.5);
    let _ = player.join();
    let (oa, ob) = (onsets(&data[0]), onsets(&data[1]));
    let mut d: Vec<f64> = oa
        .iter()
        .filter_map(|&t| {
            ob.iter()
                .find(|&&u| u >= t - 0.002 && u - t < PAIR_WINDOW)
                .map(|&u| (u - t) * 1e3)
        })
        .collect();
    let unpaired = oa.len() - d.len();
    d.sort_by(|x, y| x.total_cmp(y));
    if d.is_empty() {
        println!(
            "{} cliques na origem, {} no destino: nenhum par",
            oa.len(),
            ob.len()
        );
        return 1;
    }
    let p = |q: f64| d[((d.len() - 1) as f64 * q) as usize];
    println!(
        "{} -> {}: {} pares ({unpaired} cliques sem par), atraso p50 {:.1} ms, p99 {:.1} ms, máx {:.1} ms",
        a.name,
        b_name,
        d.len(),
        p(0.5),
        p(0.99),
        p(1.0)
    );
    0
}

/// Ask the shared engine of each endpoint for a period of `frames` and keep the streams for `secs`. The first
/// stream of an endpoint sets its engine period, so run this before the engine (whose own silent streams then
/// follow it): that is how the short period is tried without the engine knowing how to ask for it.
pub fn hold(frames: &str, secs: &str, endpoints: &[&str]) -> i32 {
    let frames: u32 = frames.parse().unwrap_or(128);
    let secs: f64 = secs.parse().unwrap_or(60.0);
    let mut keep = Vec::new();
    for needle in endpoints.iter().filter(|e| !e.is_empty()) {
        let Some(e) = find(Flow::Render, needle).or_else(|| find(Flow::Capture, needle)) else {
            eprintln!("endpoint '{needle}' não encontrado");
            return 2;
        };
        match KeepAlive::open_period(&e.id, frames) {
            Ok(k) => keep.push(k),
            Err(err) => {
                eprintln!("{}: {err}", e.name);
                return 1;
            }
        }
        println!("{}: período de {frames} quadros pedido", e.name);
    }
    std::thread::sleep(Duration::from_secs_f64(secs));
    0
}
