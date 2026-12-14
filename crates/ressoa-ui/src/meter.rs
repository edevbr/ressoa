//! Balística dos medidores: pico linear do Windows vira nível 0..1 numa escala de -60 a 0 dB,
//! com subida imediata, queda suave e marca de pico segurada.

const FLOOR_DB: f32 = -60.0;
/// Queda do nível em unidades de escala por segundo (cerca de 72 dB/s).
const FALL_PER_S: f32 = 1.2;
const HOLD_S: f32 = 0.9;
const HOLD_FALL_PER_S: f32 = 0.5;
/// Abaixo disto o medidor conta como em repouso.
const REST: f32 = 0.004;

/// Pico linear (0..1) para nível de exibição (0..1), com -60 dB no piso.
pub fn level_of_peak(peak: f32) -> f32 {
    let db = 20.0 * peak.max(1e-6).log10();
    (db.clamp(FLOOR_DB, 0.0) - FLOOR_DB) / -FLOOR_DB
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Ballistic {
    pub level: f32,
    pub hold: f32,
    hold_left: f32,
}

impl Ballistic {
    /// Avança `dt` segundos com o pico medido. Retorna `true` enquanto ainda há movimento a desenhar.
    pub fn update(&mut self, peak: f32, dt: f32) -> bool {
        let target = level_of_peak(peak);
        self.level = if target >= self.level {
            target
        } else {
            (self.level - FALL_PER_S * dt).max(target)
        };
        if self.level >= self.hold {
            self.hold = self.level;
            self.hold_left = HOLD_S;
        } else if self.hold_left > 0.0 {
            self.hold_left -= dt;
        } else {
            self.hold = (self.hold - HOLD_FALL_PER_S * dt).max(self.level);
        }
        self.level > REST || self.hold > REST
    }

    pub fn clear(&mut self) {
        *self = Ballistic::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_scale_is_bounded() {
        assert_eq!(level_of_peak(0.0), 0.0);
        assert!((level_of_peak(1.0) - 1.0).abs() < 1e-6);
        assert!((level_of_peak(0.5) - (60.0 - 6.0206) / 60.0).abs() < 1e-3);
        assert_eq!(level_of_peak(2.0), 1.0);
    }

    #[test]
    fn rises_instantly_and_falls_gradually() {
        let mut b = Ballistic::default();
        assert!(b.update(1.0, 0.033));
        assert!((b.level - 1.0).abs() < 1e-6);
        b.update(0.0, 0.1);
        assert!(b.level < 1.0 && b.level > 0.5);
        assert!((b.hold - 1.0).abs() < 1e-6, "pico segurado");
    }

    #[test]
    fn settles_to_rest_after_silence() {
        let mut b = Ballistic::default();
        b.update(1.0, 0.033);
        let mut moving = true;
        for _ in 0..400 {
            moving = b.update(0.0, 0.033);
        }
        assert!(!moving);
    }
}
