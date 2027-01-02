//! Sonoko's HTTP API and web UI. API routes live under `/api/v3` and follow Sonarr's shapes where Sonarr has the
//! same resource, so the ported UI works with few changes.
//!
//! Every `/api` route needs the API key, sent as the `X-Api-Key` header or the `apikey` query parameter. `/ping` is
//! open, for container health checks. The UI's pages need a session cookie, set by signing in with the API key
//! (see [`ui`]); its scripts and images are open, as in Sonarr. The plugin repository (`/plugin/repository.json` and
//! its archives, see [`plugin`]) is open too, for Shoko to install the plugin from.

mod activity;
mod app;
mod artwork;
mod artwork_change;
mod artwork_fill;
mod artwork_keep;
mod artwork_missing;
mod artwork_sets;
mod artwork_sources;
mod audit;
pub mod auth;
mod calendar;
mod catchup;
mod cleanup;
mod collections;
mod dumpfolder;
pub mod events;
mod feeds;
mod files;
mod grab;
mod groups;
mod handoff;
mod hub;
mod import;
mod integrations;
mod jellyfin;
mod jobs;
mod links;
mod notifications;
pub mod plugin;
mod profiles;
mod queue;
mod queue_dump;
mod releases;
mod research;
mod restore;
mod rss;
mod schedule;
mod search;
mod series;
mod services;
mod settings;
mod timings;
pub mod ui;
mod unknown;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Serialize;
use serde_json::json;
use sonoko_jobs::{JobOptions, Jobs};
use sonoko_library::{Library, LibraryEvent};
use sonoko_mirror::{HealthCheck, HealthLevel, ServiceOptions, ShokoLink, StatusBoard};
use sonoko_store::{SecretBox, Store};
use tokio::task::JoinHandle;
use tower_http::trace::TraceLayer;

pub use artwork_sources::SourcesState;
pub use releases::refresh_release_times;
pub use schedule::ScheduleState;

pub use hub::Hub;
pub use jobs::start_jobs;
pub use profiles::seed_defaults;
pub use settings::{MASK, shoko_settings};
pub use ui::UiSource;

/// Asks the process to restart (after a restore). Cheap to clone.
#[derive(Clone, Default)]
pub struct Control {
    restart: Arc<tokio::sync::Notify>,
    requested: Arc<std::sync::atomic::AtomicBool>,
}

impl Control {
    pub fn request_restart(&self) {
        self.requested.store(true, std::sync::atomic::Ordering::SeqCst);
        self.restart.notify_waiters();
        self.restart.notify_one();
    }

