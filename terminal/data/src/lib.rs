//! `nt_data`: what the Terminal shows. The [`World`] holds the real market as `norsty
//! feed` and the local store report it (2026-11-30); there is no network code here.

// The root workspace's lints, relaxed where GPUI's own idioms trip them.
#![expect(
    missing_debug_implementations,
    reason = "GPUI views hold entities, tasks and closures that have no Debug"
)]

pub mod cal;
pub mod market;
pub mod models;
pub mod paths;
pub mod serve;
pub mod world;

pub use models::*;
pub use world::{Change, LiveAccount, TickOut, World, now};

/// The core's wire types, for the app.
pub use norsty_proto as proto;
