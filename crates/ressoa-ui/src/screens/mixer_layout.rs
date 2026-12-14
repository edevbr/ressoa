//! Geometria do Mixer: três mesas lado a lado (reprodução, entrada, saída), as faixas dentro delas e o rodapé do ChatMix.
//! Só retângulos, sem desenho, para poder testar que tudo se encaixa em qualquer tamanho de janela.

use egui::{pos2, Rect};

/// Espaço entre as mesas.
pub const GAP: f32 = 12.0;
/// Largura de uma faixa de canal desligado.
pub const OFF_W: f32 = 52.0;
/// Altura do rodapé do ChatMix, sob as faixas Jogo e Chat.
pub const FOOTER_H: f32 = 72.0;
/// Altura do aviso de motor parado, no topo da mesa de reprodução.
pub const BANNER_H: f32 = 36.0;
/// Margem interna das faixas.
pub const PAD: f32 = 12.0;
const NAME_H: f32 = 24.0;
const ITEM_H: f32 = 28.0;
const READOUT_H: f32 = 44.0;
const MUTE_H: f32 = 32.0;
const MIN_STRIP_W: f32 = 120.0;

/// Posição de cada faixa na ordem de `Slot`: Jogo, Chat, Mídia, Aux, Microfone, Fone.
pub const LANES: usize = 6;

#[derive(Clone, Debug)]
pub struct MixerLayout {
    /// Reprodução, Entrada e Saída.
    pub desks: [Rect; 3],
    pub strips: [Rect; LANES],
    pub collapsed: [bool; LANES],
    /// Faixa do aviso de motor parado (só vale com o aviso ligado).
    pub banner: Rect,
    /// Rodapé do ChatMix; `None` quando Jogo ou Chat estão desligados.
    pub footer: Option<Rect>,
    /// Topo das faixas (abaixo do aviso, quando há).
    pub strips_top: f32,
}

fn tile(edges: &[f32], widths: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(widths.len() + 1);
    let mut x = edges[0];
    out.push(x.round());
    for w in widths {
        x += w;
        out.push(x.round());
    }
    out
}

/// Larguras das quatro faixas de reprodução e da faixa de cada uma das outras mesas.
fn widths(avail: f32, on: [bool; 4]) -> ([f32; 4], f32) {
    let n_on = on.iter().filter(|b| **b).count() as f32;
    let n_off = 4.0 - n_on;
    let strip = ((avail - 2.0 * GAP - OFF_W * n_off) / (n_on + 2.0)).max(MIN_STRIP_W);
    (on.map(|b| if b { strip } else { OFF_W }), strip)
}

/// Retângulos da mesa inteira em `avail`. `on` diz quais canais de reprodução estão ligados.
pub fn compute(avail: Rect, on: [bool; 4], banner: bool) -> MixerLayout {
    let (lane_w, strip_w) = widths(avail.width(), on);
    let x = tile(&[avail.left()], &lane_w);
    let desk1_right = x[4];
    let desk2 = Rect::from_min_max(
        pos2(desk1_right + GAP, avail.top()),
        pos2((desk1_right + GAP + strip_w).round(), avail.bottom()),
    );
    let desk3 = Rect::from_min_max(
        pos2(desk2.right() + GAP, avail.top()),
        pos2(avail.right().round(), avail.bottom()),
    );
    let desk1 = Rect::from_min_max(avail.min, pos2(desk1_right, avail.bottom()));
    let top = avail.top() + if banner { BANNER_H } else { 0.0 };
    let footer_on = on[0] && on[1];
    let normal_bottom = avail.bottom() - FOOTER_H;
    let lane = |left: f32, right: f32, off: bool| {
        let bottom = if off { avail.bottom() } else { normal_bottom };
        Rect::from_min_max(pos2(left, top), pos2(right, bottom))
    };
    let strips = [
        lane(x[0], x[1], !on[0]),
        lane(x[1], x[2], !on[1]),
        lane(x[2], x[3], !on[2]),
        lane(x[3], x[4], !on[3]),
        lane(desk2.left(), desk2.right(), false),
        lane(desk3.left(), desk3.right(), false),
    ];
    let footer = footer_on
        .then(|| Rect::from_min_max(pos2(x[0], normal_bottom), pos2(x[2], avail.bottom())));
    MixerLayout {
        desks: [desk1, desk2, desk3],
        strips,
        collapsed: [!on[0], !on[1], !on[2], !on[3], false, false],
        banner: Rect::from_min_max(avail.min, pos2(desk1_right, avail.top() + BANNER_H)),
        footer,
        strips_top: top,
    }
}

/// Partes de uma faixa de canal.
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    pub name: Rect,
    pub item: Rect,
    pub fader: Rect,
    pub readout: Rect,
    pub mute: Rect,
}

