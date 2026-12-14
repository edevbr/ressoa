//! Noise gate: o nível de pico do sinal decide se o ganho vai a 1 (aberto) ou à atenuação máxima (fechado).

use super::{follow, lin, peak, pole, Gate, Stage};

/// Decaimento do detector de pico, em ms: mais longo que meio ciclo de uma voz grave (5 ms a 100 Hz), para
/// o ganho não oscilar dentro do ciclo.
const DETECTOR_MS: f64 = 5.0;

pub(super) struct GateStage {
    threshold: f32,
    /// Ganho do gate fechado.
    floor: f32,
    /// Coeficientes do ganho ao abrir (ataque) e ao fechar (liberação).
    open: f32,
    close: f32,
    detector: f32,
    hold: u32,
    env: f32,
    gain: f32,
    hold_left: u32,
}

impl GateStage {
    pub(super) fn new(fs: f64, g: &Gate) -> GateStage {
        let floor = lin(g.max_attenuation_db.min(0.0));
        GateStage {
            threshold: lin(g.threshold_db),
            floor,
            open: pole(g.attack_ms, fs),
            close: pole(g.release_ms, fs),
            detector: pole(DETECTOR_MS, fs),
            hold: (g.hold_ms.max(0.0) * fs / 1000.0) as u32,
            env: 0.0,
            gain: floor,
            hold_left: 0,
        }
    }

    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        self.env = peak(self.env, x.abs(), self.detector);
        if self.env > self.threshold {
            self.hold_left = self.hold;
        } else {
            self.hold_left = self.hold_left.saturating_sub(1);
        }
        let (target, coef) = if self.env > self.threshold || self.hold_left > 0 {
            (1.0, self.open)
        } else {
            (self.floor, self.close)
        };
        self.gain = follow(self.gain, target, coef);
        x * self.gain
    }
}

impl Stage for GateStage {
    fn process(&mut self, buf: &mut [f32]) {
        for s in buf {
            *s = self.step(*s);
        }
    }
}
