//! Geometria da tela única: colunas, linhas, blocos do Destino, gaveta e pontos dos cabos. Só `Rect`s e números, para
//! testar sem janela. As medidas vêm do mockup aprovado (janela de 1280 px e de 1040 px) e se ajustam à área recebida.

use egui::{pos2, vec2, Pos2, Rect};

/// Linhas do diagrama: Jogo, Chat, Mídia, Aux e Microfone.
pub const ROWS: usize = 5;
/// Abaixo desta largura a lista de fones sai do Destino e vira o botão "Fones de saída".
pub const NARROW_BELOW: f32 = 1200.0;
/// Altura da área a partir da qual as linhas ganham a forma alta (com escala e medidor grande).
pub const TALL_FROM: f32 = 738.0;
/// Topo fixo da gaveta aberta, contado a partir do topo da área.
pub const DRAWER_TOP: f32 = 442.0;

const BAR_H: f32 = 54.0;
const BAR_GAP: f32 = 8.0;
const MAX_SCALE: f32 = 1.5;
const PILL_H: f32 = 26.0;
const LEGEND_H: f32 = 36.0;
const WIDE: Table = Table {
    base: 1280.0,
    cols: [
        (20.0, 200.0),
        (264.0, 256.0),
        (564.0, 234.0),
        (842.0, 418.0),
    ],
};
const NARROW: Table = Table {
    base: 1040.0,
    cols: [
        (16.0, 196.0),
        (242.0, 206.0),
        (478.0, 214.0),
        (726.0, 298.0),
    ],
};

/// Colunas (início e largura) de uma janela de largura `base`.
struct Table {
    base: f32,
    cols: [(f32, f32); 4],
}

/// Um trecho horizontal de cabo: de `x0` a `x1`, na altura `y`. As pontas são os centros dos conectores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

impl Seg {
    fn new(x0: f32, x1: f32, y: f32) -> Seg {
        Seg { x0, x1, y }
    }

    pub fn mid(&self) -> Pos2 {
        pos2((self.x0 + self.x1) / 2.0, self.y)
    }
}

