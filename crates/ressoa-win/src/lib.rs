//! Thin Windows wrappers shared by the Ressoa engine and UI: COM init, audio endpoints, endpoint volume and
//! meters, default-device policy (undocumented `IPolicyConfig`), per-program output device (undocumented
//! `IAudioPolicyConfigFactory`), engine status shared memory and security.
pub mod app_route;
pub mod atualizacao;
pub mod atualizacao_net;
pub mod com;
pub mod devices;
pub mod notificacao;
pub mod notify;
pub mod policy;
pub mod security;
pub mod sessions;
pub mod status;
pub mod stream;
pub mod volume;

pub use devices::{Endpoint, Flow};
pub type Result<T, E = windows::core::Error> = std::result::Result<T, E>;
