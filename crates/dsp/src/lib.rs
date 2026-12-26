//! Vanta Voice signal processing. No operating system code lives here, so all
//! of it can be tested offline. Everything runs at 48 kHz mono, and nothing
//! allocates after construction.
pub mod aec;
pub mod chain;
pub mod clarity;
pub mod denoise;
pub mod dynamics;
pub mod filter;
pub mod fx;
pub mod history;
pub mod motion;
pub mod params;
pub mod pitch;
pub mod psola;
pub mod vocoder;

pub const SR: f32 = 48_000.0;

#[inline]
pub fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

#[inline]
pub fn semis(x: f32) -> f32 {
    2f32.powf(x / 12.0)
}

/// Per-sample coefficient of a one-pole smoother with the given time constant.
#[inline]
pub fn tc(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds.max(1e-5) * SR)).exp()
}
