//! `spatial`: 7.1 virtual e Super Stereo (CA3, CA4, CA6): resposta ao impulso igual ao HRTF, simetria
//! esquerda e direita, energia por canal, LFE, atraso adicional, fade, silêncio e sinal inválido.

mod common;

use common::{sine, FS};
use ressoa_dsp::spatial::hrtf::Table;
use ressoa_dsp::spatial::{layout, Feed, Spatial, Spatializer, BLOCK, STEREO};

/// Máscara do 7.1 do Windows: FL FR FC LFE BL BR SL SR, nessa ordem intercalada.
const MASK_71: u32 = 0x63F;
const FL: usize = 0;
const FR: usize = 1;
const FC: usize = 2;
const LFE: usize = 3;
const BL: usize = 4;
const BR: usize = 5;
const SL: usize = 6;
const SR: usize = 7;

/// Ruído branco uniforme em [-1, 1) (xorshift64*), sem dependência de acaso externo.
fn noise(n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed | 1;
    (0..n)
        .map(|_| {
            s ^= s >> 12;
            s ^= s << 25;
            s ^= s >> 27;
            let v = s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
            (v as f64 / (1u64 << 23) as f64 - 1.0) as f32
        })
        .collect()
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|&v| f64::from(v) * f64::from(v)).sum()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// Intercala `channels` canais; os que não aparecem em `cols` ficam em silêncio.
fn interleave(channels: usize, frames: usize, cols: &[(usize, &[f32])]) -> Vec<f32> {
    let mut out = vec![0.0; frames * channels];
    for &(c, data) in cols {
        for (f, v) in data.iter().take(frames).enumerate() {
            out[f * channels + c] = *v;
        }
    }
    out
}

fn ear(out: &[f32], e: usize) -> Vec<f32> {
    out.as_chunks::<2>().0.iter().map(|f| f[e]).collect()
}

fn render(feeds: &[Feed], input: &[f32], room: bool) -> Vec<f32> {
    let mut s = Spatial::new(feeds, FS, room).expect("HRTF de 48 kHz");
    let mut out = vec![0.0; input.len() / feeds.len() * 2];
    s.process(input, &mut out);
    out
}

fn feeds_71() -> Vec<Feed> {
    layout(8, MASK_71).unwrap()
}

fn assert_close(a: &[f32], b: &[f32], rel: f32, what: &str) {
    let tol = rel * peak(a).max(peak(b)).max(1e-9);
    let worst = a
        .iter()
        .zip(b)
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()));
    assert!(worst <= tol, "{what}: diferença {worst} acima de {tol}");
}

#[test]
fn layout_follows_the_windows_channel_order_and_bs775() {
    use Feed::{Az, Lfe, Mute};
    assert_eq!(
        feeds_71(),
        [
            Az(-30),
            Az(30),
            Az(0),
            Lfe,
            Az(-150),
            Az(150),
            Az(-110),
            Az(110)
        ]
    );
    // 5.1 do Windows: os traseiros fazem o papel de surround.
    assert_eq!(
        layout(6, 0x3F).unwrap(),
        [Az(-30), Az(30), Az(0), Lfe, Az(-110), Az(110)]
    );
    assert_eq!(layout(2, 0x3).unwrap(), STEREO);
    assert_eq!(layout(2, 0x800 | 0x1).unwrap(), [Az(-30), Mute]);
    assert!(
        layout(8, 0x3F).is_none(),
        "máscara com menos bits que canais"
    );
}

#[test]
fn impulse_response_is_the_kemar_hrir_one_block_late() {
    let table = Table::embedded(FS).unwrap();
    let taps = table.taps();
    let feeds = feeds_71();
    let frames = BLOCK + taps + 4 * BLOCK;
    for (c, az) in [
        (FL, -30),
        (FR, 30),
        (FC, 0),
        (BL, -150),
        (BR, 150),
        (SL, -110),
        (SR, 110),
    ] {
        let one = [1.0f32];
        let out = render(&feeds, &interleave(8, frames, &[(c, &one)]), false);
        let (hl, hr) = table.pair(az).unwrap();
        let (l, r) = (ear(&out, 0), ear(&out, 1));
        assert!(
            peak(&l[..BLOCK]) == 0.0 && peak(&r[..BLOCK]) == 0.0,
            "nada antes do atraso do bloco"
        );
        assert_close(
            &l[BLOCK..BLOCK + taps],
            hl,
            1e-4,
            &format!("orelha esquerda em {az}°"),
        );
        assert_close(
            &r[BLOCK..BLOCK + taps],
            hr,
            1e-4,
            &format!("orelha direita em {az}°"),
        );
        assert!(
            peak(&l[BLOCK + taps..]) < 1e-5 && peak(&r[BLOCK + taps..]) < 1e-5,
            "{az}°: cauda"
        );
    }
}

