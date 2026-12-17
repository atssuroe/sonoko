//! Sonoko's copy of what Shoko knows: the initial mirror, live sync over
//! SignalR, and the Shoko side of the health page.
//!
//! Shoko is the only source of AniDB data and of what each file on disk is.
//! This crate reads it through `sonoko-shoko` and writes it with
//! `sonoko-store`; it never calls anything else.

mod link;
mod live;
mod map;
mod mirror;
mod service;
mod status;

pub use link::ShokoLink;
pub use live::{apply_event, refresh_anime};
pub use map::*;
pub use mirror::{MirrorError, MirrorKind, MirrorOptions, MirrorReport, run_mirror};
pub use service::{Fetcher, ResyncRequest, ServiceOptions, ShokoService};
pub use status::{HealthCheck, HealthLevel, MirrorProgress, ShokoStatus, StatusBoard};
