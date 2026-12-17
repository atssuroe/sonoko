//! The internal event bus and its WebSocket (bible, "Internal events"): modules publish typed events; anything can
//! subscribe, and `/api/v3/ws` streams them as JSON. The ported Sonarr UI keeps its SignalR hub
//! (`/signalr/messages`) for its own messages; this stream is Sonoko's, for scripts, dashboards and future pages.
//!
//! Each message is `{"type": "download.progress", "at": "<UTC time>", "data": {...}}`. Connect with the API key
//! (`X-Api-Key` or `?apikey=`; the session cookie is not enough, as for every `/api` route) and optionally `?types=download.*,handoff.verified` to receive
//! only some types (a `prefix.*` names a family).

use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sonoko_library::LibraryEvent;
use sonoko_mirror::{HealthCheck, MirrorProgress};
use sonoko_store::{EpisodeStatusChange, GrabRow};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use crate::AppState;

/// A grab, as events name it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrabRef {
    pub grab_id: i64,
    pub franchise_id: Option<i64>,
    pub eids: Vec<i64>,
    pub release_title: String,
    pub protocol: String,
}

impl From<&GrabRow> for GrabRef {
    fn from(grab: &GrabRow) -> Self {
        Self {
            grab_id: grab.id,
            franchise_id: grab.franchise_id,
            eids: grab.eids.clone(),
            release_title: grab.release_title.clone(),
            protocol: grab.protocol.clone(),
        }
    }
}

/// Every event Sonoko publishes. The bible's core set, plus `franchise.updated`, `franchise.removed`,
/// `handoff.needs_target` and `shoko.reachable` (the pair of `shoko.unreachable`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", content = "data", rename_all_fields = "camelCase")]
pub enum Event {
    #[serde(rename = "franchise.added")]
    FranchiseAdded { franchise_id: i64 },
    /// Its settings, layout or episodes changed.
    #[serde(rename = "franchise.updated")]
    FranchiseUpdated { franchise_id: i64 },
    /// Anime left it, or other franchises were merged into it.
    #[serde(rename = "franchise.restructured")]
    FranchiseRestructured { franchise_id: i64 },
    #[serde(rename = "franchise.removed")]
    FranchiseRemoved { franchise_id: i64 },
    #[serde(rename = "entry.added")]
    EntryAdded { franchise_id: i64, aids: Vec<i64> },
    #[serde(rename = "episode.status_changed")]
    EpisodeStatusChanged { episodes: Vec<EpisodeStatusChange> },
    #[serde(rename = "release.grabbed")]
    ReleaseGrabbed {
        #[serde(flatten)]
        grab: GrabRef,
        quality: Option<String>,
        download_client: String,
        trigger: String,
    },
    #[serde(rename = "download.progress")]
    DownloadProgress {
        #[serde(flatten)]
        grab: GrabRef,
        progress: f64,
        size_left: Option<i64>,
        eta_seconds: Option<i64>,
        client_status: String,
    },
    #[serde(rename = "download.completed")]
    DownloadCompleted {
        #[serde(flatten)]
        grab: GrabRef,
        output_path: Option<String>,
    },
    #[serde(rename = "download.failed")]
    DownloadFailed {
        #[serde(flatten)]
        grab: GrabRef,
        reason: String,
    },
    #[serde(rename = "handoff.needs_target")]
    HandoffNeedsTarget {
        #[serde(flatten)]
        grab: GrabRef,
    },
    #[serde(rename = "handoff.placed")]
    HandoffPlaced {
        #[serde(flatten)]
        grab: GrabRef,
        folder: String,
        paths: Vec<String>,
    },
    #[serde(rename = "handoff.verified")]
    HandoffVerified {
        #[serde(flatten)]
        grab: GrabRef,
        shoko_file_ids: Vec<i64>,
        /// Episodes Shoko linked that the grab did not target (then the grab is flagged).
        other_eids: Vec<i64>,
    },
    #[serde(rename = "handoff.unrecognized")]
    HandoffUnrecognized {
        #[serde(flatten)]
        grab: GrabRef,
        reason: String,
    },
    #[serde(rename = "shoko.sync_progress")]
    ShokoSyncProgress { mirror: MirrorProgress },
    #[serde(rename = "shoko.unreachable")]
    ShokoUnreachable { error: Option<String> },
    #[serde(rename = "shoko.reachable")]
    ShokoReachable { version: Option<String> },
    #[serde(rename = "health.changed")]
    HealthChanged { checks: Vec<HealthCheck> },
}