#[test]
fn convolution_matches_direct_form_on_noise() {
    let table = Table::embedded(FS).unwrap();
    let (hl, hr) = table.pair(30).unwrap();
    let x = noise(3000, 7);
    let out = render(&STEREO, &interleave(2, 3000, &[(1, &x)]), false);
    for (e, h) in [hl, hr].into_iter().enumerate() {
        let y = ear(&out, e);
        for n in [BLOCK, 300, 1234, 2999] {
            let want: f64 = (0..h.len().min(n + 1))
                .map(|k| f64::from(h[k]) * f64::from(x[n - k]))
                .sum();
            // `y[n + BLOCK]` é a saída do quadro `n`.
            let got = f64::from(y.get(n + BLOCK).copied().unwrap_or(0.0));
            if n + BLOCK < y.len() {
                assert!(
                    (got - want).abs() < 1e-4,
                    "orelha {e}, n={n}: {got} contra {want}"
                );
            }
        }
    }
}

#[test]
fn room_adds_light_reflections_after_five_milliseconds() {
    let taps = Table::embedded(FS).unwrap().taps();
    let frames = BLOCK + taps + 2000;
    let one = [1.0f32];
    let input = interleave(2, frames, &[(0, &one)]);
    let dry = render(&STEREO, &input, false);
    let wet = render(&STEREO, &input, true);
    let gap = BLOCK + taps..BLOCK + 245;
    let (mut late, mut direct) = (0.0, 0.0);
    for e in 0..2 {
        let w = ear(&wet, e);
        assert!(
            peak(&w[gap.clone()]) < 1e-6,
            "antes da primeira reflexão só silêncio"
        );
        late += energy(&w[BLOCK + 245..]);
        direct += energy(&w[..BLOCK + taps]);
    }
    assert!(
        late > 1e-3 * direct,
        "reflexões presentes ({late} contra {direct})"
    );
    assert!(late < 0.1 * direct, "e leves ({late} contra {direct})");
    let (ed, ew) = (energy(&dry), energy(&wet));
    assert!(
        ew > 0.9 * ed && ew < 1.1 * ed,
        "a sala mantém a potência: {ed} contra {ew}"
    );
}

#[test]
fn left_right_symmetry_for_every_pair() {
    let feeds = feeds_71();
    let x = noise(4000, 11);
    for (a, b) in [(FL, FR), (BL, BR), (SL, SR)] {
        let oa = render(&feeds, &interleave(8, 4000, &[(a, &x)]), true);
        let ob = render(&feeds, &interleave(8, 4000, &[(b, &x)]), true);
        assert_close(
            &ear(&oa, 0),
            &ear(&ob, 1),
            1e-5,
            "orelha esquerda de A contra direita de B",
        );
        assert_close(
            &ear(&oa, 1),
            &ear(&ob, 0),
            1e-5,
            "orelha direita de A contra esquerda de B",
        );
    }
    // Sinais diferentes nos dois lados: trocar os sinais espelha a saída inteira.
    let y = noise(4000, 12);
    let o1 = render(
        &feeds,
        &interleave(8, 4000, &[(FL, &x), (FR, &y), (SL, &y), (SR, &x)]),
        true,
    );
    let o2 = render(
        &feeds,
        &interleave(8, 4000, &[(FL, &y), (FR, &x), (SL, &x), (SR, &y)]),
        true,
    );
    assert_close(
        &ear(&o1, 0),
        &ear(&o2, 1),
        1e-5,
        "mistura espelhada, esquerda",
    );
    assert_close(
        &ear(&o1, 1),
        &ear(&o2, 0),
        1e-5,
        "mistura espelhada, direita",
    );
}

#[test]
fn center_and_lfe_reach_both_ears_equally() {
    let feeds = feeds_71();
    let x = noise(4000, 21);
    for c in [FC, LFE] {
        let out = render(&feeds, &interleave(8, 4000, &[(c, &x)]), true);
        assert!(energy(&out) > 0.0);
        assert_close(
            &ear(&out, 0),
            &ear(&out, 1),
            1e-5,
            "esquerda igual à direita",
        );
    }
}

