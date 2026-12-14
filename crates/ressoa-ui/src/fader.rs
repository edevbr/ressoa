//! Matemática do fader: curso (0..1) para valor e de volta, trava magnética em 100%, passos de teclado e roda,
//! e a divisão do valor entre volume do endpoint do Windows (até 100%) e reforço do Ressoa (acima de 100%).
//!
//! Escala de reforço (canais e microfone, 0% a 400%): até a unidade (75% do curso) o valor é linear, de 0 a 100%,
//! como o Windows e o Sonar; acima, cresce de forma exponencial: 100%, 200% no meio da zona de reforço, 400% no topo.
//! Escala unitária (Fone, 0% a 100%): linear em todo o curso.

/// Fração do curso em que o valor chega a 100% na escala de reforço.
pub const UNITY_POS: f32 = 0.75;
/// Ganho máximo da escala de reforço (400%).
pub const MAX_BOOST: f32 = 4.0;
/// Distância ao 100%, em fração do curso, dentro da qual o arraste gruda.
pub const MAGNET: f32 = 0.015;

const STEP_BELOW: f32 = 0.01;
const STEP_ABOVE: f32 = 0.05;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scale {
    /// 0% a 400%, com zona de reforço acima de 100%.
    Boost,
    /// 0% a 100%.
    Unity,
}

impl Scale {
    pub fn max(self) -> f32 {
        match self {
            Scale::Boost => MAX_BOOST,
            Scale::Unity => 1.0,
        }
    }

    /// Valores marcados na escala, do menor ao maior.
    pub fn marks(self) -> &'static [f32] {
        match self {
            Scale::Boost => &[0.0, 0.5, 1.0, 2.0, 4.0],
            Scale::Unity => &[0.0, 0.25, 0.5, 0.75, 1.0],
        }
    }

    /// Posição no curso (0..1) de um valor.
    pub fn pos(self, value: f32) -> f32 {
        let v = value.clamp(0.0, self.max());
        match self {
            Scale::Unity => v,
            Scale::Boost if v <= 1.0 => v * UNITY_POS,
            Scale::Boost => UNITY_POS + (1.0 - UNITY_POS) * v.log(MAX_BOOST),
        }
    }

    /// Valor de uma posição no curso, arredondado a 1%.
    pub fn value(self, pos: f32) -> f32 {
        let p = pos.clamp(0.0, 1.0);
        let v = match self {
            Scale::Unity => p,
            Scale::Boost if p <= UNITY_POS => p / UNITY_POS,
            Scale::Boost => MAX_BOOST.powf((p - UNITY_POS) / (1.0 - UNITY_POS)),
        };
        round_pct(v).clamp(0.0, self.max())
    }

    /// Trava magnética: perto da marca de 100% o curso gruda nela. A escala unitária não tem zona de reforço.
    pub fn magnet(self, pos: f32) -> f32 {
        if self == Scale::Boost && (pos - UNITY_POS).abs() <= MAGNET {
            UNITY_POS
        } else {
            pos
        }
    }

    /// Valor depois de `notches` passos (positivos sobem): 1 ponto percentual até 100%, 5 acima. Para em 100% ao cruzá-lo.
    pub fn nudge(self, value: f32, notches: i32) -> f32 {
        let mut v = value.clamp(0.0, self.max());
        for _ in 0..notches.unsigned_abs() {
            v = if notches > 0 {
                self.step_up(v)
            } else {
                self.step_down(v)
            };
        }
        round_pct(v).clamp(0.0, self.max())
    }

    fn step_up(self, v: f32) -> f32 {
        match self {
            Scale::Boost if v >= 1.0 => (v + STEP_ABOVE).min(MAX_BOOST),
            Scale::Boost => (v + STEP_BELOW).min(1.0),
            Scale::Unity => (v + STEP_BELOW).min(1.0),
        }
    }

    fn step_down(self, v: f32) -> f32 {
        match self {
            Scale::Boost if v > 1.0 => (v - STEP_ABOVE).max(1.0),
            _ => (v - STEP_BELOW).max(0.0),
        }
    }
}

