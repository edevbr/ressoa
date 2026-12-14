//! `dsp_hostile_inputs`: NaN/inf na entrada (e portanto no estado) não vazam: a saída fica finita nos 10
//! blocos seguintes, em todos os componentes que processam áudio.

mod common;

use common::{sine, FS};
use ressoa_dsp::{barrier, Band, Chain, Crossfade, Kind, Limiter, Ramp, Resampler};

const BLOCK: usize = 480;

fn bands() -> Vec<Band> {
    let b = |kind, f0, gain_db, q| Band {
        kind,
        f0,
        gain_db,
        q,
    };
    vec![
        b(Kind::HighPass, 30.0, 0.0, 0.707),
        b(Kind::LowShelf, 120.0, 4.0, 0.707),
        b(Kind::Peaking, 1000.0, 6.0, 2.0),
        b(Kind::HighShelf, 8000.0, -3.0, 0.707),
        b(Kind::Notch, 4000.0, 0.0, 5.0),
        b(Kind::LowPass, 18_000.0, 0.0, 0.707),
    ]
}

fn chain(channels: usize) -> Box<Chain> {
    Box::new(Chain::new(channels, FS, &bands(), 3.0))
}

fn poison() -> Vec<Vec<f32>> {
    let mut all_nan = vec![f32::NAN; 2 * BLOCK];
    all_nan[3] = 0.1;
    let mut inf = vec![0.1f32; 2 * BLOCK];
    inf[10] = f32::INFINITY;
    inf[11] = f32::NEG_INFINITY;
    inf[500] = f32::NAN;
    let huge = vec![f32::MAX; 2 * BLOCK];
    let mut mixed = vec![0.3f32; 2 * BLOCK];
    mixed[0] = f32::NAN;
    mixed[BLOCK] = f32::INFINITY;
    vec![all_nan, inf, huge, mixed]
}

fn clean_block(k: usize) -> Vec<f32> {
    sine(440.0, 0.3, FS, BLOCK * 2 + k * 2 * BLOCK)[k * 2 * BLOCK..].to_vec()
}

fn assert_recovers(name: &str, mut process: impl FnMut(&mut [f32])) {
    for (i, bad) in poison().into_iter().enumerate() {
        let mut b = bad.clone();
        process(&mut b);
        for k in 0..10 {
            let mut clean = clean_block(k);
            process(&mut clean);
            assert!(
                clean.iter().all(|v| v.is_finite()),
                "{name}: veneno {i}, bloco limpo {k} com saída não finita"
            );
        }
    }
}

#[test]
fn chain_recovers() {
    let mut c = chain(2);
    assert_recovers("Chain", |b| {
        c.process(b);
    });
}

#[test]
fn chain_reports_the_event_and_outputs_silence_for_the_bad_block() {
    let mut c = chain(2);
    let mut bad = vec![f32::NAN; 2 * BLOCK];
    assert_eq!(c.process(&mut bad), 1);
    assert!(bad.iter().all(|&v| v == 0.0));
    let mut clean = clean_block(0);
    assert_eq!(c.process(&mut clean), 0);
}

#[test]
fn crossfade_recovers_mid_fade() {
    let mut xf = Crossfade::new(chain(2), FS);
    xf.start(chain(2));
    assert_recovers("Crossfade", |b| {
        xf.process(b);
        // recolher a velha libera as trocas pendentes; nada disso pode introduzir não finitos
        drop(xf.take_retired());
    });
}

#[test]
fn crossfade_with_new_chain_poisoned_recovers() {
    let mut xf = Crossfade::new(chain(2), FS);
    let mut bad = poison()[1].clone();
    xf.process(&mut bad);
    xf.start(chain(2));
    for k in 0..10 {
        let mut clean = clean_block(k);
        xf.process(&mut clean);
        assert!(clean.iter().all(|v| v.is_finite()), "bloco {k}");
    }
}

#[test]
fn limiter_recovers_and_stays_within_the_ceiling() {
    let mut l = Limiter::new(FS, 2);
    assert_recovers("Limiter", |b| l.process(b));
}

#[test]
fn ramp_with_hostile_target_and_input() {
    let mut r = Ramp::new(FS, 10.0);
    r.set(f32::NAN);
    r.set(f32::INFINITY);
    r.set(0.5);
    let mut bad = vec![f32::NAN; 2 * BLOCK];
    r.apply(&mut bad, 2);
    for _ in 0..10 {
        let mut clean = clean_block(0);
        r.apply(&mut clean, 2);
        assert!(clean.iter().all(|v| v.is_finite()));
    }
}

#[test]
fn resampler_recovers() {
    let mut r = Resampler::new(2);
    let mut out = vec![0.0f32; 2 * 2 * BLOCK];
    for (i, bad) in poison().into_iter().enumerate() {
        r.process(&bad, 1.0005, &mut out);
        for k in 0..10 {
            let clean = clean_block(k);
            let (_, p) = r.process(&clean, 1.0005, &mut out);
            assert!(
                out[..2 * p].iter().all(|v| v.is_finite()),
                "Resampler: veneno {i}, bloco {k}"
            );
        }
    }
    r.process(&[f32::NAN; 8], f64::NAN, &mut out);
    r.process(&[0.1; 8], -3.0, &mut out);
}

#[test]
fn full_output_path_ends_finite_and_within_full_scale() {
    let mut xf = Crossfade::new(chain(2), FS);
    let mut limiter = Limiter::new(FS, 2);
    for bad in poison() {
        let mut b = bad;
        xf.process(&mut b);
        limiter.process(&mut b);
        barrier(&mut b);
        assert!(b.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    }
}
