//! Downmix multicanal para estéreo e ganhos do ChatMix.

use std::f32::consts::FRAC_1_SQRT_2;

/// Posição do Windows (`SPEAKER_*`) e como ela entra em (esquerda, direita), pela ITU-R BS.775 sem
/// normalização: frente em 0 dB, centro e surround em -3 dB, centro traseiro em -6 dB, LFE fora. Sem
/// normalizar, o estéreo de um jogo tocando num endpoint 7.1 passa inteiro (o downmix do Windows normaliza e
/// derruba esse som em 13,5 dB, medido); picos de conteúdo 7.1 cheio ficam para o limitador da saída.
const ROUTES: [(u32, f32, f32); 10] = [
    (0x1, 1.0, 0.0),                     // SPEAKER_FRONT_LEFT
    (0x2, 0.0, 1.0),                     // SPEAKER_FRONT_RIGHT
    (0x4, FRAC_1_SQRT_2, FRAC_1_SQRT_2), // SPEAKER_FRONT_CENTER
    (0x10, FRAC_1_SQRT_2, 0.0),          // SPEAKER_BACK_LEFT
    (0x20, 0.0, FRAC_1_SQRT_2),          // SPEAKER_BACK_RIGHT
    (0x40, 1.0, 0.0),                    // SPEAKER_FRONT_LEFT_OF_CENTER
    (0x80, 0.0, 1.0),                    // SPEAKER_FRONT_RIGHT_OF_CENTER
    (0x100, 0.5, 0.5),                   // SPEAKER_BACK_CENTER
    (0x200, FRAC_1_SQRT_2, 0.0),         // SPEAKER_SIDE_LEFT
    (0x400, 0.0, FRAC_1_SQRT_2),         // SPEAKER_SIDE_RIGHT
];

/// Máximo de canais de entrada (a máscara tem 32 bits).
const MAX_INPUT: usize = 32;

/// Matriz de downmix fixa de um formato de entrada; `process` não aloca.
pub struct Downmix {
    channels: usize,
    left: [f32; MAX_INPUT],
    right: [f32; MAX_INPUT],
}

impl Downmix {
    /// `channels` canais intercalados na ordem dos bits de `mask`, como no WASAPI. Se `mask` não tiver
    /// `channels` bits, assume mono = centro, estéreo = frente e, acima disso, só os dois primeiros canais.
    pub fn new(channels: usize, mask: u32) -> Downmix {
        let channels = channels.clamp(1, MAX_INPUT);
        let mask = if mask.count_ones() as usize == channels {
            mask
        } else if channels == 1 {
            0x4
        } else {
            0x3
        };
        let mut d = Downmix {
            channels,
            left: [0.0; MAX_INPUT],
            right: [0.0; MAX_INPUT],
        };
        let bits = (0..32).map(|i| 1u32 << i).filter(|b| mask & b != 0);
        for (ch, bit) in bits.take(channels).enumerate() {
            if let Some(&(_, l, r)) = ROUTES.iter().find(|r| r.0 == bit) {
                d.left[ch] = l;
                d.right[ch] = r;
            }
        }
        d
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Converte quadros de `input` para estéreo em `out`; processa o menor número de quadros dos dois.
    /// Devolve quantos quadros escreveu.
    pub fn process(&self, input: &[f32], out: &mut [f32]) -> usize {
        let (pairs, _) = out.as_chunks_mut::<2>();
        let mut n = 0;
        for (frame, o) in input.chunks_exact(self.channels).zip(pairs) {
            let (mut l, mut r) = (0.0, 0.0);
            for (i, &v) in frame.iter().enumerate() {
                l += v * self.left[i];
                r += v * self.right[i];
            }
            *o = [l, r];
            n += 1;
        }
        n
    }
}

/// Ganhos lineares `(game, chat)` do ChatMix para `balance` em -1 (só Game) a 1 (só Chat):
/// `s = 2b/(1+|b|)`, `game = clamp(1 - s, 0, 1)`, `chat = clamp(1 + s, 0, 1)`.
/// Valor não finito conta como 0 (centro); fora de -1..1 é preso.
pub fn chatmix_gains(balance: f64) -> (f64, f64) {
    let b = if balance.is_finite() {
        balance.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let s = 2.0 * b / (1.0 + b.abs());
    ((1.0 - s).clamp(0.0, 1.0), (1.0 + s).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_is_unity() {
        assert_eq!(chatmix_gains(0.0), (1.0, 1.0));
        assert_eq!(chatmix_gains(f64::NAN), (1.0, 1.0));
    }

    #[test]
    fn extremes_mute_one_side() {
        assert_eq!(chatmix_gains(1.0), (0.0, 1.0));
        assert_eq!(chatmix_gains(-1.0), (1.0, 0.0));
        assert_eq!(chatmix_gains(5.0), (0.0, 1.0));
    }

    #[test]
    fn stereo_content_in_a_7_1_stream_keeps_its_level() {
        // 7.1 (0x63F): FL FR FC LFE BL BR SL SR. Stereo game audio only fills FL and FR.
        let d = Downmix::new(8, 0x63F);
        let mut out = [0.0f32; 2];
        assert_eq!(
            d.process(&[0.5, -0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &mut out),
            1
        );
        assert_eq!(out, [0.5, -0.25]);
    }

    #[test]
    fn center_and_surrounds_enter_at_minus_3_db_and_lfe_is_dropped() {
        let d = Downmix::new(8, 0x63F);
        let mut out = [0.0f32; 2];
        d.process(&[0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0], &mut out);
        assert!((out[0] - FRAC_1_SQRT_2).abs() < 1e-6 && out[0] == out[1]);
        d.process(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0], &mut out);
        assert_eq!(out, [FRAC_1_SQRT_2, 0.0]);
    }

    #[test]
    fn stereo_passthrough_is_exact_and_bad_mask_falls_back_to_first_two() {
        let mut out = [0.0f32; 4];
        Downmix::new(2, 0x3).process(&[0.25, -0.5, 0.75, 1.0], &mut out);
        assert_eq!(out, [0.25, -0.5, 0.75, 1.0]);
        let mut two = [0.0f32; 2];
        Downmix::new(4, 0).process(&[0.5, 0.25, 9.0, 9.0], &mut two);
        assert_eq!(two, [0.5, 0.25]);
    }
}
