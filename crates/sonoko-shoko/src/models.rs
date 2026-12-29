//! Shoko REST API v3 shapes, as Shoko v6.0.1 serializes them.
//!
//! Shoko writes JSON with Newtonsoft in PascalCase and includes nulls. Enums
//! such as the anime type arrive as strings. Times are kept as the strings
//! Shoko sends: the mirror stores them as they are and never computes with
//! them. Only the fields Sonoko uses are declared; the rest are ignored.

use serde::Deserialize;

/// A page of results: `{Total, List}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ListResult<T> {
    pub total: i64,
    pub list: Vec<T>,
}

/// `POST /api/v3/Auth/SignIn`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ApiToken {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "UserID")]
    pub user_id: i64,
    pub username: String,
    pub device: String,
    pub expires_at: Option<String>,
    pub token: String,
}

/// `GET /api/v3/Init/Version`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ComponentVersionSet {
    pub server: ComponentVersion,
    #[serde(rename = "WebUI")]
    pub web_ui: Option<ComponentVersion>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ComponentVersion {
    pub version: String,
    pub release_channel: Option<String>,
    pub commit: Option<String>,
    pub tag: Option<String>,
    pub release_date: Option<String>,
}

/// One entry of `GET /api/v3/Suspension`: a service Shoko can pause, such as
/// "AniDB HTTP", and whether it is paused now.
#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SuspensionProviderStatus {
    #[serde(rename = "ID")]
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub is_suspended: bool,
    pub resumes_at: Option<String>,
    pub retry_after_seconds: Option<i64>,
    #[serde(default)]
    pub suspensions: Vec<SuspensionDetails>,
}

impl SuspensionProviderStatus {
    /// Whether this provider pauses AniDB traffic (Shoko names them "AniDB HTTP", "AniDB UDP" and "AniDB MyList").
    pub fn is_anidb(&self) -> bool {
        self.name.starts_with("AniDB")
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct SuspensionDetails {
    pub kind: String,
    pub reason: Option<String>,
    pub raised_at: Option<String>,
    pub resumes_at: Option<String>,
}

/// An AniDB anime as Shoko caches it: `GET /api/v3/Series/AniDB`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AnidbAnime {
    #[serde(rename = "ID")]
    pub id: i64,
    /// The Shoko series made from this anime; `None` when Shoko has it cached but not in the collection.
    #[serde(rename = "ShokoID")]
    pub shoko_id: Option<i64>,
    /// Shoko's AnimeType name: `TVSeries`, `OVA`, `Movie`, `Web`, `TVSpecial`, `MusicVideo`, `Other`, ...
    #[serde(rename = "Type")]
    pub kind: String,
    pub title: String,
    pub titles: Option<Vec<Title>>,
    pub description: Option<String>,
    /// Partial dates allowed: `2026`, `2026-10` or `2026-10-05`.
    pub air_date: Option<String>,
    pub end_date: Option<String>,
    #[serde(default)]
    pub restricted: bool,
    pub poster: Option<Image>,
    /// Number of regular episodes, when known.
    pub episode_count: Option<i64>,
}

/// One AniDB search hit. Title-dump hits for anime Shoko has not cached carry little more than the id and titles.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AnidbSearchResult {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "ShokoID", default)]
    pub shoko_id: Option<i64>,
    #[serde(rename = "Type", default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub titles: Option<Vec<Title>>,
    #[serde(default)]
    pub air_date: Option<String>,
    #[serde(default)]
    pub episode_count: Option<i64>,
    #[serde(default)]
    pub poster: Option<Image>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Title {
    pub name: String,
    pub language: String,
    /// `Main`, `Official`, `Short`, `Synonym`, `TitleCard`, `KanjiReading` or `None`.
    #[serde(rename = "Type")]
    pub kind: String,
    #[serde(default)]
    pub default: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Image {
    #[serde(rename = "UID")]
    pub uid: String,
}

impl Image {
    /// The route Shoko serves this image at, relative to its base URL.
    pub fn route(&self) -> String {
        format!("/api/v3/Image/{}", self.uid)
    }
}

/// A relation between two AniDB anime: `GET /api/v3/Series/AniDB/Relations`.
/// Shoko lists every relation in both directions.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SeriesRelation {
    #[serde(rename = "IDs")]
    pub ids: RelationIds,
    #[serde(rename = "RelatedIDs")]
    pub related_ids: RelationIds,
    /// Shoko's RelationType name: `Sequel`, `Prequel`, `SideStory`, `MainStory`, ...
    #[serde(rename = "Type")]
    pub kind: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RelationIds {
    pub shoko: Option<i64>,
    #[serde(rename = "AniDB")]
    pub anidb: Option<i64>,
}

/// An AniDB episode: `GET /api/v3/Episode/AniDB`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AnidbEpisode {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "AnimeID")]
    pub anime_id: i64,
    /// `Episode`, `Credits`, `Special`, `Trailer`, `Parody` or `Other`.
    #[serde(rename = "Type")]
    pub kind: String,
    pub episode_number: i64,
    pub air_date: Option<String>,
    pub title: Option<String>,
    pub titles: Option<Vec<Title>>,
}

/// A file's media information: `GET /api/v3/File/{id}?include=MediaInfo`, the parts Sonoko reads.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FileMedia {
    #[serde(rename = "ID")]
    pub id: i64,
    /// Absent until Shoko has read the file's media information.
    pub media_info: Option<MediaInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaInfo {
    #[serde(default)]
    pub audio: Vec<AudioStream>,
}

/// One audio stream: its three-letter language code (`eng`, `jpn`, `unk`) and Shoko's language name.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AudioStream {
    pub language_code: Option<String>,
    pub language: Option<String>,
}

