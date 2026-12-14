//! Formatação e leitura de números no padrão pt-BR (vírgula decimal, sinal de menos tipográfico).

const MINUS: char = '\u{2212}';

/// Número com `decimals` casas e vírgula decimal.
pub fn dec(v: f64, decimals: usize) -> String {
    format!("{v:.decimals$}").replace('.', ",")
}

/// Número com sinal explícito: `+3,0`, `0,0`, `−2,5`.
pub fn signed(v: f64, decimals: usize) -> String {
    let text = dec(v.abs(), decimals);
    let zero = text.chars().all(|c| matches!(c, '0' | ','));
    if zero {
        text
    } else if v < 0.0 {
        format!("{MINUS}{text}")
    } else {
        format!("+{text}")
    }
}

/// Ganho em decibéis: `+3,0 dB`.
pub fn db(v: f64) -> String {
    format!("{} dB", signed(v, 1))
}

/// Frequência: `250 Hz`, `1 kHz`, `1,25 kHz`.
pub fn freq(hz: f64) -> String {
    if hz >= 1000.0 {
        let k = dec(hz / 1000.0, 2);
        let k = k.trim_end_matches('0').trim_end_matches(',');
        return format!("{k} kHz");
    }
    if (hz - hz.round()).abs() < 0.05 {
        format!("{} Hz", dec(hz, 0))
    } else {
        format!("{} Hz", dec(hz, 1))
    }
}

/// Porcentagem inteira de um escalar 0..1: `72%`.
pub fn percent(v: f32) -> String {
    format!("{}%", (v.clamp(0.0, 1.0) * 100.0).round() as i32)
}

fn plain_number(text: &str) -> Option<f64> {
    let cleaned: String = text
        .trim()
        .chars()
        .map(|c| match c {
            ',' => '.',
            MINUS => '-',
            other => other,
        })
        .filter(|c| !c.is_whitespace())
        .collect();
    cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Lê um ganho: aceita `+3,5`, `-2.5 dB`, `−2`.
pub fn parse_db(text: &str) -> Option<f64> {
    let lower = text.trim().to_lowercase();
    plain_number(lower.trim_end_matches("db"))
}

/// Lê uma frequência: aceita `250`, `250 Hz`, `1,5k`, `1.5 kHz`.
pub fn parse_freq(text: &str) -> Option<f64> {
    let lower = text.trim().to_lowercase();
    let without_hz = lower.strip_suffix("hz").unwrap_or(&lower);
    match without_hz.trim().strip_suffix('k') {
        Some(k) => plain_number(k).map(|v| v * 1000.0),
        None => plain_number(without_hz),
    }
}

/// Lê um fator Q: aceita `0,707` e `0.707`.
pub fn parse_q(text: &str) -> Option<f64> {
    plain_number(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_gain_with_sign_and_comma() {
        assert_eq!(db(3.0), "+3,0 dB");
        assert_eq!(db(-2.54), "\u{2212}2,5 dB");
        assert_eq!(db(0.0), "0,0 dB");
        assert_eq!(db(-0.01), "0,0 dB");
    }

    #[test]
    fn formats_frequency() {
        assert_eq!(freq(250.0), "250 Hz");
        assert_eq!(freq(31.5), "31,5 Hz");
        assert_eq!(freq(1000.0), "1 kHz");
        assert_eq!(freq(1250.0), "1,25 kHz");
        assert_eq!(freq(16000.0), "16 kHz");
    }

    #[test]
    fn parses_user_input() {
        assert_eq!(parse_db("+3,5"), Some(3.5));
        assert_eq!(parse_db("-2.5 dB"), Some(-2.5));
        assert_eq!(parse_db("\u{2212}2"), Some(-2.0));
        assert_eq!(parse_freq("250 Hz"), Some(250.0));
        assert_eq!(parse_freq("1,5k"), Some(1500.0));
        assert_eq!(parse_freq("2 kHz"), Some(2000.0));
        assert_eq!(parse_q("0,707"), Some(0.707));
        assert_eq!(parse_q("abc"), None);
    }

    #[test]
    fn formats_percent() {
        assert_eq!(percent(0.724), "72%");
        assert_eq!(percent(1.5), "100%");
    }
}