/// Razão entre a energia da saída estéreo e a da entrada, em dB.
fn gain_db(feeds: &[Feed], input: &[f32], in_energy: f64) -> f64 {
    10.0 * (energy(&render(feeds, input, true)) / in_energy).log10()
}

#[test]
fn every_channel_keeps_its_power_within_one_db() {
    let feeds = feeds_71();
    let n = 48_000;
    let x = noise(n, 31);
    for (c, name) in [
        (FL, "FL"),
        (FR, "FR"),
        (FC, "FC"),
        (BL, "BL"),
        (BR, "BR"),
        (SL, "SL"),
        (SR, "SR"),
    ] {
        let g = gain_db(&feeds, &interleave(8, n, &[(c, &x)]), energy(&x));
        assert!(g.abs() < 1.0, "{name}: {g:.2} dB");
    }
    let g = gain_db(&STEREO, &interleave(2, n, &[(0, &x)]), energy(&x));
    assert!(g.abs() < 1.0, "Super Stereo: {g:.2} dB");
}

#[test]
fn lfe_is_low_passed_and_summed_into_the_center() {
    let feeds = feeds_71();
    let n = 24_000;
    let low = sine(60.0, 0.5, FS, n);
    let high = sine(6000.0, 0.5, FS, n);
    let at = |x: &[f32]| energy(&render(&feeds, &interleave(8, n, &[(LFE, x)]), true));
    let (e_low, e_high) = (at(&low), at(&high));
    assert!(e_low > 0.05 * energy(&low), "os graves passam");
    assert!(
        e_high < 1e-4 * e_low,
        "os agudos da LFE somem (> 40 dB abaixo)"
    );
    // Somada ao centro: a energia é a do canal central com -3 dB (o passa-baixa de 120 Hz quase não
    // atenua 60 Hz, só gira a fase).
    let lfe_only = render(&feeds, &interleave(8, n, &[(LFE, &low)]), true);
    let center = render(&feeds, &interleave(8, n, &[(FC, &low)]), true);
    let scaled: Vec<f32> = center
        .iter()
        .map(|v| v * std::f32::consts::FRAC_1_SQRT_2)
        .collect();
    // Passa-baixa de 120 Hz a 60 Hz quase não muda a amplitude, mas tem fase: comparamos energia.
    let ratio = energy(&lfe_only) / energy(&scaled);
    assert!((0.5..1.5).contains(&ratio), "razão {ratio}");
}

#[test]
fn added_latency_is_under_three_milliseconds() {
    let feeds = feeds_71();
    let max_frames = (0.003 * FS) as usize;
    let one = [1.0f32];
    for c in [FL, FR, FC, BL, BR, SL, SR] {
        let out = render(&feeds, &interleave(8, 600, &[(c, &one)]), true);
        let p = peak(&out);
        let first = out
            .as_chunks::<2>()
            .0
            .iter()
            .position(|f| f[0].abs().max(f[1].abs()) >= 0.1 * p)
            .unwrap();
        assert!(
            first <= max_frames,
            "canal {c}: pico a partir do quadro {first} ({max_frames} é 3 ms)"
        );
        assert!(first >= BLOCK, "e nunca antes do atraso do bloco");
    }
}

#[test]
fn chunk_size_never_changes_the_output() {
    let x = noise(2 * 5000, 41);
    let whole = render(&STEREO, &x, true);
    for size in [1usize, 7, 64, 480, 1023] {
        let mut s = Spatial::new(&STEREO, FS, true).unwrap();
        let mut out = vec![0.0; whole.len()];
        for (i, o) in x.chunks(size * 2).zip(out.chunks_mut(size * 2)) {
            s.process(i, o);
        }
        assert_eq!(out, whole, "pedaços de {size} quadros");
    }
}

#[test]
fn stereo_content_in_a_7_1_stream_sounds_like_super_stereo() {
    let (a, b) = (noise(6000, 51), noise(6000, 52));
    let wide = render(
        &feeds_71(),
        &interleave(8, 6000, &[(FL, &a), (FR, &b)]),
        true,
    );
    let pair = render(&STEREO, &interleave(2, 6000, &[(0, &a), (1, &b)]), true);
    assert_close(
        &wide,
        &pair,
        1e-6,
        "7.1 só com a frente contra dois alto-falantes",
    );
}

#[test]
fn silence_after_the_tail_stays_silent_and_costs_no_state() {
    let x = noise(2 * 4000, 61);
    let mut s = Spatial::new(&STEREO, FS, true).unwrap();
    let mut out = vec![0.0; x.len()];
    s.process(&x, &mut out);
    let zeros = vec![0.0; 2 * 4000];
    s.process(&zeros, &mut out);
    s.process(&zeros, &mut out);
    assert_eq!(peak(&out), 0.0, "depois da cauda a saída é zero exato");
}

