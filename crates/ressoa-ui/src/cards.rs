//! Dados de apresentação dos cartões de preset: iniciais, cor derivada do nome, busca sem acento.

use egui::Color32;

/// Até duas iniciais maiúsculas das primeiras palavras com letra ou número.
pub fn initials(name: &str) -> String {
    let letters: String = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".to_owned()
    } else {
        letters
    }
}

fn fnv1a(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// Matiz (0..360) estável derivado do nome.
pub fn hue(name: &str) -> f32 {
    (fnv1a(name) % 360) as f32
}

fn hsl(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

/// Fundo escuro do cartão sem imagem.
pub fn card_fill(name: &str) -> Color32 {
    hsl(hue(name), 0.30, 0.22)
}

/// Cor clara para as iniciais sobre `card_fill`.
pub fn card_ink(name: &str) -> Color32 {
    hsl(hue(name), 0.55, 0.78)
}

fn fold_char(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    }
}

/// Minúsculas e sem acento, para busca.
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(fold_char)
        .collect()
}

/// Todas as palavras da busca (já em `fold`) aparecem em `haystack` (também em `fold`).
pub fn matches_query(haystack: &str, query_folded: &str) -> bool {
    query_folded
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_use_first_two_words() {
        assert_eq!(initials("Escape from Tarkov: Arena"), "EF");
        assert_eq!(initials("valorant"), "V");
        assert_eq!(initials("  "), "?");
        assert_eq!(initials("Ação Total"), "AT");
    }

    #[test]
    fn hue_is_stable_and_bounded() {
        assert_eq!(hue("Apex"), hue("Apex"));
        assert!(hue("Apex") < 360.0);
        assert_ne!(card_fill("Apex"), card_fill("Fortnite"));
    }

    #[test]
    fn search_ignores_case_and_accents() {
        let hay = fold("Escape from Tarkov: Arena");
        assert!(matches_query(&hay, &fold("TARKOV arena")));
        assert!(!matches_query(&hay, &fold("valorant")));
        assert!(matches_query(&fold("Mídia Ação"), &fold("midia acao")));
        assert!(matches_query(&hay, ""));
    }
}
