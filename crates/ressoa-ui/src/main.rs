//! Interface do Ressoa (egui, backend glow). Processo separado do motor: só existe com a janela aberta.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod capas;
mod cards;
mod cli;
mod engine;
mod eqmath;
mod fader;
mod fmt;
mod hslider;
mod icon;
mod icon_pixels;
mod meter;
mod screens;
mod sync;
mod theme;
mod volume;
mod widgets;

fn main() -> eframe::Result {
    let args = cli::parse(std::env::args().skip(1));
    let viewport = egui::ViewportBuilder::default()
        .with_title("Ressoa")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([1040.0, 680.0])
        .with_active(!args.no_focus)
        .with_icon(icon::window_icon());
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Ressoa",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, args)))),
    )
}
