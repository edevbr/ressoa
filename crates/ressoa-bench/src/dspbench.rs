//! `dspbench`: CPU cost of each DSP block on 10 s of 48 kHz stereo, in milliseconds of CPU per second of
//! audio (1 ms/s = 0.1 % of a core), processed in 480-frame periods like the engine.
use ressoa_dsp::chain::Chain;
use ressoa_dsp::limiter::{barrier, Limiter};
use ressoa_dsp::resample::Resampler;
use ressoa_dsp::{Band, Kind};
use std::time::Instant;

const FS: f64 = 48_000.0;
const N: usize = 480;
const PERIODS: usize = 1000;

fn report(label: &str, t: Instant) {
    println!(
        "{label:<28} {:7.2} ms/s",
        t.elapsed().as_secs_f64() * 1e3 / (PERIODS as f64 * N as f64 / FS)
    );
}

fn signal() -> Vec<f32> {
    (0..N * 2)
        .map(|i| ((i as f32) * 0.01).sin() * 0.25)
        .collect()
}

pub fn run() -> i32 {
    let input = signal();
    let mut buf = vec![0f32; N * 2];
    let bands: Vec<Band> = (0..10)
        .map(|i| Band {
            kind: Kind::Peaking,
            f0: 31.0 * 2f64.powi(i),
            gain_db: 3.0,
            q: 0.707,
        })
        .collect();
    let mut chain = Chain::new(2, FS, &bands, 0.0);
    let t = Instant::now();
    for _ in 0..PERIODS {
        buf.copy_from_slice(&input);
        chain.process(&mut buf);
    }
    report("EQ 10 bandas (estéreo)", t);

    let mut rs = Resampler::new(2);
    let fifo: Vec<f32> = (0..N * 4)
        .map(|i| ((i as f32) * 0.01).sin() * 0.25)
        .collect();
    let t = Instant::now();
    for _ in 0..PERIODS {
        let _ = rs.process(&fifo, 1.000_05, &mut buf);
    }
    report("reamostrador (estéreo)", t);

    let mut lim = Limiter::new(FS, 2);
    let t = Instant::now();
    for _ in 0..PERIODS {
        buf.copy_from_slice(&input);
        lim.process(&mut buf);
        barrier(&mut buf);
    }
    report("limitador + barreira", t);
    0
}
