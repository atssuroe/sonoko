//! Quality from a release title: a port of Sonarr's `QualityParser` (and `QualityFinder`,
//! `MediaFileExtensions`, `FileExtensions.RemoveFileExtension`). Quality ids and names are Sonarr's, so profiles
//! imported from Sonarr keep working.

use std::sync::LazyLock;

use serde::Serialize;

use crate::dotnet::{DotnetMatch, DotnetRegex};
use crate::sonarr_patterns as p;

/// Where a quality comes from (Sonarr's `QualitySource`), in Sonarr's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QualitySource {
    Unknown,
    Television,
    TelevisionRaw,
    Web,
    WebRip,
    Dvd,
    Bluray,
    BlurayRaw,
}

/// Sonarr's qualities, with Sonarr's ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Quality {
    Unknown,
    Sdtv,
    Dvd,
    WebDl1080p,
    Hdtv720p,
    WebDl720p,
    Bluray720p,
    Bluray1080p,
    WebDl480p,
    Hdtv1080p,
    RawHd,
    WebRip480p,
    Bluray480p,
    WebRip720p,
    WebRip1080p,
    Hdtv2160p,
    WebRip2160p,
    WebDl2160p,
    Bluray2160p,
    Bluray1080pRemux,
    Bluray2160pRemux,
    Bluray576p,
}

impl Quality {
    pub const ALL: [Quality; 22] = [
        Quality::Unknown,
        Quality::Sdtv,
        Quality::Dvd,
        Quality::WebDl1080p,
        Quality::Hdtv720p,
        Quality::WebDl720p,
        Quality::Bluray720p,
        Quality::Bluray1080p,
        Quality::WebDl480p,
        Quality::Hdtv1080p,
        Quality::RawHd,
        Quality::WebRip480p,
        Quality::Bluray480p,
        Quality::WebRip720p,
        Quality::WebRip1080p,
        Quality::Hdtv2160p,
        Quality::WebRip2160p,
        Quality::WebDl2160p,
        Quality::Bluray2160p,
        Quality::Bluray1080pRemux,
        Quality::Bluray2160pRemux,
        Quality::Bluray576p,
    ];

    /// (id, name, source, resolution), as Sonarr defines them.
    const fn info(self) -> (i32, &'static str, QualitySource, i32) {
        use QualitySource as S;
        match self {
            Quality::Unknown => (0, "Unknown", S::Unknown, 0),
            Quality::Sdtv => (1, "SDTV", S::Television, 480),
            Quality::Dvd => (2, "DVD", S::Dvd, 480),
            Quality::WebDl1080p => (3, "WEBDL-1080p", S::Web, 1080),
            Quality::Hdtv720p => (4, "HDTV-720p", S::Television, 720),
            Quality::WebDl720p => (5, "WEBDL-720p", S::Web, 720),
            Quality::Bluray720p => (6, "Bluray-720p", S::Bluray, 720),
            Quality::Bluray1080p => (7, "Bluray-1080p", S::Bluray, 1080),
            Quality::WebDl480p => (8, "WEBDL-480p", S::Web, 480),
            Quality::Hdtv1080p => (9, "HDTV-1080p", S::Television, 1080),
            Quality::RawHd => (10, "Raw-HD", S::TelevisionRaw, 1080),
            Quality::WebRip480p => (12, "WEBRip-480p", S::WebRip, 480),
            Quality::Bluray480p => (13, "Bluray-480p", S::Bluray, 480),
            Quality::WebRip720p => (14, "WEBRip-720p", S::WebRip, 720),
            Quality::WebRip1080p => (15, "WEBRip-1080p", S::WebRip, 1080),
            Quality::Hdtv2160p => (16, "HDTV-2160p", S::Television, 2160),
            Quality::WebRip2160p => (17, "WEBRip-2160p", S::WebRip, 2160),
            Quality::WebDl2160p => (18, "WEBDL-2160p", S::Web, 2160),
            Quality::Bluray2160p => (19, "Bluray-2160p", S::Bluray, 2160),
            Quality::Bluray1080pRemux => (20, "Bluray-1080p Remux", S::BlurayRaw, 1080),
            Quality::Bluray2160pRemux => (21, "Bluray-2160p Remux", S::BlurayRaw, 2160),
            Quality::Bluray576p => (22, "Bluray-576p", S::Bluray, 576),
        }
    }

    pub const fn id(self) -> i32 {
        self.info().0
    }

