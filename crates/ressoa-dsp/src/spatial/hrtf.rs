//! Respostas ao impulso da cabeça (HRIR) embutidas: MIT KEMAR, Gardner e Martin, MIT Media Lab, 1994.
//!
//! Os dados vêm de `tools/gerar-hrtf.py` (`crates/ressoa-dsp/data/hrtf-<taxa>.bin`): elevação 0°, equalização
//! de campo difuso, graves compensados, já na taxa do motor e com energia total 1 por ângulo. Só existem
//! medidas do lado direito (0° a 180°); o lado esquerdo é o espelho (orelhas trocadas).

/// Taxa do motor (`ressoa_win::stream::RATE`): a única embutida, porque o motor só processa a 48 kHz.
static DADOS_48K: &[u8] = include_bytes!("../../data/hrtf-48000.bin");

const MAGIA: &[u8; 4] = b"HRIR";
/// Magia, taxa (u32), taps (u16) e quantidade de ângulos (u16).
const CABECALHO: usize = 12;

/// Tabela de HRIR por azimute. Ângulo positivo = fonte à direita, 0° = à frente.
pub struct Table {
    taps: usize,
    angles: Vec<i16>,
    /// Por ângulo: `taps` amostras da orelha esquerda e `taps` da direita.
    data: Vec<f32>,
}

impl Table {
    /// Tabela embutida para a taxa `fs`; `None` se não houver dados nessa taxa.
    pub fn embedded(fs: f64) -> Option<Table> {
        if fs == 48_000.0 {
            Table::parse(DADOS_48K)
        } else {
            None
        }
    }

    /// Lê o formato gerado por `tools/gerar-hrtf.py`; `None` se o conteúdo não bater com o cabeçalho.
    pub fn parse(bytes: &[u8]) -> Option<Table> {
        let head = bytes.get(..CABECALHO)?;
        if &head[..4] != MAGIA {
            return None;
        }
        let taps = usize::from(u16::from_le_bytes([head[8], head[9]]));
        let n = usize::from(u16::from_le_bytes([head[10], head[11]]));
        let angles_end = CABECALHO + 2 * n;
        let floats = bytes.get(angles_end..)?;
        if taps == 0 || floats.len() != n * 2 * taps * 4 {
            return None;
        }
        let angles = bytes[CABECALHO..angles_end]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        let data = floats
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        Some(Table { taps, angles, data })
    }

    /// Amostras de cada resposta.
    pub fn taps(&self) -> usize {
        self.taps
    }

    /// Azimutes medidos (0° a 180°).
    pub fn angles(&self) -> &[i16] {
        &self.angles
    }

    /// `(orelha esquerda, orelha direita)` de uma fonte em `az` graus; ângulo negativo é o espelho do positivo.
    /// `None` se o ângulo (em módulo) não foi medido.
    pub fn pair(&self, az: i16) -> Option<(&[f32], &[f32])> {
        let magnitude = az.checked_abs()?;
        let i = self.angles.iter().position(|&a| a == magnitude)?;
        let both = &self.data[i * 2 * self.taps..][..2 * self.taps];
        let (left, right) = both.split_at(self.taps);
        Some(if az < 0 { (right, left) } else { (left, right) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn energy(h: &[f32]) -> f64 {
        h.iter().map(|&v| f64::from(v) * f64::from(v)).sum()
    }

    #[test]
    fn embedded_table_has_unit_energy_and_mirrors() {
        let t = Table::embedded(48_000.0).expect("dados de 48 kHz");
        assert_eq!(t.angles(), &[0, 15, 30, 110, 150, 180]);
        for &a in t.angles() {
            let (l, r) = t.pair(a).unwrap();
            assert!((energy(l) + energy(r) - 1.0).abs() < 1e-4, "ângulo {a}");
            let (ml, mr) = t.pair(-a).unwrap();
            assert_eq!((ml, mr), (r, l), "o espelho troca as orelhas em {a}°");
        }
    }

    #[test]
    fn ipsilateral_ear_is_louder_and_earlier() {
        let t = Table::embedded(48_000.0).unwrap();
        let (l, r) = t.pair(30).unwrap();
        assert!(
            energy(r) > 5.0 * energy(l),
            "orelha do lado da fonte mais forte"
        );
        let peak = |h: &[f32]| (0..h.len()).max_by(|&a, &b| h[a].abs().total_cmp(&h[b].abs()));
        assert!(peak(r) < peak(l), "e o som chega antes nela");
    }

    #[test]
    fn median_plane_has_identical_ears_and_unknown_angles_are_refused() {
        let t = Table::embedded(48_000.0).unwrap();
        for a in [0, 180] {
            let (l, r) = t.pair(a).unwrap();
            assert_eq!(l, r);
        }
        assert!(t.pair(45).is_none() && t.pair(i16::MIN).is_none());
        assert!(Table::embedded(44_100.0).is_none());
    }

    #[test]
    fn corrupt_data_is_rejected() {
        assert!(Table::parse(b"").is_none());
        assert!(Table::parse(b"XXXX00000000").is_none());
        assert!(Table::parse(&DADOS_48K[..DADOS_48K.len() - 4]).is_none());
        assert!(Table::parse(&DADOS_48K[..CABECALHO - 1]).is_none());
    }
}