/// Every type name, for the WebSocket's greeting.
pub const TYPES: [&str; 20] = [
    "franchise.added",
    "franchise.updated",
    "franchise.restructured",
    "franchise.removed",
    "entry.added",
    "episode.status_changed",
    "release.grabbed",
    "download.progress",
    "download.completed",
    "download.failed",
    "handoff.needs_target",
    "handoff.placed",
    "handoff.verified",
    "handoff.unrecognized",
    "shoko.sync_progress",
    "shoko.unreachable",
    "shoko.reachable",
    "health.changed",
    // Sent by the socket itself.
    "hello",
    "lagged",
];

/// An event with the time it happened.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Published {
    pub at: String,
    #[serde(flatten)]
    pub event: Event,
}

impl Published {
    /// The event's type name.
    pub fn kind(&self) -> String {
        serde_json::to_value(&self.event).ok().and_then(|value| value["type"].as_str().map(str::to_string)).unwrap_or_default()
    }
}

/// The bus. Cheap to clone; publishing with nobody listening is fine.
#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<Published>,
}

impl Default for EventBus {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(1024);
        Self { sender }
    }
}

impl EventBus {
    pub fn publish(&self, event: Event) {
        let _ = self.sender.send(Published { at: sonoko_store::now(), event });
    }

    /// Events from now on. A receiver that falls behind is told how many it missed.
    pub fn subscribe(&self) -> broadcast::Receiver<Published> {
        self.sender.subscribe()
    }

    /// Publishes episode status changes, when there are any.
    pub fn episodes_changed(&self, changes: Vec<EpisodeStatusChange>) {
        if !changes.is_empty() {
            self.publish(Event::EpisodeStatusChanged { episodes: changes });
        }
    }
}

// ── WebSocket ───────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize, Default)]
pub struct WsQuery {
    /// Comma-separated type names; `prefix.*` matches a family. All types when absent.
    types: Option<String>,
}

fn wanted(filter: &[String], kind: &str) -> bool {
    filter.is_empty()
        || filter.iter().any(|pattern| match pattern.strip_suffix(".*") {
            Some(prefix) => kind.starts_with(&format!("{prefix}.")),
            None => pattern == kind,
        })
}

/// `GET /api/v3/ws`: the event stream.
pub async fn socket(State(state): State<AppState>, Query(query): Query<WsQuery>, upgrade: WebSocketUpgrade) -> Response {
    let filter: Vec<String> =
        query.types.unwrap_or_default().split(',').map(|kind| kind.trim().to_string()).filter(|kind| !kind.is_empty()).collect();
    // Subscribe before the upgrade, so nothing published meanwhile is missed.
    let events = state.events.subscribe();
    upgrade.on_upgrade(move |socket| stream(socket, events, filter))
}

