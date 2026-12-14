//! Projeto dos biquads do EQ e a curva de resposta que a UI desenha.
//!
//! As fórmulas são as do `GenTaps` do APO da A-Volute (RBJ Audio EQ Cookbook com Q direto, também nos
//! shelves): `w0 = 2π f0/fs`, `A = 10^(gain/40)`, `alpha = sin(w0)/(2Q)`, shelves com `T = 2·sqrt(A)·alpha`.
//! Tudo em `f64`; coeficientes normalizados por `a0`.

use std::f64::consts::PI;

/// Tipo de filtro de uma banda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
    Notch,
}

/// Uma banda do EQ: tipo, frequência central em Hz, ganho em dB (ignorado por passa-baixa, passa-alta e
/// notch) e Q direto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub kind: Kind,
    pub f0: f64,
    pub gain_db: f64,
    pub q: f64,
}

/// Coeficientes de um biquad, forma `y = b0 x + b1 x1 + b2 x2 - a1 y1 - a2 y2` (a0 já dividido).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

/// Fração da taxa de amostragem acima da qual a banda é tratada como identidade.
const F0_MAX_FRACTION: f64 = 0.45;
/// Piso (dB) devolvido por [`band_response_db`] quando a magnitude é zero (notch exatamente em `f0`).
const RESPONSE_FLOOR_DB: f64 = -200.0;

/// Numerador e denominador não normalizados: `([b0, b1, b2], [a0, a1, a2])`.
type Raw = ([f64; 3], [f64; 3]);

impl Coefs {
    /// Projeta o biquad da banda para a taxa `fs`.
    ///
    /// `None` significa identidade: `f0 <= 0`, `f0 >= 0,45·fs`, `q <= 0`, parâmetro não finito ou, nos
    /// tipos com ganho (peaking e shelves), ganho exatamente 0 dB.
    pub fn design(b: &Band, fs: f64) -> Option<Coefs> {
        if !is_designable(b, fs) {
            return None;
        }
        let (s, c) = (2.0 * PI * b.f0 / fs).sin_cos();
        let alpha = s / (2.0 * b.q);
        let amp = 10f64.powf(b.gain_db / 40.0);
        let (n, d) = raw_coefs(b.kind, amp, c, alpha);
        normalize(n, d)
    }
}

fn is_designable(b: &Band, fs: f64) -> bool {
    let ranges_ok = fs > 0.0 && b.f0 > 0.0 && b.f0 < F0_MAX_FRACTION * fs && b.q > 0.0;
    let gain_ok = b.gain_db.is_finite() && !(has_gain(b.kind) && b.gain_db == 0.0);
    ranges_ok && gain_ok && b.q.is_finite() && b.f0.is_finite()
}

fn has_gain(kind: Kind) -> bool {
    matches!(kind, Kind::Peaking | Kind::LowShelf | Kind::HighShelf)
}