    pub const fn name(self) -> &'static str {
        self.info().1
    }

    pub const fn source(self) -> QualitySource {
        self.info().2
    }

    pub const fn resolution(self) -> i32 {
        self.info().3
    }

    pub fn from_id(id: i32) -> Option<Quality> {
        Quality::ALL.into_iter().find(|quality| quality.id() == id)
    }

    /// Sonarr's `QualityFinder.FindBySourceAndResolution`.
    pub fn find(source: QualitySource, resolution: i32) -> Quality {
        if let Some(quality) = Quality::ALL.into_iter().find(|quality| quality.source() == source && quality.resolution() == resolution) {
            return quality;
        }
        // 576p from TV or the web is not rolled up to Bluray-576p.
        if resolution < 720 {
            match source {
                QualitySource::Television => return Quality::Sdtv,
                QualitySource::Web => return Quality::WebDl480p,
                QualitySource::WebRip => return Quality::WebRip480p,
                _ => {}
            }
        }
        let mut same: Vec<Quality> = Quality::ALL.into_iter().filter(|quality| quality.resolution() == resolution).collect();
        same.sort_by_key(|quality| quality.source());
        same.into_iter().find(|quality| quality.source() >= source).unwrap_or(Quality::Unknown)
    }
}

impl Serialize for Quality {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Quality", 4)?;
        out.serialize_field("id", &self.id())?;
        out.serialize_field("name", self.name())?;
        out.serialize_field("source", &self.source())?;
        out.serialize_field("resolution", &self.resolution())?;
        out.end()
    }
}

/// How a part of the quality was found (Sonarr's `QualityDetectionSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DetectionSource {
    #[default]
    Unknown,
    Name,
    Extension,
}

/// Proper, repack and version (Sonarr's `Revision`). Anime `v2` is version 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub version: u32,
    pub real: u32,
    pub is_repack: bool,
}

impl Default for Revision {
    fn default() -> Self {
        Self { version: 1, real: 0, is_repack: false }
    }
}

/// Sonarr's `QualityModel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityModel {
    pub quality: Quality,
    pub revision: Revision,
    #[serde(skip)]
    pub source_detection: DetectionSource,
    #[serde(skip)]
    pub resolution_detection: DetectionSource,
    #[serde(skip)]
    pub revision_detection: DetectionSource,
}

impl Default for QualityModel {
    fn default() -> Self {
        Self {
            quality: Quality::Unknown,
            revision: Revision::default(),
            source_detection: DetectionSource::Unknown,
            resolution_detection: DetectionSource::Unknown,
            revision_detection: DetectionSource::Unknown,
        }
    }
}

/// A resolution read from a title (Sonarr's `Resolution`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    Unknown,
    R360p,
    R480p,
    R540p,
    R576p,
    R720p,
    R1080p,
    R2160p,
}

impl Resolution {
    pub const fn pixels(self) -> i32 {
        match self {
            Resolution::Unknown => 0,
            Resolution::R360p => 360,
            Resolution::R480p => 480,
            Resolution::R540p => 540,
            Resolution::R576p => 576,
            Resolution::R720p => 720,
            Resolution::R1080p => 1080,
            Resolution::R2160p => 2160,
        }
    }

    fn is_sd(self) -> bool {
        matches!(self, Resolution::R360p | Resolution::R480p | Resolution::R540p | Resolution::R576p)
    }
}