    pub fn restart_requested(&self) -> bool {
        self.requested.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Waits until a restart is asked for.
    pub async fn restarting(&self) {
        if !self.restart_requested() {
            self.restart.notified().await;
        }
    }
}

/// Facts about this process, fixed at start.
#[derive(Debug, Clone, Default)]
pub struct AppInfo {
    pub version: String,
    pub start_time: String,
    pub app_data: String,
    pub url_base: String,
    /// Where the secret key is kept, when it is a file next to the database instead of `SONOKO_SECRET_KEY`.
    pub secret_key_file: Option<String>,
    /// Stored secrets the key cannot open (sealed with another key).
    pub unopenable_secrets: Vec<String>,
}

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub library: Library,
    /// The Shoko connection, which the settings can change: for AniDB search, posters, refreshes and fetching
    /// uncached anime.
    pub shoko: ShokoLink,
    /// Seals and opens the secrets kept in the database.
    pub secrets: SecretBox,
    pub status: StatusBoard,
    pub info: Arc<AppInfo>,
    /// The API key, which can be regenerated.
    pub api_key: auth::ApiKey,
    /// Signs session cookies (derived from the secret key by the binary; random in tests).
    pub session_key: Arc<[u8; 32]>,
    /// Saves a regenerated API key (to `config.yaml`); set by the binary.
    pub save_api_key: Option<auth::SaveApiKey>,
    /// Where the web UI's files come from.
    pub ui: UiSource,
    /// Where posters fetched from Shoko are kept.
    pub media_dir: PathBuf,
    /// Where the plugin archives served as a Shoko plugin repository are looked for, first first.
    pub plugin_dirs: Vec<PathBuf>,
    /// Live updates to the browsers.
    pub hub: Hub,
    /// The persistent job queue, its lanes and the scheduled tasks.
    pub jobs: Jobs,
    /// Health findings for Prowlarr, the download clients and path maps, as their checks last found.
    pub health: integrations::HealthBoard,
    /// System > Status > Services, as the last check found them.
    pub services: services::ServiceBoard,
    /// Whether changed settings start background services (off in tests).
    pub run_services: bool,
    /// Restarts the process.
    pub control: Control,
    /// Prowlarr results, reused for 15 minutes.
    pub search_cache: search::SearchCache,
    pub tosho_cache: search::ToshoCache,
    pub audio_cache: search::AudioCache,
    pub file_audio_cache: search::FileAudioCache,
    /// The Artwork pages as last read, and the lock choices are made under.
    pub artwork: artwork_change::ArtworkState,
    /// When the franchise collections were last synced.
    pub collections: collections::Checked,
    /// Decided releases from recent searches, for grabbing by guid.
    pub releases: grab::ReleaseCache,
    /// The queue's in-memory part: unknown client items, the poll lock.
    pub queue: queue::QueueState,
    /// The lock links and returning files are changed under.
    pub links: links::LinkState,
    /// The dump folder check's progress.
    pub dump: dumpfolder::DumpState,
    /// When RSS sync last ran.
    pub rss: rss::RssState,
    pub release_times: releases::ReleaseTimesState,
    /// The internal event bus (`/api/v3/ws` streams it).
    pub events: events::EventBus,
    /// AnimeSchedule.net's address and its cached season lists and timetables.
    pub schedule: ScheduleState,
    /// The artwork sites, and what they answered.
    pub artwork_sources: SourcesState,
}

impl AppState {
    /// A state with the defaults for everything beyond the essentials.
    pub fn new(store: Store, library: Library, status: StatusBoard, info: AppInfo, api_key: &str, media_dir: PathBuf) -> Self {
        Self {
            // UTC unless the binary sets the system's zone, so tests do not depend on the machine.
            jobs: Jobs::with_time_zone(store.clone(), JobOptions::default(), jiff::tz::TimeZone::UTC),
            store,
            shoko: ShokoLink::new(library.clone(), status.clone(), ServiceOptions::default()),
            library,
            secrets: SecretBox::new(&SecretBox::generate_key_text()).expect("a generated key is long enough"),
            status,
            info: Arc::new(info),
            api_key: auth::ApiKey::new(api_key),
            session_key: Arc::new(rand::random()),
            save_api_key: None,
            ui: UiSource::default(),
            plugin_dirs: Vec::new(),
            media_dir,
            hub: Hub::new(),
            run_services: false,
            control: Control::default(),
            health: integrations::HealthBoard::default(),
            services: services::ServiceBoard::default(),
            search_cache: search::SearchCache::default(),
            tosho_cache: search::ToshoCache::default(),
            audio_cache: search::AudioCache::default(),
            file_audio_cache: search::FileAudioCache::default(),
            artwork: artwork_change::ArtworkState::default(),
            collections: collections::Checked::default(),
            releases: grab::ReleaseCache::default(),
            queue: queue::QueueState::default(),
            links: links::LinkState::default(),
            dump: dumpfolder::DumpState::default(),
            rss: rss::RssState::default(),
            release_times: releases::ReleaseTimesState::default(),
            events: events::EventBus::default(),
            schedule: ScheduleState::default(),
            artwork_sources: SourcesState::default(),
        }
    }
}

