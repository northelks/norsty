//! What the Terminal shows. The [`World`] holds the market as the core's feed and store
//! report it, [`client`] talks to the core; nothing here knows the network.

pub mod client;
pub mod market;
pub mod models;
pub mod paths;
pub mod world;

pub use models::*;
pub use world::{Change, World, now};
