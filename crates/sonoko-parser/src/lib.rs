//! Release-title parsing (bible, "Release parsing and decision engine": Parse). Ported from Sonarr's `Parser`,
//! `QualityParser` and `ReleaseGroupParser`, whose regular expressions are kept as Sonarr wrote them
//! ([`sonarr_patterns`]) and run through [`dotnet`].

pub mod anime;
pub mod dotnet;
pub mod group;
pub mod parse;
pub mod quality;
#[allow(clippy::all)]
pub mod sonarr_patterns;

pub use anime::{AnimeRelease, SpecialKind, parse_release};
pub use group::parse_release_group;
pub use parse::{ParsedRelease, TitleInfo, parse_title};
pub use quality::{Quality, QualityModel, QualitySource, Revision, parse_quality};