fn run_inplace(sp: &mut Spatializer, x: &[f32]) -> Vec<f32> {
    let mut buf = x.to_vec();
    assert_eq!(sp.run_inplace(&mut buf), 0);
    buf
}

#[test]
fn spatializer_is_inactive_until_switched_on_and_fades_both_ways() {
    let fade = (0.010 * FS) as usize;
    let x = noise(2 * 4800, 71);
    let mut sp = Spatializer::stereo(FS).unwrap();
    assert!(!sp.active());
    sp.set(true);
    assert!(sp.active());
    let on = run_inplace(&mut sp, &x);
    // O primeiro quadro ainda é praticamente o sinal seco: sem salto ao ligar.
    assert!((on[0] - x[0]).abs() < 0.01 && (on[1] - x[1]).abs() < 0.01);
    // Passado o fade a saída é só o sinal processado do núcleo.
    let core = render(&STEREO, &x, true);
    assert_close(
        &on[4 * fade..],
        &core[4 * fade..],
        1e-6,
        "totalmente ligado",
    );
    sp.set(false);
    assert!(sp.active(), "ainda no fade de saída");
    let more = noise(2 * 4800, 72);
    let _ = run_inplace(&mut sp, &more);
    assert!(!sp.active(), "10 ms depois está desligado de verdade");
    let off = run_inplace(&mut sp, &more);
    assert_eq!(off, more, "desligado não altera nada, bit a bit");
}

#[test]
fn switching_on_again_does_not_replay_stale_audio() {
    let x = noise(2 * 4800, 81);
    let mut sp = Spatializer::stereo(FS).unwrap();
    sp.set(true);
    let _ = run_inplace(&mut sp, &x);
    sp.set(false);
    let _ = run_inplace(&mut sp, &x);
    assert!(!sp.active());
    sp.set(true);
    let silent = run_inplace(&mut sp, &vec![0.0; 2 * 4800]);
    assert_eq!(
        peak(&silent),
        0.0,
        "o estado antigo foi descartado ao religar"
    );
}

#[test]
fn surround_spatializer_mixes_over_the_downmix_and_reports_non_finite_input() {
    let n = 4800;
    let mut sp = Spatializer::surround(8, MASK_71, FS).unwrap();
    assert_eq!(sp.channels(), 8);
    sp.set(true);
    let x = noise(8 * n, 91);
    let mut dry = vec![0.0; 2 * n];
    assert_eq!(sp.run(&x, &mut dry, false), 0);
    assert!(peak(&dry) > 0.0 && dry.iter().all(|v| v.is_finite()));
    let mut bad = x.clone();
    bad[100] = f32::NAN;
    let mut out = vec![0.0; 2 * n];
    assert_eq!(sp.run(&bad, &mut out, false), 1, "sinal inválido contado");
    let mut after = vec![0.0; 2 * n];
    assert_eq!(sp.run(&x, &mut after, false), 0);
    assert!(
        after.iter().all(|v| v.is_finite()),
        "e o estado se recupera"
    );
}

#[test]
fn silent_packets_past_the_tail_are_skipped() {
    let n = 480;
    let mut sp = Spatializer::surround(8, MASK_71, FS).unwrap();
    sp.set(true);
    let loud = noise(8 * n, 101);
    let mut dry = vec![0.0; 2 * n];
    sp.run(&loud, &mut dry, false);
    let zeros = vec![0.0; 8 * n];
    let mut seen = Vec::new();
    for _ in 0..30 {
        let mut d = vec![0.0; 2 * n];
        sp.run(&zeros, &mut d, true);
        seen.push(peak(&d));
    }
    assert_eq!(*seen.last().unwrap(), 0.0);
    // Prova de que pulou: com ruído marcado como silêncio depois da cauda, a saída não muda.
    let mut d = vec![0.0; 2 * n];
    sp.run(&loud, &mut d, true);
    assert_eq!(peak(&d), 0.0);
    // Pacote com som volta a processar.
    sp.run(&loud, &mut d, false);
    assert!(peak(&d) > 0.0);
}

#[test]
fn only_48_khz_is_embedded() {
    assert!(Spatializer::stereo(44_100.0).is_none());
    assert!(Spatializer::stereo(96_000.0).is_none());
    assert!(Spatializer::stereo(FS).is_some());
}
