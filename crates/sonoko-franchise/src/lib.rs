//! The franchise grouping engine.
//!
//! Turns a seed anime, the cached AniDB relation graph, anime facts, a policy
//! and the user's overrides into a franchise layout: which anime belong, in
//! what order, which form the main line, their badges and the absolute episode
//! numbers. A pure function: no I/O, no clock, no randomness.

mod engine;
mod model;

pub use engine::{Badge, EntryLayout, Input, Layout, build_franchise};
pub use model::*;
