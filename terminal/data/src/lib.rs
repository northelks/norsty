//! `nt_data`: what the Terminal shows. The [`World`] holds the real market as `norsty
//! feed` and the local store report it (2026-11-30); there is no network code here.

pub mod cal;
pub mod market;
pub mod models;
pub mod paths;
pub mod world;

pub use models::*;
pub use world::{Change, LiveAccount, TickOut, World, now};