/// Os três trechos de uma linha, da Origem até a mistura: Origem a Tratamento, Tratamento a Mistura e Mistura ao barramento
/// (ou, no Microfone, ao microfone virtual).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    pub origin_treat: Seg,
    pub treat_mix: Seg,
    pub mix_out: Seg,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cables {
    pub lanes: [Lane; ROWS],
    pub bus_x: f32,
    /// Do centro da linha Jogo ao da linha Aux.
    pub bus_y: (f32, f32),
    /// Do barramento ao bloco do Fone.
    pub tap: Seg,
    /// Cabo grosso do Fone até a lista de fones (a saída exclusiva); o cadeado fica no meio.
    pub pipe: Seg,
    /// Ponta do cabo tracejado da transmissão de tela (no bloco) e a altura em que ele sobe até o fone.
    pub capture: (Pos2, f32),
    /// Da saída do microfone virtual até os apps; a entrada do microfone virtual é `lanes[4].mix_out`.
    pub voices: Seg,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlowLayout {
    pub narrow: bool,
    /// Linhas baixas (gaveta aberta ou janela curta): sem escala nos volumes e sem legenda.
    pub dense: bool,
    pub heads: [Rect; 4],
    pub origin: [Rect; ROWS],
    pub treat: [Rect; ROWS],
    pub mix: [Rect; ROWS],
    pub chatmix: Rect,
    pub phones: Rect,
    /// Lista de fones: só na janela larga.
    pub list: Option<Rect>,
    /// Bloco do fone no lugar da lista: só na janela estreita.
    pub term: Option<Rect>,
    pub protect: Rect,
    pub capture: Rect,
    pub legend: Option<Rect>,
    pub vmic: Rect,
    pub voices: Rect,
    /// Faixa tracejada com os atalhos (gaveta fechada).
    pub bar: Option<Rect>,
    /// Gaveta aberta.
    pub drawer: Option<Rect>,
    pub cables: Cables,
}

/// Posições verticais das linhas.
struct Rows {
    head: f32,
    top: f32,
    pitch: f32,
    h: f32,
}

fn rows_geometry(top: f32, height: f32, dense: bool) -> Rows {
    if dense {
        return Rows {
            head: top + 6.0,
            top: top + 44.0,
            pitch: 80.0,
            h: 70.0,
        };
    }
    let k = ((height - TALL_FROM) / 5.0).clamp(0.0, 20.0);
    Rows {
        head: top + 10.0,
        top: top + 64.0,
        pitch: 116.0 + k,
        h: 104.0 + k,
    }
}

/// Retângulos das quatro colunas na altura `y`, com a altura `h`.
fn column_rects(avail: Rect, narrow: bool) -> [(f32, f32); 4] {
    let table = if narrow { &NARROW } else { &WIDE };
    let scale = (avail.width() / table.base).min(MAX_SCALE);
    let offset = avail.left() + (avail.width() - table.base * scale) / 2.0;
    table.cols.map(|(x, w)| (offset + x * scale, w * scale))
}

fn band(cols: &[(f32, f32); 4], col: usize, y: f32, h: f32) -> Rect {
    let (x, w) = cols[col];
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

/// Blocos do Destino e a posição dos cabos que dependem deles.
struct Dest {
    phones: Rect,
    list: Option<Rect>,
    term: Option<Rect>,
    protect: Rect,
    capture: Rect,
    legend: Option<Rect>,
    vmic: Rect,
    voices: Rect,
    /// Altura do cabo do fone (alinhada ao volume do bloco).
    pipe_y: f32,
}

/// Altura do trilho do volume do Fone, contada do topo do bloco, e a do cabo grosso: são a mesma.
pub fn phones_slider_dy(dense: bool) -> f32 {
    if dense {
        52.0
    } else {
        82.0
    }
}

fn dest_blocks(x: (f32, f32), rows: &Rows, narrow: bool, dense: bool) -> Dest {
    let (x0, w) = x;
    let right = x0 + w;
    let row = |i: usize| rows.top + rows.pitch * i as f32;
    let row_bottom = |i: usize| row(i) + rows.h;
    let (phones_w, protect_w, vmic_w) = if narrow {
        (170.0, 189.0, 166.0)
    } else {
        (130.0, 145.0, 190.0)
    };
    // Na janela estreita o botão "Fones de saída" ocupa uma faixa a mais dentro do bloco do Fone.
    let phones_bottom = if dense {
        row_bottom(1) + if narrow { 64.0 } else { 40.0 }
    } else {
        row_bottom(1) + 30.0
    };
    let phones = Rect::from_min_max(pos2(x0, row(0)), pos2(x0 + phones_w, phones_bottom));
    let protect_top = phones.bottom() + if dense { 12.0 } else { 16.0 };
    // Fora do modo baixo a legenda ocupa o pé da coluna: o texto da proteção termina acima dela.
    let protect_bottom = if dense {
        row_bottom(3)
    } else {
        row_bottom(3) - LEGEND_H - 8.0
    };
    let protect = Rect::from_min_max(pos2(x0, protect_top), pos2(x0 + protect_w, protect_bottom));
    let (list, term, capture) = if narrow {
        let term = Rect::from_min_size(pos2(right - 62.0, phones.top() + 28.0), vec2(62.0, 52.0));
        let cap_top = if dense {
            protect.center().y - 28.0
        } else {
            phones.bottom() + 30.0
        };
        let capture = Rect::from_min_size(pos2(right - 62.0, cap_top), vec2(62.0, 56.0));
        (None, Some(term), capture)
    } else {
        let left = x0 + 188.0;
        let list = Rect::from_min_max(pos2(left, phones.top()), pos2(right, phones.bottom()));
        let (cap_top, cap_h) = if dense {
            (protect.center().y - 27.0, 54.0)
        } else {
            (list.bottom() + 30.0, 70.0)
        };
        let capture = Rect::from_min_size(pos2(left, cap_top), vec2(right - left, cap_h));
        (Some(list), None, capture)
    };
    let legend = (!dense).then(|| {
        Rect::from_min_max(
            pos2(x0, row_bottom(3) - LEGEND_H),
            pos2(right, row_bottom(3)),
        )
    });
    let vmic = Rect::from_min_size(pos2(x0, row(4)), vec2(vmic_w, rows.h));
    let voices_left = if narrow { x0 + 186.0 } else { x0 + 214.0 };
    let voices = Rect::from_min_max(pos2(voices_left, row(4)), pos2(right, row(4) + rows.h));
    Dest {
        phones,
        list,
        term,
        protect,
        capture,
        legend,
        vmic,
        voices,
        pipe_y: phones.top() + phones_slider_dy(dense),
    }
}

fn lane(cols: &[(f32, f32); 4], y: f32, bus_x: f32) -> Lane {
    let right = |c: usize| cols[c].0 + cols[c].1;
    Lane {
        origin_treat: Seg::new(right(0) + 5.0, cols[1].0 - 5.0, y),
        treat_mix: Seg::new(right(1) + 5.0, cols[2].0 - 5.0, y),
        mix_out: Seg::new(right(2) + 6.0, bus_x - 6.0, y),
    }
}

fn cables(cols: &[(f32, f32); 4], rows: &Rows, dest: &Dest) -> Cables {
    let mix_right = cols[2].0 + cols[2].1;
    let bus_x = (mix_right + cols[3].0) / 2.0;
    let y = |i: usize| rows.top + rows.pitch * i as f32 + rows.h / 2.0;
    let mut lanes = [0, 1, 2, 3, 4].map(|i| lane(cols, y(i), bus_x));
    // O Microfone não entra no barramento: vai direto ao microfone virtual.
    lanes[4].mix_out = Seg::new(mix_right + 6.0, dest.vmic.left() - 6.0, y(4));
    let phones = dest.phones;
    let target = dest
        .list
        .or(dest.term)
        .map_or(phones.right() + 60.0, |r| r.left());
    let pipe = Seg::new(phones.right() + 6.0, target - 6.0, dest.pipe_y);
    let lock = pipe.mid();
    Cables {
        lanes,
        bus_x,
        bus_y: (y(0), y(3)),
        tap: Seg::new(bus_x, phones.left() - 6.0, phones.center().y),
        pipe,
        capture: (
            pos2(dest.capture.left() - 4.0, dest.capture.center().y),
            lock.x,
        ),
        voices: Seg::new(dest.vmic.right() + 6.0, dest.voices.left() - 6.0, y(4)),
    }
}

/// Retângulo do pill do ChatMix: no vão entre as linhas Jogo e Chat, sobre a coluna Mistura.
fn chatmix(mix: &[Rect; ROWS]) -> Rect {
    let gap_top = mix[0].bottom();
    let gap = mix[1].top() - gap_top;
    let top = gap_top + (gap - PILL_H) / 2.0;
    Rect::from_min_size(
        pos2(mix[0].left() + 6.0, top),
        vec2(mix[0].width() - 12.0, PILL_H),
    )
}

pub fn compute(avail: Rect, drawer_open: bool) -> FlowLayout {
    let narrow = avail.width() < NARROW_BELOW;
    let dense = drawer_open || avail.height() < TALL_FROM;
    let cols = column_rects(avail, narrow);
    let rows = rows_geometry(avail.top(), avail.height(), dense);
    let head_h = if dense { 20.0 } else { 36.0 };
    let heads = [0, 1, 2, 3].map(|c| band(&cols, c, rows.head, head_h));
    let each = |c: usize| {
        [0, 1, 2, 3, 4].map(|i| band(&cols, c, rows.top + rows.pitch * i as f32, rows.h))
    };
    let mix = each(2);
    let dest = dest_blocks(cols[3], &rows, narrow, dense);
    let margin = cols[0].0 - avail.left();
    let bar = (!drawer_open).then(|| {
        let top = avail.bottom() - BAR_GAP - BAR_H;
        Rect::from_min_max(
            pos2(avail.left() + margin, top),
            pos2(avail.right() - margin, top + BAR_H),
        )
    });
    let drawer = drawer_open
        .then(|| Rect::from_min_max(pos2(avail.left(), avail.top() + DRAWER_TOP), avail.max));
    FlowLayout {
        narrow,
        dense,
        heads,
        origin: each(0),
        treat: each(1),
        mix,
        chatmix: chatmix(&mix),
        phones: dest.phones,
        list: dest.list,
        term: dest.term,
        protect: dest.protect,
        capture: dest.capture,
        legend: dest.legend,
        vmic: dest.vmic,
        voices: dest.voices,
        bar,
        drawer,
        cables: cables(&cols, &rows, &dest),
    }
}

#[cfg(test)]
impl FlowLayout {
    /// Todos os blocos que não podem se sobrepor (o pill do ChatMix fica de fora de propósito: ele cobre o vão entre linhas).
    fn blocks(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = Vec::new();
        out.extend(self.origin);
        out.extend(self.treat);
        out.extend(self.mix);
        out.extend([
            self.phones,
            self.protect,
            self.capture,
            self.vmic,
            self.voices,
        ]);
        out.extend(self.list);
        out.extend(self.term);
        out.extend(self.legend);
        out.extend(self.bar);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(f32, f32); 5] = [
        (1040.0, 650.0),
        (1280.0, 770.0),
        (1199.0, 700.0),
        (1200.0, 700.0),
        (1920.0, 1010.0),
    ];

    fn avail(w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))
    }

    fn all_layouts() -> Vec<(f32, f32, bool, FlowLayout)> {
        let mut out = Vec::new();
        for (w, h) in SIZES {
            for open in [false, true] {
                out.push((w, h, open, compute(avail(w, h), open)));
            }
        }
        out
    }

    #[test]
    fn no_blocks_overlap_in_any_window() {
        for (w, h, open, lay) in all_layouts() {
            let blocks = lay.blocks();
            for (i, a) in blocks.iter().enumerate() {
                for b in &blocks[i + 1..] {
                    assert!(
                        !a.intersects(*b),
                        "{w}x{h} gaveta={open}: {a:?} cobre {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn everything_stays_inside_the_window_and_above_the_drawer() {
        for (w, h, open, lay) in all_layouts() {
            let window = avail(w, h);
            for r in lay.blocks() {
                assert!(window.contains_rect(r), "{w}x{h} gaveta={open}: {r:?} fora");
            }
            if let Some(drawer) = lay.drawer {
                let lowest = lay.blocks().iter().map(|r| r.bottom()).fold(0.0, f32::max);
                assert!(lowest <= drawer.top(), "{w}x{h}: bloco entra na gaveta");
                assert!(drawer.height() > 150.0, "{w}x{h}: gaveta pequena");
            }
        }
    }

    #[test]
    fn rows_line_up_across_the_columns() {
        for (_, _, _, lay) in all_layouts() {
            for i in 0..ROWS {
                assert_eq!(lay.origin[i].top(), lay.treat[i].top());
                assert_eq!(lay.treat[i].top(), lay.mix[i].top());
                assert!(lay.origin[i].right() < lay.treat[i].left());
                assert!(lay.treat[i].right() < lay.mix[i].left());
                assert!(lay.mix[i].right() < lay.phones.left());
            }
            assert!(lay.vmic.top() == lay.mix[4].top() && lay.voices.top() == lay.mix[4].top());
        }
    }

    #[test]
    fn headphone_list_leaves_the_destination_when_narrow() {
        for (w, _, _, lay) in all_layouts() {
            assert_eq!(lay.narrow, w < NARROW_BELOW);
            assert_eq!(lay.list.is_none(), lay.narrow);
            assert_eq!(lay.term.is_some(), lay.narrow);
        }
    }

    #[test]
    fn the_initial_window_matches_the_approved_mockup() {
        let lay = compute(avail(1280.0, 738.0), false);
        assert_eq!(
            lay.origin[0],
            Rect::from_min_size(pos2(20.0, 64.0), vec2(200.0, 104.0))
        );
        assert_eq!(lay.mix[4].min, pos2(564.0, 528.0));
        assert_eq!(
            lay.phones,
            Rect::from_min_size(pos2(842.0, 64.0), vec2(130.0, 250.0))
        );
        assert_eq!(
            lay.list,
            Some(Rect::from_min_size(pos2(1030.0, 64.0), vec2(230.0, 250.0)))
        );
        assert_eq!(lay.capture.min, pos2(1030.0, 344.0));
        assert_eq!(lay.cables.bus_x, 820.0);
        assert_eq!(
            lay.cables.lanes[0].origin_treat,
            Seg::new(225.0, 259.0, 116.0)
        );
        let compact = compute(avail(1280.0, 738.0), true);
        assert_eq!(compact.origin[1].min, pos2(20.0, 124.0));
        assert_eq!(compact.drawer.map(|d| d.top()), Some(442.0));
    }

    #[test]
    fn chatmix_sits_between_game_and_chat() {
        for (_, _, _, lay) in all_layouts() {
            let c = lay.chatmix;
            assert!(
                c.center().y > lay.mix[0].bottom() - 1.0 && c.center().y < lay.mix[1].top() + 1.0
            );
            assert!(c.left() >= lay.mix[0].left() && c.right() <= lay.mix[0].right());
        }
    }

    #[test]
    fn the_capture_cable_climbs_to_the_phones_pipe() {
        for (_, _, _, lay) in all_layouts() {
            let (start, x) = lay.cables.capture;
            assert!(x > lay.phones.right() && x < start.x);
            assert!(start.y > lay.cables.pipe.y);
        }
    }
}
