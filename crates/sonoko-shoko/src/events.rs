//! Messages from Shoko's aggregate hub, turned into what Sonoko acts on.
//!
//! Shoko names each message `<feed>:<subject>` (for example `file:deleted` or
//! `metadata:series.updated`) and sends one argument, a PascalCase object.

use serde::Deserialize;
use serde_json::Value;

use crate::models::SuspensionProviderStatus;

/// The feeds Sonoko joins.
pub const FEEDS: &[&str] = &["metadata", "file", "release", "managedfolder", "suspension"];

/// A Shoko event Sonoko cares about.
#[derive(Debug, Clone, PartialEq)]
pub enum ShokoEvent {
    /// `feed.joined`: the feeds the connection is on.
    FeedsJoined(Vec<String>),
    /// `metadata:series.*` for an AniDB anime. `removed` is true for `series.removed`.
    AnimeChanged { aid: i64, reason: String, removed: bool },
    /// `metadata:episode.*` for an AniDB episode.
    EpisodeChanged { aid: i64, eid: i64, reason: String, removed: bool },
    /// A file whose links, location or release changed: `file:hashed`, `file:relocated`,
    /// `file:updated`, `release:saved` or `release:removed`. Re-read it from Shoko.
    FileChanged { file_id: i64, subject: String },
    /// `file:deleted`: one location of a file is gone.
    FileLocationDeleted { file_id: i64, location_id: i64 },
    /// `managedfolder:*`: re-read the managed folders.
    FoldersChanged,
    /// `suspension:connected`: every provider's status.
    Suspensions(Vec<SuspensionProviderStatus>),
    /// `suspension:changed`: one provider's new status.
    SuspensionChanged(SuspensionProviderStatus),
    /// Anything else, by name. Kept so it can be logged at trace level.
    Ignored(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct MetadataPayload {
    source: Option<String>,
    reason: Option<String>,
    #[serde(rename = "SeriesID")]
    series_id: Option<String>,
    #[serde(rename = "EpisodeID")]
    episode_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FilePayload {
    #[serde(rename = "FileID")]
    file_id: Option<i64>,
    #[serde(rename = "FileLocationID")]
    file_location_id: Option<i64>,
}

impl ShokoEvent {
    /// Turns a hub invocation into an event. Payloads that do not parse become [`ShokoEvent::Ignored`].
    pub fn parse(target: &str, arguments: &[Value]) -> ShokoEvent {
        let first = arguments.first().cloned().unwrap_or(Value::Null);
        let ignored = || ShokoEvent::Ignored(target.to_string());
        if target == "feed.joined" {
            return serde_json::from_value(first).map(ShokoEvent::FeedsJoined).unwrap_or_else(|_| ignored());
        }
        let Some((feed, subject)) = target.split_once(':') else { return ignored() };
        match feed {
            "metadata" => {
                let Ok(payload) = serde_json::from_value::<MetadataPayload>(first) else { return ignored() };
                // Only AniDB data is mirrored; TMDB and plugin sources are not.
                if payload.source.as_deref() != Some("AniDB") {
                    return ignored();
                }
                let reason = payload.reason.unwrap_or_else(|| "Updated".into());
                let removed = reason == "Removed";
                let aid = payload.series_id.as_deref().and_then(|id| id.parse().ok());
                if subject.starts_with("series.") {
                    return aid.map(|aid| ShokoEvent::AnimeChanged { aid, reason, removed }).unwrap_or_else(ignored);
                }
                if subject.starts_with("episode.") {
                    let eid = payload.episode_id.as_deref().and_then(|id| id.parse().ok());
                    return match (aid, eid) {
                        (Some(aid), Some(eid)) => ShokoEvent::EpisodeChanged { aid, eid, reason, removed },
                        _ => ignored(),
                    };
                }
                ignored()
            }
            "file" | "release" => {
                let Ok(payload) = serde_json::from_value::<FilePayload>(first) else { return ignored() };
                match (feed, subject) {
                    ("file", "deleted") => match (payload.file_id, payload.file_location_id) {
                        (Some(file_id), Some(location_id)) => ShokoEvent::FileLocationDeleted { file_id, location_id },
                        _ => ignored(),
                    },
                    ("file", "hashed" | "relocated" | "updated") | ("release", "saved" | "removed") => payload
                        .file_id
                        .map(|file_id| ShokoEvent::FileChanged { file_id, subject: target.to_string() })
                        .unwrap_or_else(ignored),
                    _ => ignored(),
                }
            }
            "managedfolder" => match subject {
                "added" | "updated" | "removed" => ShokoEvent::FoldersChanged,
                _ => ignored(),
            },
            "suspension" => match subject {
                "connected" => serde_json::from_value(first).map(ShokoEvent::Suspensions).unwrap_or_else(|_| ignored()),
                "changed" => serde_json::from_value(first).map(ShokoEvent::SuspensionChanged).unwrap_or_else(|_| ignored()),
                _ => ignored(),
            },
            _ => ignored(),
        }
    }
}
