//! Adapter for Shoko Server v6: REST API v3 and the SignalR aggregate hub.
//!
//! This crate is the only place that knows Shoko's routes and JSON shapes. It
//! holds no state beyond the connection and does no database work. Routes and
//! payloads were checked against the Shoko Server v6.0.1 source; the tests run
//! against recorded fixtures in `fixtures/shoko-v6.0.1`.

mod client;
mod error;
pub mod events;
pub mod models;
pub mod signalr;

pub use client::{ShokoAuth, ShokoClient, ShokoSettings};
pub use error::ShokoError;
pub use events::ShokoEvent;