fn round_pct(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// Divide o valor mostrado entre volume do endpoint e reforço: até 100% só o volume, acima só o reforço.
pub fn split(value: f32) -> (f32, f32) {
    if value <= 1.0 {
        (value.max(0.0), 1.0)
    } else {
        (1.0, value.min(MAX_BOOST))
    }
}

/// O que gravar para o fader chegar a um valor: só o que mudou em relação ao estado atual.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Plan {
    /// Novo volume do endpoint do Windows.
    pub endpoint: Option<f32>,
    /// Novo reforço na configuração.
    pub boost: Option<f32>,
}

const SAME: f32 = 1e-4;

/// Plano para levar o fader ao `value`. Sem `boostable` (o Fone) o valor fica limitado a 100% e não há reforço.
pub fn plan(value: f32, boostable: bool, now: (f32, f32)) -> Plan {
    let (endpoint, boost) = if boostable {
        split(value)
    } else {
        (value.clamp(0.0, 1.0), 1.0)
    };
    let differs = |a: f32, b: f32| (a - b).abs() > SAME;
    Plan {
        endpoint: differs(now.0, endpoint).then_some(endpoint),
        boost: (boostable && differs(now.1, boost)).then_some(boost),
    }
}

/// Valor mostrado a partir do volume do endpoint e do reforço.
pub fn combine(endpoint: f32, boost: f32) -> f32 {
    endpoint * boost.max(1.0)
}

/// Ganho em dB de um valor linear (acima de 100% é positivo).
pub fn gain_db(value: f32) -> f32 {
    20.0 * value.max(f32::MIN_POSITIVE).log10()
}