/// The whole HTTP app, mounted under the URL base.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/api/v3/system/status", get(system_status))
        .route("/api/v3/health", get(health))
        .route("/api/v3/system/services", get(services::list))
        .route("/api/v3/system/services/check", post(services::check))
        .route("/api/v3/jellyfin/test", post(jellyfin::test))
        .route("/api/v3/series/{id}/jellyfin", get(jellyfin::franchise_view))
        .route("/api/v3/series/{id}/artwork", get(artwork::franchise))
        .route("/api/v3/series/{id}/artwork/candidates", get(artwork_change::candidates))
        .route("/api/v3/series/{id}/artwork/sources", get(artwork_sources::sources))
        .route("/api/v3/series/{id}/artwork/sets", get(artwork_sets::sets))
        .route("/api/v3/series/{id}/artwork/sets/{kind}/{set}", get(artwork_sets::preview_set))
        .route("/api/v3/artwork/sets/{batch}/follow", put(artwork_sets::follow))
        .route("/api/v3/artwork/missing", get(artwork_missing::report))
        .route("/api/v3/artwork/season/{aid}", put(artwork_sources::set_season))
        .route("/api/v3/artwork/sources/test", post(artwork_sources::test))
        .route("/api/v3/series/{id}/artwork/choice", put(artwork_change::choose).delete(artwork_keep::share))
        .route(
            "/api/v3/series/{id}/artwork/upload",
            // Room for the form around the largest picture.
            post(artwork_change::upload).layer(axum::extract::DefaultBodyLimit::max(artwork_change::MAX_UPLOAD + 64 * 1024)),
        )
        .route("/api/v3/artwork/changes/{id}/undo", post(artwork_change::undo))
        .route("/api/v3/ws", get(events::socket))
        .route("/api/v3/shoko/folder", get(shoko_folders))
        .route("/api/v3/config/shoko", get(settings::get_shoko).put(settings::put_shoko))
        .route("/api/v3/config/auth", get(auth::get_auth).put(auth::put_auth))
        .route("/api/v3/config/auth/apikey", post(auth::regenerate_api_key))
        .route("/api/v3/config/shoko/test", post(settings::test_shoko))
        .route("/api/v3/config/prowlarr", get(integrations::get_prowlarr).put(integrations::put_prowlarr))
        .route("/api/v3/config/prowlarr/test", post(integrations::test_prowlarr))
        .route("/api/v3/config/sonarr/import", post(import::import_sonarr))
        .route(
            "/api/v3/config/sonarr/import/backup",
            post(import::import_sonarr_backup).layer(axum::extract::DefaultBodyLimit::max(2 << 30)),
        )
        .route("/api/v3/indexer", get(integrations::list_indexers))
        .route("/api/v3/indexer/{id}", put(integrations::edit_indexer))
        .route("/api/v3/notification", get(notifications::list).post(notifications::add))
        .route("/api/v3/notification/schema", get(notifications::schema))
        .route("/api/v3/notification/test", post(notifications::test))
        .route("/api/v3/notification/testall", post(notifications::test_all))
        .route("/api/v3/notification/bulk", delete(notifications::delete_many))
        .route("/api/v3/notification/{id}", get(notifications::get_one).put(notifications::edit).delete(notifications::delete))
        .route("/api/v3/connection", get(notifications::list).post(notifications::add))
        .route("/api/v3/connection/schema", get(notifications::schema))
        .route("/api/v3/connection/test", post(notifications::test))
        .route("/api/v3/connection/testall", post(notifications::test_all))
        .route("/api/v3/connection/bulk", delete(notifications::delete_many))
        .route("/api/v3/connection/{id}", get(notifications::get_one).put(notifications::edit).delete(notifications::delete))
        .route("/api/v3/downloadclient", get(integrations::list_clients).post(integrations::add_client))
        .route("/api/v3/downloadclient/schema", get(integrations::client_schema))
        .route("/api/v3/downloadclient/test", post(integrations::test_client))
        .route("/api/v3/downloadclient/testall", post(integrations::test_all_clients))
        .route("/api/v3/downloadclient/bulk", put(integrations::edit_clients).delete(integrations::delete_clients))
        .route(
            "/api/v3/downloadclient/{id}",
            get(integrations::get_client).put(integrations::edit_client).delete(integrations::delete_client),
        )
        .route("/api/v3/pathmap", get(integrations::list_path_maps).post(integrations::add_path_map))
        .route("/api/v3/pathmap/{id}", put(integrations::edit_path_map).delete(integrations::delete_path_map))
        .route("/api/v3/series", get(series::list).post(series::add).put(series::edit_body))
        .route("/api/v3/series/editor", put(series::edit_many).delete(series::delete_many))
        .route("/api/v3/series/lookup", get(series::lookup))
        .route("/api/v3/series/preview", get(series::preview))
        .route("/api/v3/series/{id}", get(series::get_one).put(series::edit).delete(series::delete))
        .route("/api/v3/series/{id}/season", put(series::edit_season))
        .route("/api/v3/series/{id}/recompute", post(series::recompute))
        .route("/api/v3/series/{id}/override", get(series::overrides).post(series::add_override))
        .route("/api/v3/override/{id}", delete(series::delete_override))
        .route("/api/v3/episode", get(series::episodes))
        .route("/api/v3/release", get(search::list).post(grab::post_release))
        .route("/api/v3/series/{id}/searchalias", get(search::get_aliases).put(search::put_aliases))
        .route("/api/v3/episode/monitor", put(series::monitor_episodes))
        .route("/api/v3/command", get(jobs::list_commands).post(jobs::start_command))
        .route("/api/v3/plugin", get(plugin::status))
        .route("/api/v3/catchup", get(catchup::status).delete(catchup::stop))
        .route("/api/v3/command/{id}", get(jobs::get_command).delete(jobs::cancel_command))
        .route("/api/v3/system/task", get(jobs::list_tasks))
        .route("/api/v3/system/task/{id}", get(jobs::get_task).put(jobs::edit_task))
        .route("/api/v3/system/backup", get(jobs::list_backup_files))
        .route("/api/v3/system/backup/{id}", delete(jobs::delete_backup))
        .route("/api/v3/system/backup/restore/{id}", post(jobs::restore_backup))
        .route("/api/v3/system/backup/restore/upload", post(jobs::restore_upload).layer(axum::extract::DefaultBodyLimit::max(2 << 30)))
        .route("/api/v3/system/restart", post(jobs::restart))
        .route("/api/v3/localization", get(app::localization))
        .route("/api/v3/localization/language", get(app::localization_language))
        .route("/api/v3/language", get(app::languages))
        .route("/api/v3/settings/{section}", get(app::get_section).put(app::put_section))
        .route("/api/v3/tag", get(app::tags).post(app::add_tag))
        .route("/api/v3/tag/detail", get(app::tag_details))
        .route("/api/v3/tag/{id}", put(app::edit_tag).delete(app::delete_tag))
        .route("/api/v3/customFilter", get(app::custom_filters).post(app::add_custom_filter))
        .route("/api/v3/customFilter/{id}", put(app::edit_custom_filter).delete(app::delete_custom_filter))
        .route("/api/v3/qualitydefinition", get(profiles::list_definitions).put(profiles::edit_definitions))
        .route("/api/v3/qualitydefinition/limits", get(profiles::definition_limits))
        .route("/api/v3/qualitydefinition/update", put(profiles::edit_definitions))
        .route("/api/v3/qualitydefinition/{id}", get(profiles::get_definition).put(profiles::edit_definition))
        .route("/api/v3/qualityprofile", get(profiles::list_profiles).post(profiles::add_profile))
        .route("/api/v3/qualityprofile/schema", get(profiles::profile_schema))
        .route("/api/v3/qualityprofile/{id}", get(profiles::get_profile).put(profiles::edit_profile).delete(profiles::delete_profile))
        .route("/api/v3/customformat", get(profiles::list_formats).post(profiles::add_format))
        .route("/api/v3/customformat/schema", get(profiles::format_schema))
        .route("/api/v3/customformat/bulk", put(profiles::edit_formats).delete(profiles::delete_formats))
        .route("/api/v3/customformat/{id}", get(profiles::get_format).put(profiles::edit_format).delete(profiles::delete_format))
        .route("/api/v3/releaseprofile", get(profiles::list_release_profiles).post(profiles::add_release_profile))
        .route(
            "/api/v3/releaseprofile/{id}",
            get(profiles::get_release_profile).put(profiles::edit_release_profile).delete(profiles::delete_release_profile),
        )
        .route("/api/v3/delayprofile", get(profiles::list_delay_profiles).post(profiles::add_delay_profile))
        .route("/api/v3/delayprofile/reorder/{id}", put(profiles::reorder_delay_profiles))
        .route(
            "/api/v3/delayprofile/{id}",
            get(profiles::get_delay_profile).put(profiles::edit_delay_profile).delete(profiles::delete_delay_profile),
        )
        .route("/api/v3/indexerFlag", get(app::empty_list))
        .route("/api/v3/diskspace", get(app::disk_space))
        // Sonarr's UI asks for these to show tag use; Sonoko has none of them.
        .route("/api/v3/episodeFile", get(app::empty_list))
        .route("/api/v3/importlist", get(app::empty_list))
        .route("/api/v3/autoTagging", get(app::empty_list))
        .route("/api/v3/queue", get(activity::queue))
        .route("/api/v3/queue/status", get(activity::status))
        .route("/api/v3/queue/details", get(activity::details))
        .route("/api/v3/queue/bulk", delete(activity::remove_bulk))
        .route("/api/v3/queue/unknown/suggest", get(unknown::suggest))
        .route("/api/v3/queue/unknown/map", post(unknown::map))
        .route("/api/v3/queue/import", post(activity::import))
        .route("/api/v3/queue/{id}", delete(activity::remove))
        .route("/api/v3/queue/{id}/target", put(activity::set_target))
        .route("/api/v3/queue/{id}/notify", post(activity::notify_again))
        .route("/api/v3/queue/{id}/files", get(files::list).put(files::set))
        .route("/api/v3/history", get(activity::history_page))
        .route("/api/v3/history/series", get(activity::history_for))
        .route("/api/v3/history/episode", get(activity::history_for))
        .route("/api/v3/blocklist", get(activity::blocklist))
        .route("/api/v3/blocklist/bulk", delete(activity::unblock_bulk))
        .route("/api/v3/blocklist/{id}", delete(activity::unblock))
        .route("/api/v3/timings", get(timings::list))
        .route("/api/v3/timings/waits", get(timings::waits))
        .route("/api/v3/duplicates", get(activity::duplicates))
        .route("/api/v3/duplicates/location/{id}", delete(activity::delete_location))
        .route("/api/v3/duplicates/location/{id}/move", post(cleanup::move_duplicate))
        .route("/api/v3/queue/dump", post(queue_dump::send))
        .route("/api/v3/dumpfolder", get(dumpfolder::list))
        .route("/api/v3/dumpfolder/check", post(dumpfolder::start_check).delete(dumpfolder::stop_check))
        .route("/api/v3/dumpfolder/restore", post(restore::start))
        .route("/api/v3/dumpfolder/{id}", put(dumpfolder::edit))
        .route("/api/v3/links/suspects", get(links::suspects))
        .route("/api/v3/links/{id}", put(links::mark))
        .route("/api/v3/links/{id}/fix", post(links::fix))
        .route("/api/v3/links/changes/{id}/undo", post(links::undo))
        .route("/api/v3/season", get(schedule::season))
        .route("/api/v3/shoko/groups/preview", get(groups::preview))
        .route("/api/v3/franchise/audit", get(audit::report))
        .route("/api/v3/jellyfin/collections", get(collections::preview))
        .route("/api/v3/franchise/audit/restore", post(audit::restore))
        .route("/api/v3/franchise/audit/keep", put(audit::keep))
        .route("/api/v3/torrentfeed", get(feeds::list).post(feeds::add))
        .route("/api/v3/torrentfeed/test", post(feeds::test))
        .route("/api/v3/torrentfeed/{id}", put(feeds::edit).delete(feeds::delete))
        .route("/api/v3/calendar", get(calendar::calendar))
        .route("/api/v3/wrongaudio", get(cleanup::list))
        .route("/api/v3/wrongaudio/{id}", put(cleanup::keep))
        .route("/api/v3/wrongaudio/location/{id}", delete(cleanup::delete))
        .route("/api/v3/wrongaudio/location/{id}/move", post(cleanup::move_wrong_audio))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_api_key));
    let app = Router::new()
        .route("/ping", get(ping))
        .route("/login", get(ui::login_page).post(ui::login))
        .route("/login/setup", post(ui::setup))
        .route("/logout", get(ui::logout))
        .route("/initialize.json", get(ui::initialize))
        .route("/MediaCover/anime/{aid}/{file}", get(ui::poster))
        .route("/MediaCover/animeschedule/{*path}", get(schedule::poster))
        .route("/MediaCover/jellyfin/{item}/{kind}/{index}", get(artwork::image))
        .route("/MediaCover/source/{source}/{id}", get(artwork_sources::preview))
        .route("/MediaCover/shoko/{uid}", get(artwork_change::shoko_image))
        .route("/backup/{kind}/{file}", get(jobs::download_backup))
        .route("/plugin/repository.json", get(plugin::repository))
        .route("/plugin/{file}", get(plugin::download))
        .route("/signalr/messages/negotiate", post(hub::negotiate))
        .route("/signalr/messages", get(hub::connect))
        .merge(api)
        .fallback(fallback)
        .with_state(state.clone());
    let base = state.info.url_base.trim_end_matches('/');
    // `nest` answers `/base` but not `/base/`; the app is served at both.
    let app = if base.is_empty() {
        app
    } else {
        Router::new().route(&format!("{base}/"), get(ui::shell).with_state(state.clone())).nest(base, app)
    };
    app.layer(TraceLayer::new_for_http())
}