pub fn parts(strip: Rect) -> Parts {
    let inner = strip.shrink(PAD);
    let name = Rect::from_min_size(inner.min, egui::vec2(inner.width(), NAME_H));
    let item = Rect::from_min_size(
        pos2(inner.left(), name.bottom() + 8.0),
        egui::vec2(inner.width(), ITEM_H),
    );
    let mute = Rect::from_min_max(pos2(inner.left(), inner.bottom() - MUTE_H), inner.max);
    let readout = Rect::from_min_max(
        pos2(inner.left(), mute.top() - 8.0 - READOUT_H),
        pos2(inner.right(), mute.top() - 8.0),
    );
    let fader = Rect::from_min_max(
        pos2(inner.left(), item.bottom() + 12.0),
        pos2(inner.right(), readout.top() - 4.0),
    );
    Parts {
        name,
        item,
        fader,
        readout,
        mute,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn avail(w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(16.0, 68.0), egui::vec2(w, h))
    }

    const SIZES: [(f32, f32); 3] = [(1148.0, 614.0), (948.0, 506.0), (1500.0, 900.0)];

    #[test]
    fn strips_tile_the_first_desk_without_gaps() {
        for (w, h) in SIZES {
            for mask in 0..16u8 {
                let on = [0, 1, 2, 3].map(|i| mask & (1 << i) != 0);
                let lay = compute(avail(w, h), on, false);
                assert_eq!(lay.strips[0].left(), lay.desks[0].left());
                for i in 0..3 {
                    assert_eq!(
                        lay.strips[i].right(),
                        lay.strips[i + 1].left(),
                        "{on:?} faixa {i}"
                    );
                }
                assert_eq!(lay.strips[3].right(), lay.desks[0].right());
            }
        }
    }

    #[test]
    fn desks_use_the_whole_width_with_fixed_gaps() {
        for (w, h) in SIZES {
            let lay = compute(avail(w, h), [true, true, false, false], true);
            assert_eq!(lay.desks[1].left() - lay.desks[0].right(), GAP);
            assert_eq!(lay.desks[2].left() - lay.desks[1].right(), GAP);
            assert_eq!(lay.desks[2].right(), (16.0 + w).round());
        }
    }

    #[test]
    fn collapsed_lanes_are_fixed_and_active_lanes_share_the_rest() {
        let lay = compute(avail(1148.0, 614.0), [true, true, false, false], false);
        assert_eq!(lay.strips[2].width(), OFF_W);
        assert_eq!(lay.strips[3].width(), OFF_W);
        let widths = [
            lay.strips[0].width(),
            lay.strips[1].width(),
            lay.strips[4].width(),
            lay.strips[5].width(),
        ];
        let (min, max) = widths
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), w| (a.min(*w), b.max(*w)));
        assert!(max - min <= 2.0, "{widths:?}");
    }

    #[test]
    fn mic_and_master_match_a_channel_lane() {
        let lay = compute(avail(1148.0, 614.0), [true; 4], false);
        assert!((lay.strips[4].width() - lay.strips[0].width()).abs() <= 1.0);
        assert!((lay.strips[5].width() - lay.strips[0].width()).abs() <= 2.0);
    }

    #[test]
    fn footer_exists_only_with_game_and_chat_on() {
        let both = compute(avail(1148.0, 614.0), [true, true, false, false], false);
        let footer = both.footer.expect("rodapé");
        assert_eq!(footer.left(), both.strips[0].left());
        assert_eq!(footer.right(), both.strips[1].right());
        assert_eq!(footer.bottom(), both.desks[0].bottom());
        assert!(both.strips[0].bottom() <= footer.top());
        assert!(
            compute(avail(1148.0, 614.0), [false, true, true, true], false)
                .footer
                .is_none()
        );
    }

    #[test]
    fn banner_pushes_strips_down_and_collapsed_lanes_reach_the_bottom() {
        let with = compute(avail(1148.0, 614.0), [true, true, false, true], true);
        assert_eq!(with.strips_top, 68.0 + BANNER_H);
        assert!(with.strips.iter().all(|r| r.top() == with.strips_top));
        assert_eq!(with.strips[2].bottom(), with.desks[0].bottom());
    }

    #[test]
    fn parts_stack_without_overlap_and_leave_room_for_the_fader() {
        for (w, h) in SIZES {
            let lay = compute(avail(w, h), [true; 4], true);
            let p = parts(lay.strips[0]);
            assert!(p.name.bottom() <= p.item.top());
            assert!(p.item.bottom() <= p.fader.top());
            assert!(p.fader.bottom() <= p.readout.top());
            assert!(p.readout.bottom() <= p.mute.top());
            assert!(p.fader.height() >= 150.0, "{w}x{h}: {}", p.fader.height());
        }
    }
}