fn raw_coefs(kind: Kind, amp: f64, c: f64, alpha: f64) -> Raw {
    match kind {
        Kind::Peaking => peaking(amp, c, alpha),
        Kind::LowShelf => low_shelf(amp, c, 2.0 * amp.sqrt() * alpha),
        Kind::HighShelf => high_shelf(amp, c, 2.0 * amp.sqrt() * alpha),
        Kind::LowPass => {
            let k = 1.0 - c;
            ([k / 2.0, k, k / 2.0], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
        }
        Kind::HighPass => {
            let k = 1.0 + c;
            ([k / 2.0, -k, k / 2.0], [1.0 + alpha, -2.0 * c, 1.0 - alpha])
        }
        Kind::Notch => ([1.0, -2.0 * c, 1.0], [1.0 + alpha, -2.0 * c, 1.0 - alpha]),
    }
}

fn peaking(amp: f64, c: f64, alpha: f64) -> Raw {
    (
        [1.0 + alpha * amp, -2.0 * c, 1.0 - alpha * amp],
        [1.0 + alpha / amp, -2.0 * c, 1.0 - alpha / amp],
    )
}

fn low_shelf(amp: f64, c: f64, t: f64) -> Raw {
    let (p, m) = (amp + 1.0, amp - 1.0);
    (
        [
            amp * (p - m * c + t),
            2.0 * amp * (m - p * c),
            amp * (p - m * c - t),
        ],
        [p + m * c + t, -2.0 * (m + p * c), p + m * c - t],
    )
}

fn high_shelf(amp: f64, c: f64, t: f64) -> Raw {
    let (p, m) = (amp + 1.0, amp - 1.0);
    (
        [
            amp * (p + m * c + t),
            -2.0 * amp * (m + p * c),
            amp * (p + m * c - t),
        ],
        [p - m * c + t, 2.0 * (m - p * c), p - m * c - t],
    )
}

fn normalize(n: [f64; 3], d: [f64; 3]) -> Option<Coefs> {
    let a0 = d[0];
    let coefs = Coefs {
        b0: n[0] / a0,
        b1: n[1] / a0,
        b2: n[2] / a0,
        a1: d[1] / a0,
        a2: d[2] / a0,
    };
    let finite = [coefs.b0, coefs.b1, coefs.b2, coefs.a1, coefs.a2]
        .iter()
        .all(|v| v.is_finite());
    (a0 != 0.0 && finite).then_some(coefs)
}

/// Resposta em dB de uma banda na frequência `f` (Hz), a da curva que a UI desenha: `|H(e^{jω})|` do
/// biquad projetado por [`Coefs::design`]. Identidade vale 0 dB; frequência não finita também. Zeros
/// exatos (notch em `f0`) ficam no piso de -200 dB.
pub fn band_response_db(b: &Band, fs: f64, f: f64) -> f64 {
    match Coefs::design(b, fs) {
        Some(c) if f.is_finite() => magnitude_db(&c, 2.0 * PI * f / fs),
        _ => 0.0,
    }
}

/// `10·log10(|B|²/|A|²)` com `phi = sin²(ω/2)`, que evita o cancelamento de `cos ω` perto de 0.
fn magnitude_db(c: &Coefs, w: f64) -> f64 {
    let phi = (w / 2.0).sin().powi(2);
    let num = poly_power(c.b0, c.b1, c.b2, phi);
    let den = poly_power(1.0, c.a1, c.a2, phi);
    if num <= 0.0 {
        return RESPONSE_FLOOR_DB;
    }
    (10.0 * (num / den).log10()).max(RESPONSE_FLOOR_DB)
}

/// `|p0 + p1 z⁻¹ + p2 z⁻²|²` em `z = e^{jω}`, em função de `phi = sin²(ω/2)`.
fn poly_power(p0: f64, p1: f64, p2: f64, phi: f64) -> f64 {
    let dc = p0 + p1 + p2;
    dc * dc - 4.0 * (p0 * p1 + p1 * p2 + 4.0 * p0 * p2) * phi + 16.0 * p0 * p2 * phi * phi
}

/// As três bandas de realce (graves, voz, agudos) como peaking: 80 Hz Q 0,707; 2 kHz Q 0,5; 8 kHz Q 0,707.
pub fn boosts(bass_db: f64, voice_db: f64, treble_db: f64) -> [Band; 3] {
    let peak = |f0, gain_db, q| Band {
        kind: Kind::Peaking,
        f0,
        gain_db,
        q,
    };
    [
        peak(80.0, bass_db, 0.707),
        peak(2000.0, voice_db, 0.5),
        peak(8000.0, treble_db, 0.707),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(kind: Kind, f0: f64, gain_db: f64, q: f64) -> Band {
        Band {
            kind,
            f0,
            gain_db,
            q,
        }
    }

    #[test]
    fn identity_cases() {
        let fs = 48_000.0;
        for b in [
            band(Kind::Peaking, 1000.0, 0.0, 1.0),
            band(Kind::LowShelf, 1000.0, 0.0, 1.0),
            band(Kind::Peaking, 0.0, 6.0, 1.0),
            band(Kind::Peaking, 21_600.0, 6.0, 1.0),
            band(Kind::Peaking, 1000.0, 6.0, 0.0),
            band(Kind::Peaking, f64::NAN, 6.0, 1.0),
            band(Kind::Peaking, 1000.0, f64::NAN, 1.0),
        ] {
            assert_eq!(Coefs::design(&b, fs), None, "{b:?}");
            assert_eq!(band_response_db(&b, fs, 1234.0), 0.0);
        }
        assert!(Coefs::design(&band(Kind::LowPass, 1000.0, 0.0, 0.707), fs).is_some());
    }

    #[test]
    fn peaking_hits_gain_at_center() {
        let b = band(Kind::Peaking, 1000.0, 9.0, 2.0);
        assert!((band_response_db(&b, 48_000.0, 1000.0) - 9.0).abs() < 1e-9);
    }

    #[test]
    fn boosts_follow_the_ui_constants() {
        let b = boosts(1.0, 2.0, 3.0);
        assert_eq!((b[0].f0, b[0].q, b[0].gain_db), (80.0, 0.707, 1.0));
        assert_eq!((b[1].f0, b[1].q, b[1].gain_db), (2000.0, 0.5, 2.0));
        assert_eq!((b[2].f0, b[2].q, b[2].gain_db), (8000.0, 0.707, 3.0));
        assert!(b.iter().all(|x| x.kind == Kind::Peaking));
    }
}
