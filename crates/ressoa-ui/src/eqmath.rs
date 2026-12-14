//! Matemática do equalizador na interface: eixos do gráfico, soma da curva e regras de arraste.
//! Constantes de visualização iguais às do Sonar (docs/parts/C-ui-funcionalidades.md §4.2).

use egui::{pos2, Pos2, Rect};
use ressoa_config::{EqBand, FilterKind, Sound};
use ressoa_dsp::{band_response_db, boosts, Band, Kind};

pub const FS: f64 = 48_000.0;
pub const F_MIN: f64 = 20.0;
pub const F_MAX: f64 = 20_000.0;
pub const GAIN_MAX: f64 = 12.0;
pub const Q_MIN: f64 = 0.5;
pub const Q_MAX: f64 = 10.0;
/// Frequência visível nas pontas do gráfico (um pouco além de 20 Hz e 20 kHz, para as alças não ficarem coladas na borda).
const F_VIS_MIN: f64 = 50.0 / 3.0;
const F_VIS_MAX: f64 = 24_000.0;
/// Janela vertical visível em dB (a edição vai até ±12 dB).
pub const DB_VIS: f64 = 13.75;

pub const FREQ_GRID: [f64; 10] = [
    20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0,
];
pub const DB_GRID: [f64; 5] = [-12.0, -6.0, 0.0, 6.0, 12.0];

pub const KINDS: [FilterKind; 6] = [
    FilterKind::PeakingEQ,
    FilterKind::LowShelving,
    FilterKind::HighShelving,
    FilterKind::LowPass,
    FilterKind::HighPass,
    FilterKind::NotchFilter,
];

pub fn kind_label(kind: FilterKind) -> &'static str {
    match kind {
        FilterKind::PeakingEQ => "Pico",
        FilterKind::LowShelving => "Prateleira grave",
        FilterKind::HighShelving => "Prateleira aguda",
        FilterKind::LowPass => "Passa-baixas",
        FilterKind::HighPass => "Passa-altas",
        FilterKind::NotchFilter => "Rejeita-faixa",
    }
}

/// Tipos em que o ganho não participa da resposta.
pub fn is_gainless(kind: FilterKind) -> bool {
    matches!(
        kind,
        FilterKind::LowPass | FilterKind::HighPass | FilterKind::NotchFilter
    )
}

fn dsp_kind(kind: FilterKind) -> Kind {
    match kind {
        FilterKind::PeakingEQ => Kind::Peaking,
        FilterKind::LowShelving => Kind::LowShelf,
        FilterKind::HighShelving => Kind::HighShelf,
        FilterKind::LowPass => Kind::LowPass,
        FilterKind::HighPass => Kind::HighPass,
        FilterKind::NotchFilter => Kind::Notch,
    }
}

fn dsp_band(b: &EqBand) -> Band {
    Band {
        kind: dsp_kind(b.kind),
        f0: b.freq_hz,
        gain_db: b.gain_db,
        q: b.q,
    }
}

/// Bandas que formam a curva: as ligadas (se o EQ estiver ligado) mais Graves, Voz e Agudos.
pub fn curve_bands(sound: &Sound) -> Vec<Band> {
    let mut out: Vec<Band> = Vec::with_capacity(sound.eq.len() + 3);
    if sound.eq_enabled {
        out.extend(sound.eq.iter().filter(|b| b.enabled).map(dsp_band));
    }
    out.extend(boosts(sound.bass_db, sound.voice_db, sound.treble_db));
    out
}

/// Resposta total em dB na frequência `f`.
pub fn total_db(bands: &[Band], f: f64) -> f64 {
    bands.iter().map(|b| band_response_db(b, FS, f)).sum()
}

/// Eixos do gráfico: converte entre frequência e dB e pixels dentro de `rect`.
#[derive(Clone, Copy)]
pub struct Axes {
    pub rect: Rect,
}

impl Axes {
    pub fn x_of(&self, f: f64) -> f32 {
        let t = (f.ln() - F_VIS_MIN.ln()) / (F_VIS_MAX.ln() - F_VIS_MIN.ln());
        self.rect.left() + t as f32 * self.rect.width()
    }

    pub fn f_of(&self, x: f32) -> f64 {
        let t = f64::from((x - self.rect.left()) / self.rect.width());
        (F_VIS_MIN.ln() + t * (F_VIS_MAX.ln() - F_VIS_MIN.ln())).exp()
    }

    pub fn y_of(&self, db: f64) -> f32 {
        let t = (db + DB_VIS) / (2.0 * DB_VIS);
        self.rect.bottom() - t as f32 * self.rect.height()
    }

