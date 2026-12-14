//! `latency <origem> <destino>`: clicks played on render endpoint `origem`; loopbacks of `origem` and `destino`
//! are captured together and click onsets compared by packet QPC timestamps. Measures the delay a mixer adds
//! between a virtual endpoint and the device (Sonar's APO path, P6 baseline).
use crate::sig::find;
use ressoa_win::devices::Flow;
use ressoa_win::stream::{Capture, Render};
use std::time::{Duration, Instant};

const RATE: f64 = 48_000.0;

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

pub fn run(src: &str, dst: &str) -> i32 {
    let (Some(a), Some(b)) = (find(Flow::Render, src), find(Flow::Render, dst)) else {
        eprintln!("endpoint não encontrado");
        return 2;
    };
    let caps: Result<Vec<Capture>, _> = [&a.id, &b.id]
        .iter()
        .map(|id| Capture::open_loopback(id, RATE as u32, 2, 500_000))
        .collect();
    let Ok(caps) = caps else {
        eprintln!("loopback recusado");
        return 2;
    };
    let player = clicks(a.id.clone(), 6.0);
    let data = collect(&caps, 6.5);
    let _ = player.join();
    let (oa, ob) = (onsets(&data[0]), onsets(&data[1]));
    let mut d: Vec<f64> = oa
        .iter()
        .filter_map(|&t| {
            ob.iter()
                .find(|&&u| u >= t - 0.002 && u - t < 0.3)
                .map(|&u| (u - t) * 1e3)
        })
        .collect();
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
        "{} -> {}: {} pares, atraso p50 {:.1} ms, p99 {:.1} ms, máx {:.1} ms",
        a.name,
        b.name,
        d.len(),
        p(0.5),
        p(0.99),
        p(1.0)
    );
    0
}