/// Unknown API routes are JSON 404s; every other GET is a file of the UI or one of its pages.
async fn fallback(state: State<AppState>, request: Request) -> Response {
    let path = request.uri().path().to_string();
    if path.starts_with("/api/") || path == "/api" {
        return not_found().await;
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let looks_like_file = path.rsplit('/').next().is_some_and(|name| name.contains('.'));
    if looks_like_file || path.starts_with("/assets/") || path.starts_with("/Content/") {
        return ui::asset(state, request.uri().clone()).await;
    }
    ui::shell(state, request).await
}

/// Sends the library's changes to the browsers, a burst at a time, and starts the event bus's bridges.
pub fn spawn_live_updates(state: AppState) -> JoinHandle<()> {
    let mut events = state.library.subscribe();
    let bridges = events::spawn(state.clone());
    let notifier = notifications::spawn(state.clone());
    tokio::spawn(async move {
        let _bridges = AbortOnDrop(bridges);
        let _notifier = AbortOnDrop(notifier);
        loop {
            let first = match events.recv().await {
                Ok(event) => Some(event),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => None,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            };
            let mut burst: Vec<Option<LibraryEvent>> = vec![first];
            let deadline = tokio::time::Instant::now() + Duration::from_millis(300);
            while let Ok(Ok(event)) = tokio::time::timeout_at(deadline, events.recv()).await {
                burst.push(Some(event));
            }
            publish(&state, burst).await;
        }
    })
}

/// Stops a task when dropped.
struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn publish(state: &AppState, burst: Vec<Option<LibraryEvent>>) {
    // A missed event or a status refresh touches any franchise: the browsers reload the list.
    if burst.iter().any(|event| matches!(event, None | Some(LibraryEvent::StatusRefreshed))) {
        state.hub.send("series", "sync", json!({}));
    }
    let mut changed: Vec<i64> = Vec::new();
    let mut removed: Vec<i64> = Vec::new();
    for event in burst.into_iter().flatten() {
        match event {
            LibraryEvent::Changed(id) if !changed.contains(&id) => changed.push(id),
            LibraryEvent::Removed(id) if !removed.contains(&id) => removed.push(id),
            _ => {}
        }
    }
    for id in removed {
        state.hub.send("series", "deleted", json!({ "id": id }));
    }
    for id in changed {
        match series::series_detail(state, id).await {
            Ok(Some(resource)) => state.hub.send("series", "updated", json!(resource)),
            Ok(None) => state.hub.send("series", "deleted", json!({ "id": id })),
            Err(_) => tracing::warn!(id, "could not send a franchise update"),
        }
    }
}

async fn require_api_key(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let from_header = request.headers().get("x-api-key").and_then(|value| value.to_str().ok()).map(str::to_string);
    let from_query = request
        .uri()
        .query()
        .and_then(|query| query.split('&').find_map(|pair| pair.strip_prefix("apikey=").map(|value| value.to_string())));
    let given = from_header.or(from_query);
    match given {
        Some(key) if state.api_key.matches(&key) => next.run(request).await,
        _ => (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, "ApiKey")], Json(json!({ "message": "Unauthorized" }))).into_response(),
    }
}

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn ping() -> Json<serde_json::Value> {
    Json(json!({ "status": "OK" }))
}

async fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Json(json!({ "message": "NotFound" }))).into_response()
}

/// Sonarr's status resource, plus Shoko's connection and the mirror's counts.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemStatus {
    app_name: &'static str,
    instance_name: &'static str,
    version: String,
    build_time: String,
    is_debug: bool,
    is_production: bool,
    is_admin: bool,
    is_user_interactive: bool,
    startup_path: String,
    app_data: String,
    os_name: &'static str,
    os_version: String,
    is_net_core: bool,
    is_linux: bool,
    is_osx: bool,
    is_windows: bool,
    is_docker: bool,
    is_containerized: bool,
    mode: &'static str,
    branch: &'static str,
    authentication: &'static str,
    sqlite_version: String,
    migration_version: i64,
    url_base: String,
    runtime_name: &'static str,
    runtime_version: String,
    start_time: String,
    package_version: String,
    package_author: &'static str,
    package_update_mechanism: &'static str,
    package_update_mechanism_message: &'static str,
    database_type: &'static str,
    database_version: String,
    schema_version: i64,
    /// The zone scheduled tasks follow.
    time_zone: String,
    shoko: sonoko_mirror::ShokoStatus,
    mirror: sonoko_store::MirrorCounts,
}

struct ApiError {
    status: StatusCode,
    body: serde_json::Value,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self { status, body: json!({ "message": message.into() }) }
    }

    fn with(mut self, key: &str, value: serde_json::Value) -> Self {
        if let Some(body) = self.body.as_object_mut() {
            body.insert(key.into(), value);
        }
        self
    }

    /// Sonarr's validation failure: 400 with a list of `{propertyName, errorMessage, severity}`.
    /// Names the field a validation failure is about.
    fn with_property(mut self, property: &str) -> Self {
        if let Some(first) = self.body.get_mut(0) {
            first["propertyName"] = json!(property);
        }
        self
    }

    fn validation(problems: Vec<String>) -> Self {
        let failures: Vec<serde_json::Value> =
            problems.into_iter().map(|problem| json!({ "propertyName": "", "errorMessage": problem, "severity": "error" })).collect();
        Self { status: StatusCode::BAD_REQUEST, body: json!(failures) }
    }

    fn not_found() -> Self {
        Self::new(StatusCode::NOT_FOUND, "NotFound")
    }

    fn not_found_message(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }

    /// The message, or the validation failures joined, for logs and job results.
    fn message(&self) -> String {
        match &self.body {
            serde_json::Value::Array(failures) => {
                failures.iter().filter_map(|failure| failure["errorMessage"].as_str()).collect::<Vec<_>>().join("; ")
            }
            body => body["message"].as_str().map_or_else(|| body.to_string(), str::to_string),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if self.status.is_server_error() {
            tracing::error!(error = ?self.body.get("message"), "API request failed");
        }
        (self.status, Json(self.body)).into_response()
    }
}

