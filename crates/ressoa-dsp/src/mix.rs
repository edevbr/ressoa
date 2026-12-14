//! Ganhos do ChatMix.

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
}
