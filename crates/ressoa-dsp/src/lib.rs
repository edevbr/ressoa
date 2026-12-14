//! Ressoa DSP: biquad EQ with the exact SteelSeries Sonar (A-Volute GenTaps) formulas, smooth parameter
//! transitions, safety limiter, numeric barrier, asynchronous resampler with drift control and ChatMix.
//! Interleaved f32 buffers; nothing allocates after construction.
pub mod biquad;
pub mod chain;
pub mod drift;
pub mod limiter;
pub mod mix;
pub mod resample;
pub mod spatial;
pub mod voice;
pub mod xfade;

pub use biquad::{band_response_db, boosts, Band, Coefs, Kind};
pub use chain::Chain;
pub use drift::Drift;
pub use limiter::{barrier, Limiter};
pub use mix::chatmix_gains;
pub use resample::Resampler;
pub use spatial::{Feed, Spatializer};
pub use xfade::{Crossfade, Ramp};
