//! Telas da interface: a tela única em fluxo de sinal (`flow*`), a gaveta de detalhe (`drawer` e os módulos de cada
//! modo) e a barra de estado. Cada módulo desenha sua parte e altera o estado de `App`.

pub mod apps;
pub mod atualizacao;
pub mod chatmix;
pub mod devices;
pub mod drawer;
pub mod eq;
pub mod eq_graph;
pub mod eq_table;
pub mod flow;
pub mod flow_cables;
pub mod flow_dest;
pub mod flow_kit;
pub mod flow_layout;
pub mod flow_mix;
pub mod flow_origin;
pub mod flow_treat;
pub mod presets;
pub mod status;
pub mod voice;
