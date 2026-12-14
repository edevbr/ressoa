//! Atenuador de banda (de-esser e de-popper): um passa-banda isola a banda, um detector de pico mede o nível
//! dela e, acima do limiar, só a banda é atenuada: `saída = entrada - banda * (1 - ganho)`. Com ganho 1 a
//! saída é a entrada, bit a bit.

use super::{follow, lin, pole, Ducker, Stage, DB_PER_NEPER, NEPER_PER_DB};
use std::f64::consts::PI;

/// Dureza da atenuação: dB de redução da banda por dB acima do limiar (4:1).
const SLOPE: f32 = 0.75;
/// Fração da taxa de amostragem acima da qual a frequência da banda é recuada.
const F_MAX_FRACTION: f64 = 0.45;
const F_MIN_HZ: f64 = 20.0;
const Q_MIN: f64 = 0.1;

/// Passa-banda de ganho 1 no centro (RBJ), forma direta II transposta em `f64`.
struct BandPass {
    b0: f64,
    a1: f64,
    a2: f64,
    z: [f64; 2],
}

impl BandPass {
    fn new(fs: f64, hz: f64, q: f64) -> BandPass {
        let f0 = if hz.is_finite() { hz } else { 1000.0 }.clamp(F_MIN_HZ, F_MAX_FRACTION * fs);
        let q = if q.is_finite() { q.max(Q_MIN) } else { 1.0 };
        let (s, c) = (2.0 * PI * f0 / fs).sin_cos();
        let alpha = s / (2.0 * q);
        let a0 = 1.0 + alpha;
        BandPass {
            b0: alpha / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha) / a0,
            z: [0.0; 2],
        }
    }

    /// `b1 = 0` e `b2 = -b0`.
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let y = self.b0 * x + self.z[0];
        self.z[0] = self.z[1] - self.a1 * y;
        self.z[1] = -self.b0 * x - self.a2 * y;
        y as f32
    }
}

pub(super) struct DuckerStage {
    band: BandPass,
    threshold: f32,
    threshold_db: f32,
    /// Redução máxima em dB (positiva).
    max_reduction_db: f32,
    attack: f32,
    release: f32,
    env: f32,
}

impl DuckerStage {
    pub(super) fn new(fs: f64, d: &Ducker) -> DuckerStage {
        let threshold_db = if d.threshold_db.is_finite() {
            d.threshold_db.min(0.0)
        } else {
            0.0
        };
        DuckerStage {
            band: BandPass::new(fs, d.frequency_hz, d.width_q),
            threshold: lin(threshold_db),
            threshold_db: threshold_db as f32,
            max_reduction_db: (-d.max_attenuation_db).max(0.0) as f32,
            attack: pole(d.attack_ms, fs),
            release: pole(d.release_ms, fs),
            env: 0.0,
        }
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let band = self.band.run(x);
        let level = band.abs();
        let coef = if level > self.env {
            self.attack
        } else {
            self.release
        };
        self.env = follow(self.env, level, coef);
        if self.env <= self.threshold {
            return x;
        }
        let reduction =
            ((self.env.ln() * DB_PER_NEPER - self.threshold_db) * SLOPE).min(self.max_reduction_db);
        x - band * (1.0 - (-reduction * NEPER_PER_DB).exp())
    }
}

impl Stage for DuckerStage {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf {
            *s = self.step(*s);
        }
    }
}
