//! Sonoko's decision rules, as data: the quality ladder, quality profiles, custom formats, release profiles and
//! delay profiles (bible, "Release parsing and decision engine"). The checks themselves arrive with M3.
//!
//! Pure: no I/O, no database. Shapes follow Sonarr's API resources so Sonarr and TRaSH Guides exports import as-is.

pub mod custom_format;
pub mod profile;
pub mod quality;

pub use custom_format::*;
pub use profile::*;
pub use quality::*;