/// Sonarr's `MediaFileExtensions`: video extensions and the quality each implies.
const MEDIA_EXTENSIONS: &[(&str, Quality)] = &[
    (".webm", Quality::Unknown),
    (".m4v", Quality::Sdtv),
    (".3gp", Quality::Sdtv),
    (".nsv", Quality::Sdtv),
    (".ty", Quality::Sdtv),
    (".strm", Quality::Sdtv),
    (".rm", Quality::Sdtv),
    (".rmvb", Quality::Sdtv),
    (".m3u", Quality::Sdtv),
    (".ifo", Quality::Sdtv),
    (".mov", Quality::Sdtv),
    (".qt", Quality::Sdtv),
    (".divx", Quality::Sdtv),
    (".xvid", Quality::Sdtv),
    (".bivx", Quality::Sdtv),
    (".nrg", Quality::Sdtv),
    (".pva", Quality::Sdtv),
    (".wmv", Quality::Sdtv),
    (".asf", Quality::Sdtv),
    (".asx", Quality::Sdtv),
    (".ogm", Quality::Sdtv),
    (".ogv", Quality::Sdtv),
    (".m2v", Quality::Sdtv),
    (".avi", Quality::Sdtv),
    (".bin", Quality::Sdtv),
    (".dat", Quality::Sdtv),
    (".dvr-ms", Quality::Sdtv),
    (".mpg", Quality::Sdtv),
    (".mpeg", Quality::Sdtv),
    (".mp4", Quality::Sdtv),
    (".avc", Quality::Sdtv),
    (".vp3", Quality::Sdtv),
    (".svq3", Quality::Sdtv),
    (".nuv", Quality::Sdtv),
    (".viv", Quality::Sdtv),
    (".dv", Quality::Sdtv),
    (".fli", Quality::Sdtv),
    (".flv", Quality::Sdtv),
    (".wpl", Quality::Sdtv),
    (".img", Quality::Dvd),
    (".iso", Quality::Dvd),
    (".vob", Quality::Dvd),
    (".mkv", Quality::Hdtv720p),
    (".ts", Quality::Hdtv720p),
    (".wtv", Quality::Hdtv720p),
    (".m2ts", Quality::Bluray720p),
];

const USENET_EXTENSIONS: &[&str] = &[".par2", ".nzb"];

/// The quality a file extension implies (`.mkv` → HDTV-720p), Unknown when it is not a video extension.
pub fn quality_for_extension(extension: &str) -> Quality {
    let extension = extension.to_lowercase();
    MEDIA_EXTENSIONS.iter().find(|(known, _)| *known == extension).map_or(Quality::Unknown, |(_, quality)| *quality)
}

/// Whether the extension is one Sonarr treats as video.
pub fn is_media_extension(extension: &str) -> bool {
    let extension = extension.to_lowercase();
    MEDIA_EXTENSIONS.iter().any(|(known, _)| *known == extension)
}

static FILE_EXTENSION: LazyLock<DotnetRegex> = LazyLock::new(|| DotnetRegex::of(r"\.[a-z0-9]{2,4}$"));

/// Strips a trailing video or usenet extension (`FileExtensions.RemoveFileExtension`).
pub fn remove_file_extension(title: &str) -> String {
    FILE_EXTENSION.replace_all_with(title, |found| {
        let extension = found.get(0).map_or("", |m| m.as_str());
        let lower = extension.to_lowercase();
        if is_media_extension(&lower) || USENET_EXTENSIONS.contains(&lower.as_str()) { String::new() } else { extension.to_string() }
    })
}

/// .NET's `Path.GetExtension`: from the last dot of the last path segment, or "".
fn path_extension(name: &str) -> &str {
    let segment_start = name.rfind(['/', '\\']).map_or(0, |index| index + 1);
    match name[segment_start..].rfind('.') {
        Some(dot) if segment_start + dot + 1 < name.len() => &name[segment_start + dot..],
        _ => "",
    }
}

struct Regexes {
    source: DotnetRegex,
    raw_hd: DotnetRegex,
    mpeg2: DotnetRegex,
    proper: DotnetRegex,
    repack: DotnetRegex,
    version: DotnetRegex,
    real: DotnetRegex,
    resolution: DotnetRegex,
    alternative_resolution: DotnetRegex,
    codec: DotnetRegex,
    other_source: DotnetRegex,
    anime_bluray: DotnetRegex,
    anime_web_dl: DotnetRegex,
    high_def_pdtv: DotnetRegex,
    remux: DotnetRegex,
}

