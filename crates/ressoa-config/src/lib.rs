//! Ressoa configuration: data model, validation, durable storage, preset library and Sonar import.
pub mod atualizacao;
pub mod import;
pub mod mic_presets;
pub mod model;
pub mod paths;
pub mod presets;
pub mod store;
pub mod validate;
pub mod voice;

pub use model::*;

/// Versão deste build, `aaaa.mm.dd.n` (data do último commit mais o número de commits, calculada pelo `build.rs`).
/// `"0.0.0"` sem git: build de desenvolvimento, que nunca se atualiza sozinho.
pub const VERSAO: &str = env!("RESSOA_VERSAO");
