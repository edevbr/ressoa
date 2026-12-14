//! Nada aloca depois de `new`: `process` de Chain, Crossfade, Ramp, Limiter, Resampler (e barrier, Drift,
//! ChatMix, a cadeia de voz) rodam sob um alocador global que conta alocações da thread do teste. Arquivo próprio porque o
//! `#[global_allocator]` vale para o binário inteiro.

mod common;

use common::{sine, FS};
use ressoa_dsp::voice::{
    Compressor, Ducker, Gate, HardLimiter, NoiseReduction, Params, VoiceChain,
};
use ressoa_dsp::{
    barrier, chatmix_gains, Band, Chain, Crossfade, Drift, Kind, Limiter, Ramp, Resampler,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// Contador por thread (inicialização constante: acessá-lo dentro do alocador não aloca).
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

fn bump() {
    // `try_with` evita pânico se a thread já estiver encerrando o armazenamento local
    let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
}

// SAFETY: delega todas as operações ao alocador do sistema, sem alterar layouts nem ponteiros; o contador
// é um `Cell` de thread local que não aloca.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        bump();
        System.alloc(layout)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        bump();
        System.alloc_zeroed(layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        bump();
        System.realloc(ptr, layout, new_size)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn allocations() -> usize {
    ALLOCS.with(Cell::get)
}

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

fn chain(gain_db: f64) -> Box<Chain> {
    Box::new(Chain::new(2, FS, &bands(), gain_db))
}

fn stereo(n: usize, amp: f64) -> Vec<f32> {
    sine(440.0, amp, FS, n)
        .into_iter()
        .flat_map(|v| [v, -v])
        .collect()
}

#[test]
fn counting_allocator_sees_allocations() {
    let before = allocations();
    let v = std::hint::black_box(vec![1u8; 64]);
    assert!(allocations() > before);
    drop(v);
}

#[test]
fn process_never_allocates() {
    // tudo é construído e aquecido antes de medir
    let mut chain_alone = chain(3.0);
    let mut xf = Crossfade::new(chain(0.0), FS);
    let mut next_a = Some(chain(-3.0));
    let mut next_b = Some(chain(2.0));
    let mut ramp = Ramp::new(FS, 10.0);
    let mut limiter = Limiter::new(FS, 2);
    let mut resampler = Resampler::new(2);
    let mut drift = Drift::new(1440.0, 500.0);
    let input = stereo(480, 0.5);
    let loud = stereo(480, 8.0);
    let mut work = vec![0.0f32; 2 * 480];
    let mut resampled = vec![0.0f32; 2 * 600];
    let big = stereo(5000, 0.3); // maior que o buffer de trabalho do Crossfade
    let mut big_work = big.clone();
    let mut retired: Vec<Box<Chain>> = Vec::with_capacity(8);
    let mut discarded: Vec<Box<Chain>> = Vec::with_capacity(8);

    let before = allocations();
    let mut events = 0u32;
    for k in 0..400usize {
        work.copy_from_slice(&input);
        events += chain_alone.process(&mut work);

        work.copy_from_slice(if k % 50 < 5 { &loud } else { &input });
        let swap = match k {
            10 => next_a.take(),
            11 => next_b.take(),
            _ => None,
        };
        if let Some(next) = swap {
            if let Some(unused) = xf.start(next) {
                discarded.push(unused);
            }
        }
        events += xf.process(&mut work);
        if let Some(old) = xf.take_retired() {
            retired.push(old);
        }
        if k % 20 == 0 {
            ramp.set(if k % 40 == 0 { 0.0 } else { 1.0 });
        }
        ramp.apply(&mut work, 2);
        limiter.process(&mut work);
        events += barrier(&mut work);

        let ratio = drift.update(1440.0 + (k % 7) as f64 * 30.0, 0.01);
        let (_, produced) = resampler.process(&work, ratio, &mut resampled);
        std::hint::black_box(&resampled[..2 * produced]);
        std::hint::black_box(chatmix_gains(k as f64 / 200.0 - 1.0));
        if k % 10 == 0 {
            drift.freeze();
        }
    }
    big_work.copy_from_slice(&big);
    events += xf.process(&mut big_work);
    let after = allocations();

    assert_eq!(
        after - before,
        0,
        "process alocou {} vez(es)",
        after - before
    );
    assert_eq!(events, 0);
    // a segunda troca ficou pendente atrás da primeira (ou foi recolhida): nada foi perdido nem vazou
    assert!(!retired.is_empty());
    assert!(discarded.len() + retired.len() <= 2);
}

#[test]
fn voice_chain_never_allocates() {
    let duck = |frequency_hz| Ducker {
        frequency_hz,
        width_q: 2.0,
        threshold_db: -30.0,
        max_attenuation_db: -20.0,
        attack_ms: 2.0,
        release_ms: 100.0,
    };
    let eq = |f0, gain_db| Band {
        kind: Kind::Peaking,
        f0,
        gain_db,
        q: 1.0,
    };
    let params = Params {
        input_gain: 1.2,
        high_pass_hz: Some(80.0),
        de_popper: Some(duck(150.0)),
        noise_reduction: Some(NoiseReduction {
            sensitivity_db: 15.0,
            bias: 1.5,
            max_attenuation_db: -20.0,
            release_ms: 200.0,
        }),
        gate: Some(Gate {
            threshold_db: -50.0,
            max_attenuation_db: -20.0,
            attack_ms: 5.0,
            hold_ms: 50.0,
            release_ms: 200.0,
        }),
        compressor: Some(Compressor {
            threshold_db: -20.0,
            ratio: 4.0,
            pre_gain_db: 3.0,
            post_gain_db: 3.0,
            attack_ms: 5.0,
            release_ms: 100.0,
        }),
        eq: Some([eq(200.0, 3.0), eq(1000.0, -3.0), eq(5000.0, 3.0)]),
        de_esser: Some(duck(5000.0)),
        limiter: Some(HardLimiter {
            boost_db: 6.0,
            attack_ms: 2.5,
            release_ms: 200.0,
        }),
    };
    let mut voice = VoiceChain::new(FS, &params).expect("cadeia completa");
    let loud = sine(150.0, 0.6, FS, 480);
    let quiet = sine(5000.0, 0.001, FS, 480);
    let mut work = vec![0.0f32; 480];
    // aquecimento: primeiro bloco fora da contagem
    work.copy_from_slice(&loud);
    voice.process(&mut work);
    let before = allocations();
    for k in 0..400 {
        work.copy_from_slice(if k % 20 < 5 { &loud } else { &quiet });
        voice.process(&mut work);
        std::hint::black_box(&work);
    }
    let after = allocations();
    assert_eq!(
        after - before,
        0,
        "a cadeia de voz alocou {} vez(es)",
        after - before
    );
}