impl MediaInfo {
    /// The audio streams' languages, lower case (`english`, `japanese`), `unknown` for a stream with none, each once.
    pub fn audio_languages(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for stream in &self.audio {
            // `LanguageCode` is MediaInfo's own tag, which can carry a region (`en-US`); `Language` is Shoko's name for
            // it (`English`), or `None`/`Unknown` when Shoko could not tell.
            let code = stream.language_code.as_deref().unwrap_or("").trim().to_ascii_lowercase();
            let base = code.split(['-', '_']).next().unwrap_or("").to_string();
            let name = stream.language.as_deref().map(str::to_lowercase).filter(|name| !matches!(name.as_str(), "" | "none" | "unknown"));
            let language = match base.as_str() {
                "eng" | "en" => "english".to_string(),
                "jpn" | "ja" | "jp" => "japanese".to_string(),
                "" | "unk" | "und" | "mis" | "zxx" => name.unwrap_or_else(|| "unknown".to_string()),
                _ => name.unwrap_or(code),
            };
            if !out.contains(&language) {
                out.push(language);
            }
        }
        out
    }
}

/// A file Shoko knows: `GET /api/v3/File?include=XRefs,AbsolutePaths,ReleaseInfo`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct File {
    #[serde(rename = "ID")]
    pub id: i64,
    /// File-to-episode links; present when `XRefs` is included.
    #[serde(rename = "SeriesIDs")]
    pub series_ids: Option<Vec<FileCrossReference>>,
    pub size: i64,
    #[serde(default)]
    pub is_ignored: bool,
    #[serde(default)]
    pub hashes: Vec<HashDigest>,
    #[serde(default)]
    pub locations: Vec<FileLocation>,
    pub resolution: Option<String>,
    pub release: Option<ReleaseInfo>,
}

