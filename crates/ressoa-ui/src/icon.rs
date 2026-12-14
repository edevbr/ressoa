//! Ícone da janela: o mesmo desenho que o `build.rs` embute no executável (`icon_pixels`).

use crate::icon_pixels;
use egui::IconData;

const SIZE: u32 = 64;

pub fn window_icon() -> IconData {
    IconData {
        rgba: icon_pixels::render(SIZE),
        width: SIZE,
        height: SIZE,
    }
}