impl From<sonoko_store::StoreError> for ApiError {
    fn from(error: sonoko_store::StoreError) -> Self {
        ApiError::internal(error.to_string())
    }
}

impl From<sonoko_store::SqlError> for ApiError {
    fn from(error: sonoko_store::SqlError) -> Self {
        ApiError::internal(error.to_string())
    }
}

async fn system_status(State(state): State<AppState>) -> Result<Json<SystemStatus>, ApiError> {
    let database_version = state.store.sqlite_version().await?;
    let schema_version = state.store.schema_version().await?;
    let containerized = std::path::Path::new("/.dockerenv").exists() || std::env::var_os("container").is_some();
    let startup_path = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.display().to_string())).unwrap_or_default();
    Ok(Json(SystemStatus {
        app_name: "Sonoko",
        instance_name: "Sonoko",
        version: state.info.version.clone(),
        build_time: state.info.start_time.clone(),
        is_debug: cfg!(debug_assertions),
        is_production: !cfg!(debug_assertions),
        is_admin: false,
        is_user_interactive: false,
        startup_path,
        app_data: state.info.app_data.clone(),
        os_name: std::env::consts::OS,
        os_version: String::new(),
        is_net_core: false,
        is_linux: cfg!(target_os = "linux"),
        is_osx: cfg!(target_os = "macos"),
        is_windows: cfg!(windows),
        is_docker: containerized,
        is_containerized: containerized,
        mode: "console",
        branch: "main",
        authentication: "forms",
        sqlite_version: database_version.clone(),
        migration_version: schema_version,
        url_base: state.info.url_base.clone(),
        runtime_name: "rust",
        runtime_version: String::new(),
        start_time: state.info.start_time.clone(),
        package_version: state.info.version.clone(),
        package_author: "Sonoko",
        package_update_mechanism: "external",
        package_update_mechanism_message: "",
        database_type: "sqLite",
        database_version,
        schema_version,
        time_zone: state.jobs.time_zone_name(),
        shoko: state.status.snapshot(),
        mirror: state.store.mirror_counts().await?,
    }))
}

