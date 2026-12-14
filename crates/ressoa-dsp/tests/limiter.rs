//! `limiter`: seno de 100 Hz 20 dB acima do teto sai sem passar do teto e com THD+N <= -45 dB depois de
//! assentar.

mod common;

use common::{sinad_db, sine, FS};
use ressoa_dsp::{barrier, Limiter};

const CEILING_DB: f64 = -0.3;

fn ceiling() -> f64 {
    10f64.powf(CEILING_DB / 20.0)
}

fn run(limiter: &mut Limiter, input: &[f32], channels: usize) -> Vec<f32> {
    let mut out = input.to_vec();
    for block in out.chunks_mut(480 * channels) {
        limiter.process(block);
    }
    out
}

#[test]
fn sine_20_db_over_the_ceiling() {
    let amp = ceiling() * 10.0;
    let input = sine(100.0, amp, FS, 2 * 48_000);
    let mut l = Limiter::new(FS, 1);
    let out = run(&mut l, &input, 1);
    let peak = out.iter().fold(0.0f64, |m, &v| m.max(f64::from(v).abs()));
    assert!(peak <= ceiling(), "pico {peak} > teto {}", ceiling());
    // assentou: 50 ciclos inteiros de 100 Hz (24000 amostras) depois de 1 s
    let settled = &out[48_000..72_000];
    let thdn = -sinad_db(settled, 100.0 / FS);
    eprintln!("THD+N {thdn:.1} dB, pico {peak:.6} (teto {:.6})", ceiling());
    assert!(thdn <= -45.0, "THD+N {thdn:.1} dB");
    // e a saída ainda carrega o sinal: amplitude perto do teto
    assert!(peak > ceiling() * 0.99);
}

#[test]
fn never_exceeds_the_ceiling_on_hard_material() {
    let mut l = Limiter::new(FS, 2);
    let mut rng = common::Rng(99);
    let input: Vec<f32> = (0..2 * 48_000)
        .map(|k| {
            let burst = (k / 2 / 4800) % 3 == 0;
            let noise = (rng.next_f64() * 2.0 - 1.0) as f32;
            if burst {
                noise * 12.0
            } else {
                noise * 0.2
            }
        })
        .collect();
    let out = run(&mut l, &input, 2);
    assert!(out.iter().all(|&v| f64::from(v.abs()) <= ceiling()));
}

#[test]
fn below_the_ceiling_the_signal_is_untouched_apart_from_the_delay() {
    let mut l = Limiter::new(FS, 2);
    let latency = l.latency_frames();
    let input = sine(1000.0, 0.5, FS, 2 * 4800);
    let out = run(&mut l, &input, 2);
    assert_eq!(&out[2 * latency..], &input[..input.len() - 2 * latency]);
}

#[test]
fn release_recovers_to_unity_after_a_burst() {
    let mut l = Limiter::new(FS, 1);
    let mut input = vec![0.0f32; 48_000 * 2];
    for (k, v) in sine(200.0, 6.0, FS, 4800).iter().enumerate() {
        input[k] = *v;
    }
    for v in &mut input[4800..] {
        *v = 0.25;
    }
    let out = run(&mut l, &input, 1);
    let tail = out[out.len() - 1000..].iter().map(|&v| f64::from(v));
    assert!(
        tail.clone().all(|v| (v - 0.25).abs() < 1e-3),
        "o ganho não voltou a 1"
    );
}

#[test]
fn barrier_is_the_last_line() {
    let mut buf = [0.5f32, f32::NAN, 3.0, -3.0, f32::INFINITY];
    assert_eq!(barrier(&mut buf), 2);
    assert_eq!(buf, [0.5, 0.0, 1.0, -1.0, 0.0]);
}
