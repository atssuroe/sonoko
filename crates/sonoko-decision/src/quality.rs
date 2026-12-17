//! The qualities a release can have, with Sonarr's IDs (so Sonarr's profiles and exports carry over), ordered by the
//! bible's default ladder: Unknown → SDTV → DVD → HDTV-720p → WEB-720p → BD-720p → HDTV-1080p → WEB-1080p → BD-1080p
//! → BD-1080p Remux → WEB-2160p → BD-2160p → BD-2160p Remux. Sonarr's other qualities slot in beside their peers.

use serde::{Deserialize, Serialize};

/// Where a release came from (Sonarr's `QualitySource`, in its order: the custom-format "Source" condition stores
/// the position).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Unknown,
    Television,
    TelevisionRaw,
    Web,
    WebRip,
    Dvd,
    Bluray,
    BlurayRaw,
}

impl Source {
    pub const ALL: [Source; 8] = [
        Source::Unknown,
        Source::Television,
        Source::TelevisionRaw,
        Source::Web,
        Source::WebRip,
        Source::Dvd,
        Source::Bluray,
        Source::BlurayRaw,
    ];

    /// The name Sonarr gives it in select options.
    pub fn name(self) -> &'static str {
        match self {
            Source::Unknown => "Unknown",
            Source::Television => "Television",
            Source::TelevisionRaw => "TelevisionRaw",
            Source::Web => "Web",
            Source::WebRip => "WebRip",
            Source::Dvd => "DVD",
            Source::Bluray => "Bluray",
            Source::BlurayRaw => "BlurayRaw",
        }
    }
}

/// A quality, as Sonarr's API shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Quality {
    pub id: i64,
    pub name: &'static str,
    pub source: Source,
    pub resolution: i64,
}

const fn q(id: i64, name: &'static str, source: Source, resolution: i64) -> Quality {
    Quality { id, name, source, resolution }
}

/// A quality's place on the ladder and its default size range (MB per minute of runtime, Sonarr's defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LadderStep {
    pub quality: Quality,
    /// Higher is better. Qualities in one group share a weight.
    pub weight: i64,
    pub group: Option<&'static str>,
    pub min_size: f64,
    pub max_size: Option<f64>,
    pub preferred_size: f64,
}

const fn step(quality: Quality, weight: i64, group: Option<&'static str>, min: f64, max: Option<f64>) -> LadderStep {
    LadderStep { quality, weight, group, min_size: min, max_size: max, preferred_size: 95.0 }
}

pub const UNKNOWN: Quality = q(0, "Unknown", Source::Unknown, 0);
pub const SDTV: Quality = q(1, "SDTV", Source::Television, 480);
pub const DVD: Quality = q(2, "DVD", Source::Dvd, 480);
pub const WEBDL_1080P: Quality = q(3, "WEBDL-1080p", Source::Web, 1080);
pub const HDTV_720P: Quality = q(4, "HDTV-720p", Source::Television, 720);
pub const WEBDL_720P: Quality = q(5, "WEBDL-720p", Source::Web, 720);
pub const BLURAY_720P: Quality = q(6, "Bluray-720p", Source::Bluray, 720);
pub const BLURAY_1080P: Quality = q(7, "Bluray-1080p", Source::Bluray, 1080);
pub const WEBDL_480P: Quality = q(8, "WEBDL-480p", Source::Web, 480);
pub const HDTV_1080P: Quality = q(9, "HDTV-1080p", Source::Television, 1080);
pub const RAW_HD: Quality = q(10, "Raw-HD", Source::TelevisionRaw, 1080);
pub const WEBRIP_480P: Quality = q(12, "WEBRip-480p", Source::WebRip, 480);
pub const BLURAY_480P: Quality = q(13, "Bluray-480p", Source::Bluray, 480);
pub const WEBRIP_720P: Quality = q(14, "WEBRip-720p", Source::WebRip, 720);
pub const WEBRIP_1080P: Quality = q(15, "WEBRip-1080p", Source::WebRip, 1080);
pub const HDTV_2160P: Quality = q(16, "HDTV-2160p", Source::Television, 2160);
pub const WEBRIP_2160P: Quality = q(17, "WEBRip-2160p", Source::WebRip, 2160);
pub const WEBDL_2160P: Quality = q(18, "WEBDL-2160p", Source::Web, 2160);
pub const BLURAY_2160P: Quality = q(19, "Bluray-2160p", Source::Bluray, 2160);
pub const BLURAY_1080P_REMUX: Quality = q(20, "Bluray-1080p Remux", Source::BlurayRaw, 1080);
pub const BLURAY_2160P_REMUX: Quality = q(21, "Bluray-2160p Remux", Source::BlurayRaw, 2160);
pub const BLURAY_576P: Quality = q(22, "Bluray-576p", Source::Bluray, 576);