static REGEXES: LazyLock<Regexes> = LazyLock::new(|| {
    let compile = |pattern: &crate::dotnet::Pattern| DotnetRegex::new(pattern).expect("Sonarr's quality patterns compile");
    Regexes {
        source: compile(&p::QUALITY_PARSER_SOURCE_REGEX),
        raw_hd: compile(&p::QUALITY_PARSER_RAW_HD_REGEX),
        mpeg2: compile(&p::QUALITY_PARSER_MPEG2_REGEX),
        proper: compile(&p::QUALITY_PARSER_PROPER_REGEX),
        repack: compile(&p::QUALITY_PARSER_REPACK_REGEX),
        version: compile(&p::QUALITY_PARSER_VERSION_REGEX),
        real: compile(&p::QUALITY_PARSER_REAL_REGEX),
        resolution: compile(&p::QUALITY_PARSER_RESOLUTION_REGEX),
        alternative_resolution: compile(&p::QUALITY_PARSER_ALTERNATIVE_RESOLUTION_REGEX),
        codec: compile(&p::QUALITY_PARSER_CODEC_REGEX),
        other_source: compile(&p::QUALITY_PARSER_OTHER_SOURCE_REGEX),
        anime_bluray: compile(&p::QUALITY_PARSER_ANIME_BLURAY_REGEX),
        anime_web_dl: compile(&p::QUALITY_PARSER_ANIME_WEB_DL_REGEX),
        high_def_pdtv: compile(&p::QUALITY_PARSER_HIGH_DEF_PDTV_REGEX),
        remux: compile(&p::QUALITY_PARSER_REMUX_REGEX),
    }
});

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Quality of a release title or file name, falling back to the file extension.
pub fn parse_quality(name: &str) -> QualityModel {
    if name.trim().is_empty() {
        return QualityModel::default();
    }
    let name = name.trim();
    let mut result = parse_quality_name(name);
    if result.quality == Quality::Unknown && !name.contains('\0') {
        result.quality = quality_for_extension(path_extension(name));
        result.source_detection = DetectionSource::Extension;
        result.resolution_detection = DetectionSource::Extension;
    }
    result
}

/// Quality from the words of a title alone (Sonarr's `ParseQualityName`).
pub fn parse_quality_name(name: &str) -> QualityModel {
    let r = &*REGEXES;
    let normalized = name.replace('_', " ");
    let normalized = normalized.trim();
    let mut result = parse_modifiers(name, normalized);

    if r.raw_hd.is_match(normalized) {
        result.source_detection = DetectionSource::Name;
        result.resolution_detection = DetectionSource::Name;
        result.quality = Quality::RawHd;
        return result;
    }

    let source_match = r.source.find_all(normalized).pop();
    let resolution = parse_resolution(normalized);
    let codec = r.codec.find(normalized);
    let codec_has = |name: &str| codec.as_ref().is_some_and(|found| found.success(name));
    let remux = r.remux.is_match(normalized);

    if resolution != Resolution::Unknown {
        result.resolution_detection = DetectionSource::Name;
    }

    let done = |mut result: QualityModel, quality: Quality| {
        result.quality = quality;
        result
    };

    if let Some(source) = &source_match {
        result.source_detection = DetectionSource::Name;
        if let Some(quality) = quality_from_source(source, resolution, remux, name, normalized, &codec_has, &mut result) {
            return done(result, quality);
        }
    }

    if source_match.is_none() && remux && resolution != Resolution::Unknown {
        result.source_detection = DetectionSource::Unknown;
        match resolution {
            Resolution::R480p => return done(result, Quality::Bluray480p),
            Resolution::R720p => return done(result, Quality::Bluray720p),
            Resolution::R2160p => return done(result, Quality::Bluray2160pRemux),
            Resolution::R1080p => return done(result, Quality::Bluray1080pRemux),
            _ => {}
        }
    }

    if r.anime_bluray.is_match(normalized) {
        result.source_detection = DetectionSource::Name;
        if resolution.is_sd() || contains_ignore_case(normalized, "480p") {
            result.resolution_detection = DetectionSource::Name;
            return done(result, Quality::Dvd);
        }
        if resolution == Resolution::R1080p || contains_ignore_case(normalized, "1080p") {
            result.resolution_detection = DetectionSource::Name;
            return done(result, if remux { Quality::Bluray1080pRemux } else { Quality::Bluray1080p });
        }
        if resolution == Resolution::R2160p || contains_ignore_case(normalized, "2160p") {
            result.resolution_detection = DetectionSource::Name;
            return done(result, if remux { Quality::Bluray2160pRemux } else { Quality::Bluray2160p });
        }
        if remux && resolution != Resolution::R720p {
            return done(result, Quality::Bluray1080pRemux);
        }
        return done(result, Quality::Bluray720p);
    }

    if r.anime_web_dl.is_match(normalized) {
        result.source_detection = DetectionSource::Name;
        if resolution.is_sd() || contains_ignore_case(normalized, "480p") {
            result.resolution_detection = DetectionSource::Name;
            return done(result, Quality::WebDl480p);
        }
        if resolution == Resolution::R1080p || contains_ignore_case(normalized, "1080p") {
            result.resolution_detection = DetectionSource::Name;
            return done(result, Quality::WebDl1080p);
        }
        if resolution == Resolution::R2160p || contains_ignore_case(normalized, "2160p") {
            result.resolution_detection = DetectionSource::Name;
            return done(result, Quality::WebDl2160p);
        }
        return done(result, Quality::WebDl720p);
    }

    if resolution != Resolution::Unknown {
        let mut source = QualitySource::Unknown;
        if remux {
            result.source_detection = DetectionSource::Name;
            source = QualitySource::BlurayRaw;
        } else {
            let quality = quality_for_extension(path_extension(name));
            if quality != Quality::Unknown {
                result.source_detection = DetectionSource::Extension;
                source = quality.source();
            }
        }
        let pick = |fallback: Quality, pixels: i32| if source == QualitySource::Unknown { fallback } else { Quality::find(source, pixels) };
        match resolution {
            Resolution::R2160p => {
                result.resolution_detection = DetectionSource::Name;
                return done(result, pick(Quality::Hdtv2160p, 2160));
            }
            Resolution::R1080p => {
                result.resolution_detection = DetectionSource::Name;
                return done(result, pick(Quality::Hdtv1080p, 1080));
            }
            Resolution::R720p => {
                result.resolution_detection = DetectionSource::Name;
                return done(result, pick(Quality::Hdtv720p, 720));
            }
            resolution if resolution.is_sd() => {
                result.resolution_detection = DetectionSource::Name;
                return done(result, pick(Quality::Sdtv, 480));
            }
            _ => {}
        }
    }

    if codec_has("x264") {
        return done(result, Quality::Sdtv);
    }

    if normalized.contains("848x480") {
        result.resolution_detection = DetectionSource::Name;
        if normalized.contains("dvd") {
            result.source_detection = DetectionSource::Name;
            return done(result, Quality::Dvd);
        }
        if contains_ignore_case(normalized, "bluray") {
            result.source_detection = DetectionSource::Name;
            return done(result, Quality::Bluray480p);
        }
        return done(result, Quality::Sdtv);
    }

    for (pixels, bluray, other) in
        [("1280x720", Quality::Bluray720p, Quality::Hdtv720p), ("1920x1080", Quality::Bluray1080p, Quality::Hdtv1080p)]
    {
        if contains_ignore_case(normalized, pixels) {
            result.resolution_detection = DetectionSource::Name;
            if contains_ignore_case(normalized, "bluray") {
                result.source_detection = DetectionSource::Name;
                return done(result, bluray);
            }
            return done(result, other);
        }
    }

    for (word, quality) in
        [("bluray720p", Quality::Bluray720p), ("bluray1080p", Quality::Bluray1080p), ("bluray2160p", Quality::Bluray2160p)]
    {
        if contains_ignore_case(normalized, word) {
            result.source_detection = DetectionSource::Name;
            result.resolution_detection = DetectionSource::Name;
            return done(result, quality);
        }
    }

    if let Some(found) = r.other_source.find(normalized) {
        let quality = if found.success("sdtv") {
            Quality::Sdtv
        } else if found.success("hdtv") {
            Quality::Hdtv720p
        } else {
            Quality::Unknown
        };
        if quality != Quality::Unknown {
            result.source_detection = DetectionSource::Name;
            result.quality = quality;
        }
    }
    result
}