impl File {
    /// The value of one hash, by Shoko's hash type name (`ED2K`, `CRC32`, `MD5`, `SHA1`).
    pub fn hash(&self, kind: &str) -> Option<&str> {
        self.hashes.iter().find(|hash| hash.kind.eq_ignore_ascii_case(kind)).map(|hash| hash.value.as_str())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct HashDigest {
    #[serde(rename = "Type")]
    pub kind: String,
    pub value: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FileLocation {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "FileID")]
    pub file_id: i64,
    #[serde(rename = "ManagedFolderID")]
    pub managed_folder_id: i64,
    pub relative_path: String,
    /// Present when `AbsolutePaths` is included.
    pub absolute_path: Option<String>,
    #[serde(default)]
    pub is_accessible: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FileCrossReference {
    #[serde(rename = "SeriesID")]
    pub series_id: CrossReferenceIds,
    #[serde(rename = "EpisodeIDs")]
    pub episode_ids: Vec<EpisodeCrossReference>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CrossReferenceIds {
    #[serde(rename = "ID")]
    pub id: Option<i64>,
    #[serde(rename = "AniDB")]
    pub anidb: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EpisodeCrossReference {
    #[serde(rename = "ID")]
    pub id: Option<i64>,
    #[serde(rename = "AniDB")]
    pub anidb: i64,
    pub percentage: CrossReferencePercentage,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct CrossReferencePercentage {
    pub start: i64,
    pub end: i64,
    /// How much of the episode this file holds, 0–100.
    pub size: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReleaseInfo {
    pub version: Option<i64>,
    pub original_filename: Option<String>,
    pub group: Option<ReleaseGroup>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ReleaseGroup {
    #[serde(rename = "ID")]
    pub id: Option<String>,
    pub name: Option<String>,
    pub short_name: Option<String>,
}

/// A Shoko managed folder: `GET /api/v3/ManagedFolder`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ManagedFolder {
    #[serde(rename = "ID")]
    pub id: i64,
    pub name: String,
    pub path: String,
    /// Flags as a string: `None`, `Source`, `Destination` or `Both` (Newtonsoft may also write `Source, Destination`).
    pub drop_folder_type: String,
}

impl ManagedFolder {
    pub fn is_drop_source(&self) -> bool {
        self.drop_folder_type.contains("Source") || self.drop_folder_type.contains("Both")
    }

    pub fn is_drop_destination(&self) -> bool {
        self.drop_folder_type.contains("Destination") || self.drop_folder_type.contains("Both")
    }
}

/// `GET /api/plugin/sonoko/v1/status` from the companion plugin (camelCase JSON).
#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginStatus {
    pub plugin: String,
    pub version: Option<String>,
    pub api_version: i64,
    #[serde(default)]
    pub enabled: bool,
}

// ── Series and groups (`GET /api/v3/Series`, `/api/v3/Group`) ─────────────

/// A Shoko series, the parts Sonoko reads to keep Shoko's groups in step with its franchises.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ShokoSeries {
    #[serde(default)]
    pub name: String,
    #[serde(rename = "IDs")]
    pub ids: ShokoSeriesIds,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ShokoSeriesIds {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(default)]
    pub parent_group: i64,
    #[serde(default)]
    pub top_level_group: i64,
    #[serde(rename = "AniDB", default)]
    pub anidb: i64,
}

/// A Shoko group.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ShokoGroup {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub has_custom_name: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub has_custom_description: bool,
    #[serde(rename = "IDs")]
    pub ids: ShokoGroupIds,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ShokoGroupIds {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(default)]
    pub main_series: i64,
    /// The series the user chose to stand for the group, if any.
    #[serde(default)]
    pub preferred_series: Option<i64>,
    #[serde(default)]
    pub parent_group: Option<i64>,
    #[serde(default)]
    pub top_level_group: i64,
}

/// A TMDB season, as Shoko keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TmdbSeason {
    /// A number, or 24 hexadecimal digits for a season of an alternate ordering.
    #[serde(rename = "ID")]
    pub id: String,
    #[serde(rename = "ShowID")]
    pub show_id: i64,
    #[serde(rename = "SeasonNumber", default)]
    pub number: i64,
    #[serde(rename = "Title", default)]
    pub title: String,
}

/// A TMDB show, as Shoko keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TmdbShow {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "TvdbID", default)]
    pub tvdb_id: Option<i64>,
    #[serde(rename = "Title", default)]
    pub title: String,
}

/// A TMDB episode, as Shoko keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TmdbEpisode {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "SeasonNumber", default)]
    pub season_number: i64,
    #[serde(rename = "EpisodeNumber", default)]
    pub episode_number: i64,
    #[serde(rename = "ShowID", default)]
    pub show_id: i64,
    /// A number in TMDB's own order.
    #[serde(rename = "SeasonID", default)]
    pub season_id: String,
}

/// Shoko's link from an AniDB episode to a TMDB one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TmdbEpisodeLink {
    #[serde(rename = "AnidbEpisodeID")]
    pub anidb_episode: i64,
    #[serde(rename = "TmdbShowID", default)]
    pub show: i64,
    /// 0 when the episode is linked to none.
    #[serde(rename = "TmdbEpisodeID", default)]
    pub episode: i64,
}

/// A TMDB film, as Shoko keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TmdbMovie {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "CollectionID", default)]
    pub collection_id: Option<i64>,
}

/// What a group create or update sets. `None` leaves a detail as it is (on create: Shoko's automatic name and
/// description, top level).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupWrite {
    /// Series moved into the group (directly, out of their groups).
    pub series: Vec<i64>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub preferred_series: Option<i64>,
    pub parent_group: Option<i64>,
}