/// Porcentagem inteira de um valor linear.
pub fn percent(value: f32) -> i32 {
    (value * 100.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    #[test]
    fn boost_position_to_value_anchors() {
        assert_eq!(Scale::Boost.value(0.0), 0.0);
        assert_eq!(Scale::Boost.value(UNITY_POS), 1.0);
        assert_eq!(Scale::Boost.value(1.0), MAX_BOOST);
        let middle = UNITY_POS + (1.0 - UNITY_POS) / 2.0;
        assert_eq!(Scale::Boost.value(middle), 2.0);
        assert_eq!(Scale::Boost.value(UNITY_POS / 2.0), 0.5);
    }

    #[test]
    fn boost_value_to_position_anchors() {
        assert!((Scale::Boost.pos(0.0)).abs() < EPS);
        assert!((Scale::Boost.pos(1.0) - UNITY_POS).abs() < EPS);
        assert!((Scale::Boost.pos(4.0) - 1.0).abs() < EPS);
        assert!((Scale::Boost.pos(2.0) - (UNITY_POS + (1.0 - UNITY_POS) / 2.0)).abs() < EPS);
        assert!(
            (Scale::Boost.pos(9.0) - 1.0).abs() < EPS,
            "acima do máximo prende no topo"
        );
    }

    #[test]
    fn round_trip_is_stable_in_whole_percent() {
        for scale in [Scale::Boost, Scale::Unity] {
            for pct in 0..=(scale.max() * 100.0) as i32 {
                let v = pct as f32 / 100.0;
                let back = scale.value(scale.pos(v));
                assert!((back - v).abs() <= 0.0101, "{scale:?} {pct}%: {back}");
            }
        }
    }

    #[test]
    fn unity_scale_is_linear() {
        assert_eq!(Scale::Unity.value(0.37), 0.37);
        assert!((Scale::Unity.pos(0.5) - 0.5).abs() < EPS);
        assert_eq!(Scale::Unity.value(2.0), 1.0);
    }

    #[test]
    fn magnet_snaps_only_near_unity() {
        assert_eq!(Scale::Boost.magnet(UNITY_POS + 0.014), UNITY_POS);
        assert_eq!(Scale::Boost.magnet(UNITY_POS - 0.014), UNITY_POS);
        assert_eq!(Scale::Boost.magnet(UNITY_POS + 0.02), UNITY_POS + 0.02);
        assert_eq!(Scale::Boost.magnet(0.2), 0.2);
        assert_eq!(Scale::Unity.magnet(0.75), 0.75);
        assert_eq!(Scale::Unity.magnet(0.995), 0.995);
    }

    #[test]
    fn nudge_uses_one_point_below_and_five_above() {
        assert_eq!(Scale::Boost.nudge(0.50, 1), 0.51);
        assert_eq!(Scale::Boost.nudge(0.50, -1), 0.49);
        assert_eq!(Scale::Boost.nudge(1.00, 1), 1.05);
        assert_eq!(Scale::Boost.nudge(1.20, -1), 1.15);
        assert_eq!(Scale::Boost.nudge(1.00, -1), 0.99);
    }

    #[test]
    fn nudge_stops_at_unity_when_crossing() {
        assert_eq!(Scale::Boost.nudge(0.995, 1), 1.0);
        assert_eq!(Scale::Boost.nudge(1.03, -1), 1.0);
        assert_eq!(Scale::Boost.nudge(0.97, 3), 1.0);
    }

    #[test]
    fn nudge_is_bounded() {
        assert_eq!(Scale::Boost.nudge(3.98, 5), MAX_BOOST);
        assert_eq!(Scale::Boost.nudge(0.02, -5), 0.0);
        assert_eq!(Scale::Unity.nudge(0.99, 4), 1.0);
        assert_eq!(Scale::Unity.nudge(0.4, -1), 0.39);
    }

    #[test]
    fn split_sends_boost_only_above_unity() {
        assert_eq!(split(0.4), (0.4, 1.0));
        assert_eq!(split(1.0), (1.0, 1.0));
        assert_eq!(split(2.5), (1.0, 2.5));
        assert_eq!(split(9.0), (1.0, MAX_BOOST));
        assert_eq!(split(-1.0), (0.0, 1.0));
    }

    #[test]
    fn split_and_combine_round_trip_across_unity() {
        for pct in [0, 1, 50, 99, 100, 101, 150, 399, 400] {
            let v = pct as f32 / 100.0;
            let (endpoint, boost) = split(v);
            assert!((combine(endpoint, boost) - v).abs() < EPS, "{pct}%");
            assert!(endpoint <= 1.0 && (1.0..=MAX_BOOST).contains(&boost));
        }
        assert_eq!(combine(0.5, 0.2), 0.5, "reforço inválido vira 1");
    }

    #[test]
    fn plan_crossing_unity_upwards_sets_endpoint_to_one_and_the_boost() {
        let p = plan(1.5, true, (0.8, 1.0));
        assert_eq!(
            p,
            Plan {
                endpoint: Some(1.0),
                boost: Some(1.5)
            }
        );
    }

    #[test]
    fn plan_crossing_unity_downwards_clears_the_boost() {
        let p = plan(0.6, true, (1.0, 1.5));
        assert_eq!(
            p,
            Plan {
                endpoint: Some(0.6),
                boost: Some(1.0)
            }
        );
    }

    #[test]
    fn plan_inside_the_boost_zone_leaves_the_endpoint_alone() {
        assert_eq!(
            plan(2.0, true, (1.0, 1.5)),
            Plan {
                endpoint: None,
                boost: Some(2.0)
            }
        );
        assert_eq!(plan(1.5, true, (1.0, 1.5)), Plan::default());
    }

    #[test]
    fn plan_below_unity_only_touches_the_endpoint() {
        assert_eq!(
            plan(0.4, true, (0.5, 1.0)),
            Plan {
                endpoint: Some(0.4),
                boost: None
            }
        );
    }

    #[test]
    fn plan_for_the_headphone_never_boosts_and_clamps() {
        assert_eq!(
            plan(0.7, false, (0.9, 1.0)),
            Plan {
                endpoint: Some(0.7),
                boost: None
            }
        );
        assert_eq!(
            plan(3.0, false, (0.9, 1.0)),
            Plan {
                endpoint: Some(1.0),
                boost: None
            }
        );
        assert_eq!(plan(1.0, false, (1.0, 1.0)), Plan::default());
    }

    #[test]
    fn gain_and_percent_readouts() {
        assert!((gain_db(2.0) - 6.0206).abs() < 1e-3);
        assert!((gain_db(4.0) - 12.0412).abs() < 1e-3);
        assert!(gain_db(1.0).abs() < EPS);
        assert_eq!(percent(1.2349), 123);
        assert_eq!(percent(0.0), 0);
    }

    #[test]
    fn marks_are_inside_the_scale() {
        for scale in [Scale::Boost, Scale::Unity] {
            let marks = scale.marks();
            assert!(marks.windows(2).all(|w| w[0] < w[1]));
            assert_eq!(*marks.last().unwrap_or(&0.0), scale.max());
        }
    }
}
