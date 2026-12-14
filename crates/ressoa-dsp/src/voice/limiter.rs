//! Limitador de pico da cadeia de voz: ganho de entrada ("boost") e teto fixo em -1 dBFS, sem lookahead
//! (não soma latência). O ganho cai com o ataque e volta com a liberação; o que o ataque deixa passar é
//! preso no teto. O limitador de segurança do microfone (-0,3 dBFS, com lookahead) vem depois.

use super::{follow, lin, pole, HardLimiter, Stage};

/// -1 dBFS.
const CEILING: f32 = 0.891_250_9;

pub(super) struct HardLimiterStage {
    boost: f32,
    attack: f32,
    release: f32,
    gain: f32,
}

impl HardLimiterStage {
    pub(super) fn new(fs: f64, l: &HardLimiter) -> HardLimiterStage {
        HardLimiterStage {
            boost: lin(l.boost_db),
            attack: pole(l.attack_ms, fs),
            release: pole(l.release_ms, fs),
            gain: 1.0,
        }
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let y = x * self.boost;
        let level = y.abs();
        let needed = if level > CEILING {
            CEILING / level
        } else {
            1.0
        };
        let coef = if needed < self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain = follow(self.gain, needed, coef);
        (y * self.gain).clamp(-CEILING, CEILING)
    }
}

impl Stage for HardLimiterStage {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf {
            *s = self.step(*s);
        }
    }
}
