//! Sonoko's decision rules, as data: the quality ladder, quality profiles, custom formats, release profiles and
//! delay profiles (bible, "Release parsing and decision engine"), plus mapping releases to AniDB episodes ([`map`])
//! and the ten decision specifications ([`decide`]), and judging Shoko's links from file names ([`links`]).
//!
//! Pure: no I/O, no database. Shapes follow Sonarr's API resources so Sonarr and TRaSH Guides exports import as-is.

pub mod artwork;
pub mod artwork_pick;
pub mod custom_format;
pub mod decide;
pub mod language;
pub mod links;
pub mod map;
pub mod profile;
pub mod quality;
pub mod queries;

pub use custom_format::*;
pub use profile::*;
pub use quality::*;
