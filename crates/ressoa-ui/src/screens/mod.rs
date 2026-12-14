//! Telas da interface: cada módulo desenha uma aba (ou a moldura) e altera o estado de `App`.

pub mod chatmix;
pub mod devices;
pub mod eq;
pub mod eq_graph;
pub mod eq_table;
pub mod mixer;
pub mod mixer_layout;
pub mod presets;
pub mod status;
pub mod topbar;

use crate::app::{App, Tab};

pub fn show_tab(app: &mut App, ui: &mut egui::Ui) {
    match app.tab {
        Tab::Mixer => mixer::show(app, ui),
        Tab::Equalizer => eq::show(app, ui),
        Tab::Presets => presets::show(app, ui),
        Tab::Devices => devices::show(app, ui),
    }
}
