//! Compressor feed-forward: ganho antes, redução em dB acima do limiar (joelho duro) suavizada por ataque e
//! liberação, ganho de compensação depois.

use super::{follow, lin, peak, pole, Compressor, Stage, DB_PER_NEPER, NEPER_PER_DB};

/// Decaimento do detector de pico, em ms. Curto o bastante para o ganho acompanhar sílabas, longo o
/// bastante para não seguir o ciclo de ondas graves (com ataque 0 isso seria distorção).
const DETECTOR_MS: f64 = 1.5;
/// Redução (dB) abaixo da qual o compressor volta a ganho 1 exato.
const SETTLED_DB: f32 = 1e-3;

pub(super) struct CompressorStage {
    pre: f32,
    post: f32,
    /// Limiar em dBFS e linear (já na escala do sinal depois do ganho de entrada do estágio).
    threshold_db: f32,
    threshold: f32,
    /// `1 - 1/razão`: dB de redução por dB acima do limiar.
    slope: f32,
    attack: f32,
    release: f32,
    detector: f32,
    env: f32,
    reduction_db: f32,
}

impl CompressorStage {
    pub(super) fn new(fs: f64, c: &Compressor) -> CompressorStage {
        let ratio = if c.ratio.is_finite() {
            c.ratio.max(1.0)
        } else {
            1.0
        };
        let threshold_db = if c.threshold_db.is_finite() {
            c.threshold_db.min(0.0)
        } else {
            0.0
        };
        CompressorStage {
            pre: lin(c.pre_gain_db),
            post: lin(c.post_gain_db),
            threshold_db: threshold_db as f32,
            threshold: lin(threshold_db),
            slope: (1.0 - 1.0 / ratio) as f32,
            attack: pole(c.attack_ms, fs),
            release: pole(c.release_ms, fs),
            detector: pole(DETECTOR_MS, fs),
            env: 0.0,
            reduction_db: 0.0,
        }
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let x = x * self.pre;
        self.env = peak(self.env, x.abs(), self.detector);
        let wanted = if self.env > self.threshold {
            (self.env.ln() * DB_PER_NEPER - self.threshold_db) * self.slope
        } else {
            0.0
        };
        let coef = if wanted > self.reduction_db {
            self.attack
        } else {
            self.release
        };
        self.reduction_db = follow(self.reduction_db, wanted, coef);
        if self.reduction_db < SETTLED_DB && wanted == 0.0 {
            self.reduction_db = 0.0;
            return x * self.post;
        }
        x * self.post * (-self.reduction_db * NEPER_PER_DB).exp()
    }
}

impl Stage for CompressorStage {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf {
            *s = self.step(*s);
        }
    }
}
