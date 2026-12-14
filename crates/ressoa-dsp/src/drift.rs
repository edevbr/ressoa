//! Controle de deriva entre relógios: PI sobre o nível do FIFO que alimenta o reamostrador.

/// Taxa de amostragem em que os ganhos foram calculados. Acima dela as constantes de tempo encolhem na
/// mesma proporção (96 kHz: 30 s).
const NOMINAL_FS: f64 = 48_000.0;
/// Constante de tempo (polo duplo) da malha fechada, em segundos. A deriva entre relógios é pequena e
/// constante; lenta, a malha não repassa à razão o ruído de medida do nível: com leituras a cada 10 ms e
/// pacotes de 10 ms, o dente de serra de 480 quadros é amostrado em aliasing (batimento lento de até
/// ±240 quadros) e o jitter faz um pacote entrar ou não entre duas leituras.
const LOOP_TIME_S: f64 = 60.0;
/// Constante de tempo do filtro passa-baixa aplicado ao nível medido. Remove o dente de serra dos pacotes
/// (10 ms) e o jitter, que de outra forma modulariam a razão a cada pacote.
const FILTER_TIME_S: f64 = 8.0;
/// Maior intervalo contado por `update`; evita que uma pausa longa vire um salto do integrador.
const MAX_DT_S: f64 = 1.0;

/// Ganho da planta: quadros por segundo de variação do nível por ppm de diferença entre os relógios.
const PLANT_GAIN: f64 = NOMINAL_FS * 1e-6;
/// Ganho proporcional, ppm por quadro de erro: `kp * PLANT_GAIN = 2 / LOOP_TIME_S`.
const KP_PPM: f64 = 2.0 / (LOOP_TIME_S * PLANT_GAIN);
/// Ganho integral, ppm por quadro de erro por segundo: `ki * PLANT_GAIN = 1 / LOOP_TIME_S²`.
const KI_PPM: f64 = 1.0 / (LOOP_TIME_S * LOOP_TIME_S * PLANT_GAIN);

/// Controlador PI que converte o nível do FIFO em uma razão de reamostragem.
///
/// O nível medido é filtrado (passa-baixa de 8 s). A razão devolvida é a que se passa a
/// [`crate::Resampler::process`]: quadros de entrada consumidos por quadro de saída. Nível acima do alvo
/// (o FIFO enche) devolve razão maior que 1, que consome entrada mais depressa; abaixo do alvo, menor que 1.
/// A saída fica limitada a `1 ± max_ppm`. A malha fechada tem polo duplo em 60 s a 48 kHz.
pub struct Drift {
    target: f64,
    max_ppm: f64,
    level: Option<f64>,
    /// Parcela integral, em ppm, limitada a `±max_ppm` (anti-windup).
    integral_ppm: f64,
    frozen: bool,
    ppm: f64,
}

impl Drift {
    /// `target_frames` é o nível desejado do FIFO; `max_ppm` o desvio máximo da razão (valor absoluto).
    pub fn new(target_frames: f64, max_ppm: f64) -> Drift {
        let max_ppm = if max_ppm.is_finite() {
            max_ppm.abs()
        } else {
            0.0
        };
        Drift {
            target: target_frames,
            max_ppm,
            level: None,
            integral_ppm: 0.0,
            frozen: false,
            ppm: 0.0,
        }
    }

    /// Atualiza com o nível atual do FIFO (`level_frames`) medido `dt_s` segundos depois da chamada
    /// anterior e devolve a razão a usar. Nível ou intervalo inválidos mantêm a razão anterior.
    /// Depois de [`Drift::freeze`], esta chamada só devolve a razão anterior, sem alterar o estado.
    pub fn update(&mut self, level_frames: f64, dt_s: f64) -> f64 {
        if !(level_frames.is_finite() && dt_s.is_finite() && dt_s > 0.0) {
            return self.ratio();
        }
        if self.frozen {
            self.frozen = false;
            return self.ratio();
        }
        let dt = dt_s.min(MAX_DT_S);
        let error = self.filter(level_frames, dt) - self.target;
        let step = KI_PPM * error * dt;
        self.integral_ppm = (self.integral_ppm + step).clamp(-self.max_ppm, self.max_ppm);
        self.ppm = (KP_PPM * error + self.integral_ppm).clamp(-self.max_ppm, self.max_ppm);
        self.ratio()
    }

    /// Mantém o último ratio na próxima `update` (por exemplo logo depois de um underrun ou de uma
    /// descontinuidade, para o evento não entrar no filtro nem no integrador). Vale uma só atualização;
    /// chamar a cada ciclo mantém o congelamento.
    pub fn freeze(&mut self) {
        self.frozen = true;
    }

    fn ratio(&self) -> f64 {
        1.0 + self.ppm * 1e-6
    }

    /// Passa-baixa de um polo; o primeiro valor inicializa o filtro.
    fn filter(&mut self, level: f64, dt: f64) -> f64 {
        let prev = self.level.unwrap_or(level);
        let alpha = 1.0 - (-dt / FILTER_TIME_S).exp();
        let next = prev + alpha * (level - prev);
        self.level = Some(next);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_target_the_ratio_is_one() {
        let mut d = Drift::new(960.0, 500.0);
        for _ in 0..100 {
            assert_eq!(d.update(960.0, 0.01), 1.0);
        }
    }

    #[test]
    fn full_fifo_raises_the_ratio_and_empty_lowers_it() {
        let mut d = Drift::new(960.0, 500.0);
        assert!(d.update(1200.0, 0.01) > 1.0);
        let mut d = Drift::new(960.0, 500.0);
        assert!(d.update(700.0, 0.01) < 1.0);
    }

    #[test]
    fn output_is_limited_to_max_ppm() {
        let mut d = Drift::new(960.0, 300.0);
        let mut r = 1.0;
        for _ in 0..10_000 {
            r = d.update(50_000.0, 0.01);
        }
        assert!((r - (1.0 + 300e-6)).abs() < 1e-12, "{r}");
    }

    #[test]
    fn freeze_holds_the_last_ratio_for_exactly_one_update() {
        let mut d = Drift::new(0.0, 500.0);
        let r = d.update(10.0, 0.01);
        d.freeze();
        assert_eq!(d.update(400.0, 0.5), r);
        assert!(d.update(400.0, 0.5) > r);
    }

    #[test]
    fn invalid_inputs_keep_the_previous_ratio() {
        let mut d = Drift::new(100.0, 500.0);
        let r = d.update(200.0, 0.01);
        assert_eq!(d.update(f64::NAN, 0.01), r);
        assert_eq!(d.update(200.0, -1.0), r);
        assert_eq!(d.update(200.0, f64::NAN), r);
    }
}