/// A group's user data for the signed-in user (`/api/v3/Group/{id}/UserData`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct GroupUserData {
    #[serde(default)]
    pub user_tags: Vec<String>,
}

/// An image as Shoko lists it. `uid` is made from the source and resource ID, so it is the same in every Shoko.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ShokoImage {
    #[serde(rename = "UID")]
    pub uid: String,
    #[serde(default)]
    pub source: serde_json::Value,
    #[serde(rename = "ResourceID", default)]
    pub resource_id: String,
    #[serde(default)]
    pub content_type: String,
    /// The entity's own preferred image of its type.
    #[serde(default)]
    pub preferred: bool,
    /// Shoko holds the file (else only where to download it).
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub language_code: Option<String>,
    #[serde(default)]
    pub width: Option<i64>,
    #[serde(default)]
    pub height: Option<i64>,
}

/// What images can be linked to: a Shoko series or episode, or a TMDB show (`Series`), season, film or collection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageEntity {
    /// `Shoko` or `TMDB`.
    pub source: &'static str,
    /// `Series`, `Episode`, `Season`, `Movie` or `Collection`.
    pub kind: &'static str,
    pub id: String,
}

/// An image's link to an entity: whether it is the entity's preferred one of a type, and offered at all.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ImageLink {
    #[serde(rename = "ID")]
    pub id: i64,
    #[serde(rename = "ImageID")]
    pub image_id: String,
    #[serde(default)]
    pub is_enabled: bool,
    #[serde(default)]
    pub is_desired: bool,
    #[serde(default)]
    pub is_preferred: bool,
}

impl ShokoImage {
    pub fn source_name(&self) -> String {
        match &self.source {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }
}

/// An entity's images by type (`GET /api/v3/Group/{id}/Images`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ShokoImages {
    #[serde(default)]
    pub posters: Vec<ShokoImage>,
    #[serde(default)]
    pub backdrops: Vec<ShokoImage>,
    #[serde(default)]
    pub banners: Vec<ShokoImage>,
    #[serde(default)]
    pub logos: Vec<ShokoImage>,
    #[serde(default)]
    pub discs: Vec<ShokoImage>,
}

impl ShokoImages {
    /// The preferred image of each type, by the type's name in image routes (Primary, Backdrop, Banner, Logo, Disc).
    pub fn preferred(&self) -> Vec<(&'static str, &ShokoImage)> {
        [("Primary", &self.posters), ("Backdrop", &self.backdrops), ("Banner", &self.banners), ("Logo", &self.logos), ("Disc", &self.discs)]
            .into_iter()
            .filter_map(|(kind, list)| list.iter().find(|image| image.preferred).map(|image| (kind, image)))
            .collect()
    }
}

// ── Airing calendar (`GET /api/v3/AiringSchedule/Calendar`) ────────────────

/// One day of Shoko's airing calendar.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AiringCalendarDay {
    #[serde(default)]
    pub episodes: Vec<AiringCalendarEpisode>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AiringCalendarEpisode {
    /// The preferred airing of the episode that day.
    pub lead: AiringCalendarEntry,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AiringCalendarEntry {
    /// When it airs, with an offset in the requested time zone.
    pub time: String,
    #[serde(default)]
    pub is_all_day: bool,
    pub airing: EpisodeAiring,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct EpisodeAiring {
    #[serde(default)]
    pub is_date_only: bool,
    #[serde(default)]
    pub is_estimated: bool,
    #[serde(rename = "IDs", default)]
    pub ids: AiringIds,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AiringIds {
    #[serde(default)]
    pub anidb_episode: Option<i64>,
    #[serde(default)]
    pub anidb_anime: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shoko passes MediaInfo's language tag through, region and all.
    #[test]
    fn audio_languages_read_regions_and_names() {
        let info: MediaInfo = serde_json::from_value(serde_json::json!({ "Audio": [
            { "LanguageCode": "en-US", "Language": "None" },
            { "LanguageCode": "ja-JP", "Language": "Japanese" },
            { "LanguageCode": "jpn", "Language": "Japanese" },
            { "LanguageCode": null, "Language": "English" },
            { "LanguageCode": "fr", "Language": "French" },
            { "LanguageCode": "und", "Language": "Unknown" },
        ] }))
        .unwrap();
        assert_eq!(info.audio_languages(), ["english", "japanese", "french", "unknown"]);
    }
}
