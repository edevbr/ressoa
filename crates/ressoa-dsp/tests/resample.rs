//! `resample`: SINAD >= 90 dB para senos até 16 kHz com razão 1,0005 e contagem consumida/produzida coerente.

mod common;

use common::{sinad_db, sine, FS};
use ressoa_dsp::Resampler;

const OUT_BLOCK_FRAMES: usize = 512;
const IN_BLOCK_FRAMES: usize = 480;

/// Reamostra `input` inteiro em blocos de 480 quadros com `ratio_of(chamada)`. Devolve a saída, o total
/// consumido (quadros) e a soma de `ratio * produzidos` (posição final na entrada).
fn run(
    input: &[f32],
    channels: usize,
    mut ratio_of: impl FnMut(usize) -> f64,
) -> (Vec<f32>, usize, f64) {
    let mut r = Resampler::new(channels);
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; OUT_BLOCK_FRAMES * channels];
    let (mut rest, mut consumed, mut position, mut call) = (input, 0usize, 0.0f64, 0usize);
    while !rest.is_empty() {
        let take = rest.len().min(IN_BLOCK_FRAMES * channels);
        let ratio = ratio_of(call);
        let (c, p) = r.process(&rest[..take], ratio, &mut buf);
        out.extend_from_slice(&buf[..p * channels]);
        rest = &rest[c * channels..];
        consumed += c;
        position += ratio * p as f64;
        call += 1;
        if c == 0 && p == 0 {
            break;
        }
    }
    (out, consumed, position)
}

fn assert_sinad(f: f64, ratio: f64, min_db: f64) {
    let input = sine(f, 0.5, FS, 96_000);
    let (out, _, _) = run(&input, 1, |_| ratio);
    // a saída `m` é a entrada no instante `m * ratio`: frequência em ciclos por amostra de saída
    let cycles = f * ratio / FS;
    let steady = &out[4000..out.len() - 100];
    let sinad = sinad_db(steady, cycles);
    eprintln!("f = {f:>7.0} Hz, ratio {ratio}: SINAD {sinad:.1} dB");
    assert!(
        sinad >= min_db,
        "f = {f} Hz, ratio {ratio}: SINAD {sinad:.1} dB"
    );
}

#[test]
fn sinad_up_to_16_khz_with_ratio_1_0005() {
    for f in [
        100.0, 1000.0, 5000.0, 10_000.0, 14_000.0, 15_000.0, 16_000.0,
    ] {
        assert_sinad(f, 1.0005, 90.0);
    }
}

#[test]
fn sinad_with_the_opposite_ratio_and_a_small_one() {
    for f in [440.0, 8000.0, 16_000.0] {
        assert_sinad(f, 0.9995, 90.0);
    }
    assert_sinad(12_345.0, 1.00002, 90.0);
}

#[test]
fn channels_are_independent() {
    let n = 96_000;
    let left = sine(1000.0, 0.5, FS, n);
    let right = sine(16_000.0, 0.25, FS, n);
    let input: Vec<f32> = left
        .iter()
        .zip(&right)
        .flat_map(|(&l, &r)| [l, r])
        .collect();
    let ratio = 1.0005;
    let (out, _, _) = run(&input, 2, |_| ratio);
    let l: Vec<f32> = out.iter().copied().step_by(2).collect();
    let r: Vec<f32> = out.iter().copied().skip(1).step_by(2).collect();
    assert!(sinad_db(&l[4000..l.len() - 100], 1000.0 * ratio / FS) >= 90.0);
    assert!(sinad_db(&r[4000..r.len() - 100], 16_000.0 * ratio / FS) >= 90.0);
}

#[test]
fn consumed_and_produced_counts_are_coherent() {
    let input = sine(1000.0, 0.5, FS, 48_000);
    for ratio in [1.0, 1.0005, 0.9995, 1.002, 0.998] {
        let (out, consumed, position) = run(&input, 1, |_| ratio);
        let produced = out.len() as f64;
        // posição de leitura = produzidos * ratio; o consumo fica 16 quadros à frente dela (os taps
        // futuros do sinc), então a posição menos o consumido fica em [-16, -15)
        let lag = position - consumed as f64;
        assert!(
            (-16.001..-14.999).contains(&lag),
            "ratio {ratio}: defasagem {lag}"
        );
        assert!((position - produced * ratio).abs() < 1e-6);
        assert!(consumed <= input.len());
        // o que sobra sem consumir é a janela de espera, poucas dezenas de quadros
        assert!(
            input.len() - consumed < 40,
            "ratio {ratio}: sobra {}",
            input.len() - consumed
        );
    }
}

#[test]
fn ratio_may_change_on_every_call() {
    let input = sine(2000.0, 0.5, FS, 96_000);
    let mut rng = common::Rng(0x1234_5678_9abc_def1);
    let (out, consumed, position) = run(&input, 1, |_| 1.0 + (rng.next_f64() - 0.5) * 0.004);
    assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 0.51));
    let lag = position - consumed as f64;
    assert!((-16.001..-14.999).contains(&lag), "defasagem {lag}");
}

#[test]
fn small_output_buffers_make_progress_without_losing_input() {
    let input = sine(500.0, 0.5, FS, 4800);
    let mut r = Resampler::new(1);
    let mut out = Vec::new();
    let mut tiny = [0.0f32; 7];
    let mut rest: &[f32] = &input;
    for _ in 0..10_000 {
        let (c, p) = r.process(rest, 1.0003, &mut tiny);
        out.extend_from_slice(&tiny[..p]);
        rest = &rest[c..];
        if c == 0 && p == 0 {
            break;
        }
    }
    assert!(rest.len() < 40, "sobrou {}", rest.len());
    let sinad = sinad_db(&out[200..out.len() - 50], 500.0 * 1.0003 / FS);
    assert!(sinad >= 90.0, "{sinad}");
}