    pub fn db_of(&self, y: f32) -> f64 {
        let t = f64::from((self.rect.bottom() - y) / self.rect.height());
        t * 2.0 * DB_VIS - DB_VIS
    }

    /// Posição da alça de uma banda: frequência no eixo x, ganho no y (nos tipos sem ganho, sobre a linha de 0 dB).
    pub fn handle_pos(&self, b: &EqBand) -> Pos2 {
        let gain = if is_gainless(b.kind) { 0.0 } else { b.gain_db };
        pos2(self.x_of(b.freq_hz), self.y_of(gain))
    }

    /// Pontos da curva, um a cada 2 pixels, presos à altura do gráfico.
    pub fn curve_points(&self, bands: &[Band]) -> Vec<Pos2> {
        let n = ((self.rect.width() / 2.0) as usize).max(2);
        (0..n)
            .map(|i| {
                let x = self.rect.left() + self.rect.width() * i as f32 / (n - 1) as f32;
                let y = self.y_of(total_db(bands, self.f_of(x)));
                pos2(x, y.clamp(self.rect.top(), self.rect.bottom()))
            })
            .collect()
    }
}

/// Aplica o arraste de uma alça: muda a frequência e, nos tipos com ganho, o ganho.
pub fn drag_band(band: &mut EqBand, axes: &Axes, pointer: Pos2) {
    band.freq_hz = axes.f_of(pointer.x).clamp(F_MIN, F_MAX);
    if !is_gainless(band.kind) {
        band.gain_db = axes.db_of(pointer.y).clamp(-GAIN_MAX, GAIN_MAX);
    }
}

/// Novo Q depois de girar a roda do mouse (`scroll` em pontos; para cima aumenta o Q).
pub fn q_after_scroll(q: f64, scroll: f32) -> f64 {
    (q * (f64::from(scroll) * 0.003).exp()).clamp(Q_MIN, Q_MAX)
}

/// Primeira banda desligada, para a duplo clique no gráfico.
pub fn first_free_band(sound: &Sound) -> Option<usize> {
    sound.eq.iter().position(|b| !b.enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    fn axes() -> Axes {
        Axes {
            rect: Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 300.0)),
        }
    }

    #[test]
    fn frequency_axis_round_trips() {
        let a = axes();
        for f in [20.0, 100.0, 1000.0, 20_000.0] {
            let back = a.f_of(a.x_of(f));
            assert!((back - f).abs() / f < 1e-4, "{f} -> {back}");
        }
        assert!(a.x_of(20.0) > a.rect.left());
        assert!(a.x_of(20_000.0) < a.rect.right());
    }

    #[test]
    fn gain_axis_is_centered_on_zero() {
        let a = axes();
        assert!((a.y_of(0.0) - a.rect.center().y).abs() < 0.01);
        assert!((a.db_of(a.y_of(7.5)) - 7.5).abs() < 1e-4);
        assert!(a.y_of(12.0) > a.rect.top());
    }

    fn band(kind: FilterKind) -> EqBand {
        EqBand {
            enabled: true,
            kind,
            freq_hz: 1000.0,
            gain_db: 3.0,
            q: 1.0,
        }
    }

    #[test]
    fn drag_clamps_and_keeps_gain_for_gainless_kinds() {
        let a = axes();
        let mut peak = band(FilterKind::PeakingEQ);
        drag_band(
            &mut peak,
            &a,
            pos2(a.rect.right() + 500.0, a.rect.top() - 500.0),
        );
        assert_eq!(peak.freq_hz, F_MAX);
        assert_eq!(peak.gain_db, GAIN_MAX);
        let mut hp = band(FilterKind::HighPass);
        drag_band(&mut hp, &a, pos2(a.x_of(80.0), a.rect.top()));
        assert!((hp.freq_hz - 80.0).abs() < 0.1);
        assert_eq!(hp.gain_db, 3.0);
    }

    #[test]
    fn q_wheel_is_bounded_and_directional() {
        assert!(q_after_scroll(1.0, 50.0) > 1.0);
        assert!(q_after_scroll(1.0, -50.0) < 1.0);
        assert_eq!(q_after_scroll(9.9, 5000.0), Q_MAX);
        assert_eq!(q_after_scroll(0.6, -5000.0), Q_MIN);
    }

    #[test]
    fn handle_of_gainless_band_sits_on_zero_line() {
        let a = axes();
        let p = a.handle_pos(&band(FilterKind::NotchFilter));
        assert!((p.y - a.y_of(0.0)).abs() < 1e-3);
    }

    #[test]
    fn first_free_band_skips_enabled() {
        let mut s = Sound::flat();
        assert_eq!(first_free_band(&s), None);
        s.eq[4].enabled = false;
        assert_eq!(first_free_band(&s), Some(4));
    }
}