/// Every quality, worst first.
pub const LADDER: [LadderStep; 22] = [
    step(UNKNOWN, 1, None, 1.0, Some(199.9)),
    step(SDTV, 2, None, 2.0, Some(100.0)),
    step(WEBRIP_480P, 3, Some("WEB 480p"), 2.0, Some(100.0)),
    step(WEBDL_480P, 3, Some("WEB 480p"), 2.0, Some(100.0)),
    step(DVD, 4, None, 2.0, Some(100.0)),
    step(BLURAY_480P, 5, None, 2.0, Some(100.0)),
    step(BLURAY_576P, 6, None, 2.0, Some(100.0)),
    step(HDTV_720P, 7, None, 3.0, Some(125.0)),
    step(WEBRIP_720P, 8, Some("WEB 720p"), 3.0, Some(130.0)),
    step(WEBDL_720P, 8, Some("WEB 720p"), 3.0, Some(130.0)),
    step(BLURAY_720P, 9, None, 4.0, Some(130.0)),
    step(HDTV_1080P, 10, None, 4.0, Some(125.0)),
    step(RAW_HD, 11, None, 4.0, None),
    step(WEBRIP_1080P, 12, Some("WEB 1080p"), 4.0, Some(130.0)),
    step(WEBDL_1080P, 12, Some("WEB 1080p"), 4.0, Some(130.0)),
    step(BLURAY_1080P, 13, None, 4.0, Some(155.0)),
    step(BLURAY_1080P_REMUX, 14, None, 35.0, None),
    step(HDTV_2160P, 15, None, 35.0, Some(199.9)),
    step(WEBRIP_2160P, 16, Some("WEB 2160p"), 35.0, None),
    step(WEBDL_2160P, 16, Some("WEB 2160p"), 35.0, None),
    step(BLURAY_2160P, 17, None, 35.0, None),
    step(BLURAY_2160P_REMUX, 18, None, 35.0, None),
];

/// The smallest and largest size a definition may set, in MB per minute (Sonarr's `QualityDefinitionLimits`).
pub const SIZE_LIMITS: (f64, f64) = (0.0, 1000.0);

/// A quality by its Sonarr ID.
pub fn quality(id: i64) -> Option<Quality> {
    LADDER.iter().find(|step| step.quality.id == id).map(|step| step.quality)
}

/// A quality's ladder step.
pub fn ladder_step(id: i64) -> Option<&'static LadderStep> {
    LADDER.iter().find(|step| step.quality.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_holds_every_sonarr_quality_once_in_the_bibles_order() {
        let mut ids: Vec<i64> = LADDER.iter().map(|step| step.quality.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 22);
        assert!(!ids.contains(&11), "Sonarr retired quality 11 (HDTV-480p)");
        // Weights never go down.
        assert!(LADDER.windows(2).all(|pair| pair[0].weight <= pair[1].weight));
        // The bible's ladder, in order.
        let bible = [
            UNKNOWN,
            SDTV,
            DVD,
            HDTV_720P,
            WEBDL_720P,
            BLURAY_720P,
            HDTV_1080P,
            WEBDL_1080P,
            BLURAY_1080P,
            BLURAY_1080P_REMUX,
            WEBDL_2160P,
            BLURAY_2160P,
            BLURAY_2160P_REMUX,
        ];
        let weights: Vec<i64> = bible.iter().map(|quality| ladder_step(quality.id).unwrap().weight).collect();
        assert!(weights.windows(2).all(|pair| pair[0] < pair[1]), "{weights:?}");
        assert_eq!(quality(7).unwrap().name, "Bluray-1080p");
        assert!(quality(11).is_none());
    }
}
