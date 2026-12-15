//! `continuity <origem> <destino> <segundos>`: a steady 997 Hz sine is played on render endpoint `origem` and
//! the loopback of `destino` is checked sample by sample with the sine recurrence
//! `x[n] - 2cos(w) x[n-1] + x[n-2] = 0`; a click, gap or repeated block leaves a residual far above the
//! resampler's error. Reports glitches per minute (CA continuity).
use crate::sig::{find, open_dst, tone};
use ressoa_win::devices::Flow;
use ressoa_win::stream::Capture;
use std::f64::consts::PI;
use std::time::{Duration, Instant};

const HZ: f64 = 997.0;
const RATE: f64 = 48_000.0;
/// Residual threshold relative to the sine amplitude (0.25): 1 % of it.
const THRESHOLD: f64 = 0.0025;

/// Glitch counter over a stream of samples; consecutive bad samples within 10 ms count once.
struct Checker {
    c: f64,
    x1: f64,
    x2: f64,
    n: u64,
    last_bad: Option<u64>,
    glitches: u32,
    /// Packets Windows itself flagged as discontinuous (the capture buffer overflowed: the reader stalled).
    discontinuities: u32,
    worst: f64,
}

impl Checker {
    fn feed(&mut self, x: f64) {
        let r = (x - self.c * self.x1 + self.x2).abs();
        if self.n >= 2 && self.x1.abs() + self.x2.abs() > 0.0 && r > THRESHOLD {
            if self.last_bad.is_none_or(|b| self.n - b > 480) {
                self.glitches += 1;
            }
            self.last_bad = Some(self.n);
            self.worst = self.worst.max(r);
        }
        self.x2 = self.x1;
        self.x1 = x;
        self.n += 1;
    }
}

impl Checker {
    fn new() -> Checker {
        Checker {
            c: 2.0 * (2.0 * PI * HZ / RATE).cos(),
            x1: 0.0,
            x2: 0.0,
            n: 0,
            last_bad: None,
            glitches: 0,
            discontinuities: 0,
            worst: 0.0,
        }
    }

    fn report(&self, label: &str) {
        let minutes = self.n as f64 / RATE / 60.0;
        println!(
            "{label}: {minutes:.1} min, {} falhas ({:.2}/min), {} pacotes com descontinuidade do Windows, pior resíduo {:.4}",
            self.glitches,
            self.glitches as f64 / minutes.max(1e-9),
            self.discontinuities,
            self.worst
        );
    }
}

/// Checks the source loopback too, so a glitch of the test player itself is not blamed on the mixer.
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
    let player = tone(a.id.clone(), secs + 3.0, HZ, None);
    std::thread::sleep(Duration::from_millis(1500));
    let mut cks = [Checker::new(), Checker::new()];
    let mut buf = vec![0f32; 4096 * 2];
    for c in &caps {
        let _ = c.start();
    }
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < secs {
        for (cap, ck) in caps.iter().zip(cks.iter_mut()) {
            while let Ok(Some(p)) = cap.read(&mut buf) {
                ck.discontinuities += u32::from(p.discontinuity);
                buf[..p.frames as usize * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .for_each(|f| ck.feed(f[0] as f64));
            }
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    let _ = player.join();
    cks[0].report(&format!("origem {}", a.name));
    cks[1].report(&format!("destino {b_name}"));
    i32::from(cks[1].glitches > cks[0].glitches)
}