/// The part of `ParseQualityName` that runs when a source word was found. `None` falls through.
fn quality_from_source(
    source: &DotnetMatch,
    resolution: Resolution,
    remux: bool,
    name: &str,
    normalized: &str,
    codec_has: &dyn Fn(&str) -> bool,
    result: &mut QualityModel,
) -> Option<Quality> {
    let r = &*REGEXES;
    if source.success("bluray") {
        if codec_has("xvid") || codec_has("divx") {
            return Some(Quality::Bluray480p);
        }
        return Some(match resolution {
            Resolution::R2160p => {
                if remux {
                    Quality::Bluray2160pRemux
                } else {
                    Quality::Bluray2160p
                }
            }
            Resolution::R1080p => {
                if remux {
                    Quality::Bluray1080pRemux
                } else {
                    Quality::Bluray1080p
                }
            }
            Resolution::R576p => Quality::Bluray576p,
            Resolution::R360p | Resolution::R480p | Resolution::R540p => Quality::Bluray480p,
            _ if remux && resolution != Resolution::R720p => Quality::Bluray1080pRemux,
            _ => Quality::Bluray720p,
        });
    }
    if source.success("webdl") {
        return Some(match resolution {
            Resolution::R2160p => Quality::WebDl2160p,
            Resolution::R1080p => Quality::WebDl1080p,
            Resolution::R720p => Quality::WebDl720p,
            _ if name.contains("[WEBDL]") => Quality::WebDl720p,
            _ => Quality::WebDl480p,
        });
    }
    if source.success("webrip") {
        return Some(match resolution {
            Resolution::R2160p => Quality::WebRip2160p,
            Resolution::R1080p => Quality::WebRip1080p,
            Resolution::R720p => Quality::WebRip720p,
            _ => Quality::WebRip480p,
        });
    }
    if source.success("hdtv") {
        if r.mpeg2.is_match(normalized) {
            return Some(Quality::RawHd);
        }
        return Some(match resolution {
            Resolution::R2160p => Quality::Hdtv2160p,
            Resolution::R1080p => Quality::Hdtv1080p,
            Resolution::R720p => Quality::Hdtv720p,
            _ if name.contains("[HDTV]") => Quality::Hdtv720p,
            _ => Quality::Sdtv,
        });
    }
    if source.success("bdrip") || source.success("brrip") {
        return Some(match resolution {
            Resolution::R720p => Quality::Bluray720p,
            Resolution::R1080p => Quality::Bluray1080p,
            Resolution::R2160p => Quality::Bluray2160p,
            _ => Quality::Bluray480p,
        });
    }
    if source.success("dvd") {
        return Some(Quality::Dvd);
    }
    if source.success("pdtv") || source.success("sdtv") || source.success("dsr") || source.success("tvrip") {
        if resolution == Resolution::R1080p || contains_ignore_case(normalized, "1080p") {
            return Some(Quality::Hdtv1080p);
        }
        if resolution == Resolution::R720p || contains_ignore_case(normalized, "720p") {
            return Some(Quality::Hdtv720p);
        }
        if r.high_def_pdtv.is_match(normalized) {
            result.resolution_detection = DetectionSource::Name;
            return Some(Quality::Hdtv720p);
        }
        return Some(Quality::Sdtv);
    }
    None
}

