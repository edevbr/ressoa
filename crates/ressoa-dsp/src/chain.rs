//! Cadeia de biquads em cascata (EQ de 10 bandas mais 3 realces) e ganho geral.
//!
//! Forma direta II transposta, estado e coeficientes em `f64`, canais intercalados. Todo o armazenamento é
//! alocado em [`Chain::new`]; `process` não aloca.

use crate::biquad::{Band, Coefs};

/// Máximo de biquads de uma cadeia: 10 do EQ mais 3 realces. Bandas além disso são ignoradas.
pub const MAX_BANDS: usize = 13;

/// Estados menores que isto (em módulo) são zerados ao fim do bloco, para a cauda do filtro não cair em
/// denormais (lentos) durante silêncio longo.
const DENORMAL_FLUSH: f64 = 1e-200;

/// Cascata de biquads com ganho linear no fim.
pub struct Chain {
    channels: usize,
    gain: f64,
    /// Seções ativas (bandas identidade ficam de fora).
    sections: Vec<Coefs>,
    /// Estado `[z1, z2]` por canal e seção, no layout `canal * sections.len() + seção`.
    state: Vec<[f64; 2]>,
}

impl Chain {
    /// Cria a cadeia para `channels` canais intercalados na taxa `fs`. `gain_db` não finito vale 0 dB.
    pub fn new(channels: usize, fs: f64, bands: &[Band], gain_db: f64) -> Chain {
        let channels = channels.max(1);
        let sections: Vec<Coefs> = bands
            .iter()
            .take(MAX_BANDS)
            .filter_map(|b| Coefs::design(b, fs))
            .collect();
        let gain = if gain_db.is_finite() {
            10f64.powf(gain_db / 20.0)
        } else {
            1.0
        };
        let state = vec![[0.0; 2]; sections.len() * channels];
        Chain {
            channels,
            gain,
            sections,
            state,
        }
    }

    /// Número de canais intercalados que a cadeia processa.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Processa `buf` no lugar (só quadros inteiros; um resto incompleto fica intacto).
    ///
    /// Se o bloco de saída ou o estado deixar de ser finito, zera os estados e o bloco e devolve 1
    /// (contador de ocorrências); senão devolve 0.
    pub fn process(&mut self, buf: &mut [f32]) -> u32 {
        let whole = buf.len() - buf.len() % self.channels;
        let buf = &mut buf[..whole];
        let nsec = self.sections.len();
        if nsec == 0 {
            apply_gain(buf, self.gain);
        } else {
            for frame in buf.chunks_exact_mut(self.channels) {
                for (sample, st) in frame.iter_mut().zip(self.state.chunks_exact_mut(nsec)) {
                    *sample = run_sections(&self.sections, st, *sample, self.gain);
                }
            }
        }
        self.guard(buf)
    }

    /// Verifica o bloco e o estado; em falha, zera tudo.
    fn guard(&mut self, out: &mut [f32]) -> u32 {
        let mut total: f64 = out.iter().map(|&v| f64::from(v)).sum();
        for z in &mut self.state {
            total += z[0] + z[1];
            for v in z.iter_mut().filter(|v| v.abs() < DENORMAL_FLUSH) {
                *v = 0.0;
            }
        }
        if total.is_finite() {
            return 0;
        }
        self.state.fill([0.0; 2]);
        out.fill(0.0);
        1
    }
}

fn apply_gain(buf: &mut [f32], gain: f64) {
    if gain != 1.0 {
        for s in buf {
            *s = (f64::from(*s) * gain) as f32;
        }
    }
}

/// Uma amostra por todas as seções de um canal.
#[inline]
fn run_sections(sections: &[Coefs], state: &mut [[f64; 2]], input: f32, gain: f64) -> f32 {
    let mut x = f64::from(input);
    for (c, z) in sections.iter().zip(state.iter_mut()) {
        let y = c.b0 * x + z[0];
        z[0] = c.b1 * x - c.a1 * y + z[1];
        z[1] = c.b2 * x - c.a2 * y;
        x = y;
    }
    (x * gain) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biquad::Kind;

    fn peak(f0: f64, gain_db: f64) -> Band {
        Band {
            kind: Kind::Peaking,
            f0,
            gain_db,
            q: 1.0,
        }
    }

    #[test]
    fn empty_chain_is_bit_exact_at_unity_gain() {
        let mut c = Chain::new(2, 48_000.0, &[], 0.0);
        let mut buf = [0.25f32, -0.5, 0.125, 1.0];
        let orig = buf;
        assert_eq!(c.process(&mut buf), 0);
        assert_eq!(buf, orig);
    }

    #[test]
    fn gain_is_applied() {
        let mut c = Chain::new(1, 48_000.0, &[], 6.0);
        let mut buf = [1.0f32];
        c.process(&mut buf);
        assert!((buf[0] - 1.995_262_3).abs() < 1e-6);
    }

    #[test]
    fn partial_trailing_frame_is_untouched() {
        let mut c = Chain::new(2, 48_000.0, &[], -6.0);
        let mut buf = [1.0f32, 1.0, 1.0];
        c.process(&mut buf);
        assert_eq!(buf[2], 1.0);
        assert!(buf[0] < 1.0);
    }

    #[test]
    fn poisoned_state_is_cleared_in_one_block() {
        let mut c = Chain::new(2, 48_000.0, &[peak(1000.0, 6.0), peak(100.0, -3.0)], 0.0);
        c.state[1][0] = f64::NAN;
        c.state[3][1] = f64::INFINITY;
        let mut buf = [0.1f32; 8];
        assert_eq!(c.process(&mut buf), 1);
        assert!(buf.iter().all(|&v| v == 0.0));
        let mut buf = [0.1f32; 8];
        assert_eq!(c.process(&mut buf), 0);
        assert!(buf.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn nan_input_is_contained() {
        let mut c = Chain::new(1, 48_000.0, &[peak(1000.0, 6.0)], 0.0);
        let mut buf = [0.0, f32::NAN, 0.5, f32::INFINITY];
        assert_eq!(c.process(&mut buf), 1);
        let mut buf = [0.3f32; 16];
        assert_eq!(c.process(&mut buf), 0);
        assert!(buf.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn extra_bands_beyond_the_maximum_are_ignored() {
        let bands = vec![peak(1000.0, 3.0); MAX_BANDS + 5];
        let c = Chain::new(1, 48_000.0, &bands, 0.0);
        assert_eq!(c.sections.len(), MAX_BANDS);
    }
}