async fn stream(mut socket: WebSocket, mut events: broadcast::Receiver<Published>, filter: Vec<String>) {
    let hello = json!({ "type": "hello", "at": sonoko_store::now(), "data": { "types": TYPES, "filter": filter } });
    if socket.send(Message::Text(hello.to_string().into())).await.is_err() {
        return;
    }
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    ping.tick().await;
    loop {
        tokio::select! {
            received = events.recv() => {
                let text = match received {
                    Ok(published) if wanted(&filter, &published.kind()) => serde_json::to_string(&published).unwrap_or_default(),
                    Ok(_) => continue,
                    Err(broadcast::error::RecvError::Lagged(missed)) => {
                        json!({ "type": "lagged", "at": sonoko_store::now(), "data": { "missed": missed } }).to_string()
                    }
                    Err(broadcast::error::RecvError::Closed) => return,
                };
                if socket.send(Message::Text(text.into())).await.is_err() {
                    return;
                }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
            _ = ping.tick() => {
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
            }
        }
    }
}

// ── Bridges onto the bus ────────────────────────────────────────────────────

/// The library's changes, as events.
async fn bridge_library(state: AppState, mut events: broadcast::Receiver<LibraryEvent>) {
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        match event {
            LibraryEvent::Changed(id) => state.events.publish(Event::FranchiseUpdated { franchise_id: id }),
            LibraryEvent::Added(id) => state.events.publish(Event::FranchiseAdded { franchise_id: id }),
            LibraryEvent::Restructured(id) => state.events.publish(Event::FranchiseRestructured { franchise_id: id }),
            LibraryEvent::Removed(id) => state.events.publish(Event::FranchiseRemoved { franchise_id: id }),
            LibraryEvent::EntriesAdded { franchise_id, aids } => state.events.publish(Event::EntryAdded { franchise_id, aids }),
            LibraryEvent::EpisodesChanged(changes) => state.events.episodes_changed(changes),
            LibraryEvent::StatusRefreshed => {}
        }
    }
}

/// How often the Shoko status and health are looked at.
const WATCH_EVERY: Duration = Duration::from_secs(2);

/// The Shoko connection and the mirror's progress, and every health finding: published when they change.
/// What the watcher compares against: the Shoko status and the health findings when it last looked.
struct Seen {
    reachable: bool,
    mirror: serde_json::Value,
    health: Vec<HealthCheck>,
}

impl Seen {
    fn now(state: &AppState) -> Self {
        let status = state.status.snapshot();
        Self {
            reachable: status.reachable,
            mirror: serde_json::to_value(&status.mirror).unwrap_or_default(),
            health: crate::health_checks(state),
        }
    }
}

async fn watch_status(state: AppState, seen: Seen) {
    let Seen { mut reachable, mut mirror, mut health } = seen;
    let mut tick = tokio::time::interval(WATCH_EVERY);
    loop {
        tick.tick().await;
        let status = state.status.snapshot();
        if status.configured && status.reachable != reachable {
            state.events.publish(if status.reachable {
                Event::ShokoReachable { version: status.version.clone() }
            } else {
                Event::ShokoUnreachable { error: status.last_error.clone() }
            });
        }
        reachable = status.reachable;
        let now = serde_json::to_value(&status.mirror).unwrap_or_default();
        if now != mirror {
            state.events.publish(Event::ShokoSyncProgress { mirror: status.mirror.clone() });
            mirror = now;
        }
        let checks = crate::health_checks(&state);
        if checks != health {
            state.events.publish(Event::HealthChanged { checks: checks.clone() });
            health = checks;
        }
    }
}

/// Starts the bridges; aborting the handle stops them. They subscribe and take their first look before this returns,
/// so nothing that happens after it is missed.
pub fn spawn(state: AppState) -> JoinHandle<()> {
    let library = state.library.subscribe();
    let seen = Seen::now(&state);
    tokio::spawn(async move {
        tokio::join!(bridge_library(state.clone(), library), watch_status(state, seen));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_serialize_with_their_type_and_data() {
        let grab = GrabRef { grab_id: 7, franchise_id: Some(1), eids: vec![105], release_title: "x".into(), protocol: "usenet".into() };
        let published = Published { at: "now".into(), event: Event::DownloadFailed { grab, reason: "stalled".into() } };
        assert_eq!(published.kind(), "download.failed");
        assert_eq!(
            serde_json::to_value(&published).unwrap(),
            json!({ "at": "now", "type": "download.failed", "data": { "grabId": 7, "franchiseId": 1, "eids": [105], "releaseTitle": "x", "protocol": "usenet", "reason": "stalled" } })
        );
        assert!(wanted(&["download.*".into()], "download.progress"));
        assert!(!wanted(&["download.*".into()], "downloads.x"));
        assert!(wanted(&["handoff.verified".into()], "handoff.verified") && wanted(&[], "anything"));
    }
}