/// The resolution named in a title.
pub fn parse_resolution(name: &str) -> Resolution {
    let r = &*REGEXES;
    let found = r.resolution.find(name);
    let alternative = r.alternative_resolution.find(name);
    let has = |name: &str| found.as_ref().is_some_and(|found| found.success(name));
    for (group, resolution) in [
        ("R360p", Resolution::R360p),
        ("R480p", Resolution::R480p),
        ("R540p", Resolution::R540p),
        ("R576p", Resolution::R576p),
        ("R720p", Resolution::R720p),
        ("R1080p", Resolution::R1080p),
        ("R2160p", Resolution::R2160p),
    ] {
        if has(group) {
            return resolution;
        }
    }
    if alternative.is_some_and(|found| found.success("R2160p")) {
        return Resolution::R2160p;
    }
    Resolution::Unknown
}

fn parse_modifiers(name: &str, normalized: &str) -> QualityModel {
    let r = &*REGEXES;
    let mut result = QualityModel::default();
    let version: Option<u32> = r.version.find(normalized).and_then(|found| found.value("version").parse().ok());
    if let Some(version) = version {
        result.revision.version = version;
        result.revision_detection = DetectionSource::Name;
    }
    if r.proper.is_match(normalized) {
        result.revision.version = version.map_or(2, |version| version + 1);
        result.revision_detection = DetectionSource::Name;
    }
    if r.repack.is_match(normalized) {
        result.revision.version = version.map_or(2, |version| version + 1);
        result.revision.is_repack = true;
        result.revision_detection = DetectionSource::Name;
    }
    let real = r.real.find_all(name).len();
    if real > 0 {
        result.revision.real = u32::try_from(real).unwrap_or(u32::MAX);
        result.revision_detection = DetectionSource::Name;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_stripped_and_read() {
        assert_eq!(remove_file_extension("Show.S01E01.720p.mkv"), "Show.S01E01.720p");
        assert_eq!(remove_file_extension("Show.S01E01.nzb"), "Show.S01E01");
        assert_eq!(remove_file_extension("Show.S01E01.DD5.1"), "Show.S01E01.DD5.1");
        assert_eq!(parse_quality("Show.S01E01.mkv").quality, Quality::Hdtv720p);
    }

    #[test]
    fn finder_falls_back_like_sonarr() {
        assert_eq!(Quality::find(QualitySource::Bluray, 1080), Quality::Bluray1080p);
        assert_eq!(Quality::find(QualitySource::Television, 576), Quality::Sdtv);
    }
}
