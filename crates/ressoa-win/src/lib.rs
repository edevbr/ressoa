//! Thin Windows wrappers shared by the Ressoa engine and UI: COM init, audio endpoints, endpoint volume and
//! meters, default-device policy (undocumented `IPolicyConfig`), engine status shared memory and security.
pub mod com;
pub mod devices;
pub mod notify;
pub mod policy;
pub mod security;
pub mod sessions;
pub mod status;
pub mod stream;
pub mod volume;

pub use devices::{Endpoint, Flow};
pub type Result<T, E = windows::core::Error> = std::result::Result<T, E>;