async fn health(State(state): State<AppState>) -> Json<Vec<HealthCheck>> {
    Json(health_checks(&state))
}

/// Every health finding, as `/health` lists them.
pub(crate) fn health_checks(state: &AppState) -> Vec<HealthCheck> {
    let mut checks = state.status.health();
    checks.extend(state.health.all());
    if state.info.secret_key_file.is_some() {
        checks.push(HealthCheck {
            source: "SecretKey".into(),
            level: HealthLevel::Notice,
            message: "SONOKO_SECRET_KEY is not set, so stored secrets are sealed with a key file next to the database".into(),
        });
    }
    if !state.info.unopenable_secrets.is_empty() {
        checks.push(HealthCheck {
            source: "SecretKey".into(),
            level: HealthLevel::Error,
            message: format!(
                "These secrets were saved with another secret key and must be entered again: {}",
                state.info.unopenable_secrets.join(", ")
            ),
        });
    }
    checks
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderResource {
    id: i64,
    name: String,
    path: String,
    drop_source: bool,
    drop_destination: bool,
}

async fn shoko_folders(State(state): State<AppState>) -> Result<Json<Vec<FolderResource>>, ApiError> {
    let folders = state.store.folders().await?;
    Ok(Json(
        folders
            .into_iter()
            .map(|folder| FolderResource {
                id: folder.id,
                name: folder.name,
                path: folder.path,
                drop_source: folder.drop_source,
                drop_destination: folder.drop_destination,
            })
            .collect(),
    ))
}
