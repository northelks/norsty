//! Norsty core: the pieces every other crate shares.
//!
//! - [`config`]: settings from the environment and `.env`, keys as `SecretString`.
//! - [`time`]: epoch seconds, New York time, the daily close (`jiff` for zones and DST).
//! - [`calendar`]: exchange days and their hours, sessions (pre, regular, post).
//! - [`bars`]: columnar OHLCV bars.
//! - [`clock`]: the one source of "now": real, or simulated (time machine, simulation).
//! - [`untrusted`]: text from the network, kept apart from tools and strategies by type.
//! - [`state`]: small state in SQLite, documents and logs by area (D3).

pub mod bars;
pub mod calendar;
pub mod clock;
pub mod conf;
pub mod config;
pub mod keys;
pub mod live_clock;
pub mod state;
pub mod symbols;
pub mod time;
pub mod untrusted;

pub use bars::Bars;
pub use clock::{Clock, SimClock, SystemClock};
pub use untrusted::Untrusted;

/// TLS on `ring` only (D2): installs ring as the process's rustls provider, once. Every
/// HTTP client is built after this (reqwest has no provider of its own here, so there is
/// no aws-lc and no cmake in the build).
pub fn tls() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // An error only says a provider was installed already, which is all this wants.
        if rustls::crypto::ring::default_provider().install_default().is_err() {
            tracing::debug!("tls: a rustls provider was installed already");
        }
    });
}
