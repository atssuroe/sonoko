//! Searching (M3; bible, "Search actions"): text queries to Prowlarr, every result parsed, mapped and decided on.
//!
//! - `GET /release?episodeId=` and `?seriesId=&seasonNumber=`: interactive search, in Sonarr's release shape, every
//!   release with its rejections.
//! - The commands `EpisodeSearch`, `SeasonSearch`, `SeriesSearch` and `MissingEpisodeSearch`: automatic search. The
//!   best accepted releases are recorded in history; handing them to a download client arrives with M4.
//!
//! Identical queries are answered from a 15-minute cache, so automatic and interactive searches don't hit indexers
//! twice.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::{Value, json};
use sonoko_decision::decide::{
    Blocked, Context, Decision, Downloaded, ExistingFile, Protocol, QueuedGrab, Rejection, RejectionType, ReleaseInfo, Rules, SizeRange,
    decide_all, sort_best,
};
use sonoko_decision::map::{Catalog, EntryInfo, EpisodeInfo, FranchiseInfo, KnownFile};
use sonoko_decision::queries::{SearchTarget, build_queries};
use sonoko_decision::{DelayProfile, QualityProfile};
use sonoko_jobs::{JobContext, JobError, JobResult};
use sonoko_prowlarr::{ProwlarrClient, ReleaseCandidate, SearchQuery};
use sonoko_store::{CatalogEpisode, DownloadedGrab, EntryRow, FranchiseRow, JsonTable};

use crate::{ApiError, AppState};

/// How long a query's results are reused.
const CACHE_FOR: Duration = Duration::from_secs(15 * 60);
/// The default anime category (bible, "Indexers via Prowlarr").
const ANIME_CATEGORY: i64 = 5070;
/// How many missing episodes the daily sweep searches (bible `missing_sweep_batch`).
const MISSING_SWEEP_BATCH: usize = 25;
/// The indexer ID Anime Tosho's releases carry: it is not one of Prowlarr's.
pub const TOSHO_INDEXER_ID: i64 = -1;
/// Its name in results and history.
pub const TOSHO_NAME: &str = "Anime Tosho";
/// Pages of 75 read per Anime Tosho lookup.
const TOSHO_PAGES: usize = 2;

/// When a query was asked, and what came back.
type Cached<T> = (Instant, Vec<T>);

/// Results by query, kept for 15 minutes: Prowlarr's, and Anime Tosho's.
pub struct SearchCache<T = ReleaseCandidate> {
    inner: Arc<Mutex<HashMap<SearchQuery, Cached<T>>>>,
}

impl<T> Clone for SearchCache<T> {
    fn clone(&self) -> Self {
        Self { inner: Arc::clone(&self.inner) }
    }
}

impl<T> Default for SearchCache<T> {
    fn default() -> Self {
        Self { inner: Arc::default() }
    }
}

impl<T: Clone> SearchCache<T> {
    fn get(&self, query: &SearchQuery) -> Option<Vec<T>> {
        let mut inner = self.inner.lock().expect("search cache lock");
        inner.retain(|_, (at, _)| at.elapsed() < CACHE_FOR);
        inner.get(query).map(|(_, results)| results.clone())
    }

    fn put(&self, query: SearchQuery, results: Vec<T>) {
        self.inner.lock().expect("search cache lock").insert(query, (Instant::now(), results));
    }
}

/// Anime Tosho's results by lookup.
pub type ToshoCache = SearchCache<sonoko_tosho::ToshoEntry>;

/// A franchise's audio rule: its own, else the library's.
pub(crate) async fn audio_rule(state: &AppState, franchise_id: i64) -> Result<sonoko_decision::language::AudioRule, ApiError> {
    use sonoko_decision::language::AudioRule;
    let own = state.store.franchise(franchise_id).await?.and_then(|franchise| franchise.audio_language);
    if let Some(own) = own {
        return Ok(AudioRule::parse(&own));
    }
    let section = crate::app::read_section(state, "indexer").await?;
    Ok(AudioRule::parse(section["audioLanguage"].as_str().unwrap_or("any")))
}

/// The terms and groups that mean English audio, from the indexer settings.
pub(crate) fn dub_signs(indexer: &Value) -> (Vec<String>, Vec<String>) {
    let strings = |value: &Value| value.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
    (strings(&indexer["dubTerms"]), strings(&indexer["dubGroups"]))
}

/// How many release groups one search learns about, and how many files of each it reads.
const LEARN_GROUPS: usize = 10;
const FILES_PER_GROUP: i64 = 3;
/// How long a Shoko file's audio tracks are kept.
const FILE_AUDIO_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Shoko files' audio-track languages (`None`: no media info yet), by Shoko file ID.
#[derive(Clone, Default)]
pub struct FileAudioCache {
    inner: Arc<Mutex<HashMap<i64, KnownAudio>>>,
}

impl FileAudioCache {
    fn get(&self, file: i64) -> Option<Option<Vec<String>>> {
        let mut inner = self.inner.lock().expect("file audio cache lock");
        inner.retain(|_, (at, known)| at.elapsed() < if known.is_some() { FILE_AUDIO_FOR } else { AUDIO_UNKNOWN_FOR });
        inner.get(&file).map(|(_, known)| known.clone())
    }

    fn put(&self, file: i64, known: Option<Vec<String>>) {
        self.inner.lock().expect("file audio cache lock").insert(file, (Instant::now(), known));
    }
}

/// A Shoko file's audio-track languages from its media info, cached; `None` when Shoko has not read it or cannot be
/// asked.
async fn file_audio(state: &AppState, file: i64) -> Option<Vec<String>> {
    if let Some(known) = state.file_audio_cache.get(file) {
        return known;
    }
    let shoko = state.shoko.client()?;
    match shoko.file_media(file).await {
        Ok(media) => {
            let known = media.and_then(|media| media.media_info).map(|info| info.audio_languages());
            state.file_audio_cache.put(file, known.clone());
            known
        }
        Err(error) => {
            tracing::debug!(%error, file, "could not read a file's media info from Shoko");
            None
        }
    }
}

/// Layer four of the audio rule: learns from the files you have. A release rejected only because its name shows no
/// English audio (and whose tracks Anime Tosho could not tell) comes from a group; if your files of that group in the
/// same franchise have an English track (Shoko's media info), the group counts as a dub group for that franchise and
/// its releases are decided again.
pub(crate) async fn learn_dub_groups(state: &AppState, loaded: &mut Loaded, decisions: &mut [Decision]) {
    use sonoko_decision::language::AudioRule;
    if !loaded.settings.learn_groups {
        return;
    }
    let mut pairs: Vec<(i64, String)> = Vec::new();
    for decision in decisions.iter() {
        let only_name = decision.rejections.len() == 1 && decision.rejections[0].code == "englishAudioMissing";
        if !only_name || decision.release.audio_languages.is_some() {
            continue;
        }
        let (Some(mapping), Some(group)) = (decision.mapping.as_ref(), decision.parsed.as_ref().and_then(|parsed| parsed.group.clone()))
        else {
            continue;
        };
        let wants_english = loaded.context.rules.get(&mapping.franchise_id).is_some_and(|rules| rules.audio == AudioRule::English);
        let pair = (mapping.franchise_id, group.to_lowercase());
        if wants_english && !pairs.contains(&pair) {
            pairs.push(pair);
            if pairs.len() == LEARN_GROUPS {
                break;
            }
        }
    }
    let mut learned: Vec<(i64, String)> = Vec::new();
    for (franchise_id, group) in pairs {
        let Ok(files) = state.store.group_files_in_franchise(franchise_id, &group, FILES_PER_GROUP).await else { continue };
        for file in files {
            if file_audio(state, file).await.is_some_and(|tracks| tracks.iter().any(|track| track == "english")) {
                learned.push((franchise_id, group.clone()));
                break;
            }
        }
    }
    if learned.is_empty() {
        return;
    }
    for (franchise_id, group) in &learned {
        if let Some(rules) = loaded.context.rules.get_mut(franchise_id) {
            rules.english_groups.push(group.clone());
        }
    }
    for decision in decisions.iter_mut() {
        let (Some(mapping), Some(group)) = (decision.mapping.as_ref(), decision.parsed.as_ref().and_then(|parsed| parsed.group.as_deref()))
        else {
            continue;
        };
        if learned.iter().any(|(franchise_id, known)| *franchise_id == mapping.franchise_id && known.eq_ignore_ascii_case(group)) {
            *decision = sonoko_decision::decide::decide(&loaded.context, decision.release.clone());
        }
    }
}

/// How many releases one search checks the audio tracks of.
const AUDIO_CHECKS: usize = 15;
/// How long a release's known audio tracks are kept, and how long "not known yet" is.
const AUDIO_KNOWN_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const AUDIO_UNKNOWN_FOR: Duration = Duration::from_secs(60 * 60);

/// When a torrent's audio tracks were read, and what was known.
type KnownAudio = (Instant, Option<Vec<String>>);

/// Releases' audio-track languages from Anime Tosho, by torrent.
#[derive(Clone, Default)]
pub struct AudioCache {
    inner: Arc<Mutex<HashMap<sonoko_tosho::TorrentLookup, KnownAudio>>>,
}

impl AudioCache {
    fn get(&self, lookup: &sonoko_tosho::TorrentLookup) -> Option<Option<Vec<String>>> {
        let mut inner = self.inner.lock().expect("audio cache lock");
        inner.retain(|_, (at, known)| at.elapsed() < if known.is_some() { AUDIO_KNOWN_FOR } else { AUDIO_UNKNOWN_FOR });
        inner.get(lookup).map(|(_, known)| known.clone())
    }

    fn put(&self, lookup: sonoko_tosho::TorrentLookup, known: Option<Vec<String>>) {
        self.inner.lock().expect("audio cache lock").insert(lookup, (Instant::now(), known));
    }
}

/// How Anime Tosho knows a release: its own ID for its own results, else the torrent's info hash.
fn torrent_lookup(release: &ReleaseInfo) -> Option<sonoko_tosho::TorrentLookup> {
    if let Some(id) = release.guid.strip_prefix("animetosho:").and_then(|rest| rest.split(':').next()).and_then(|id| id.parse().ok()) {
        return Some(sonoko_tosho::TorrentLookup::Id(id));
    }
    let hash = release.info_hash.as_deref()?.trim();
    (hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit())).then(|| sonoko_tosho::TorrentLookup::Hash(hash.to_lowercase()))
}

/// Layer two of the audio rule: for releases Sonoko would take but for their audio (or would take outright), in
/// franchises with an audio rule, reads the audio tracks of their files from Anime Tosho's MediaInfo and decides
/// again with them. The best few only, four at a time; a release Anime Tosho does not know (or has not processed
/// yet), or a failed lookup, keeps the decision its name gave.
pub(crate) async fn check_audio(state: &AppState, loaded: &Loaded, decisions: &mut [Decision]) {
    use futures_util::StreamExt;
    if !loaded.settings.verify_audio {
        return;
    }
    const AUDIO_CODES: [&str; 4] = ["englishAudioMissing", "englishDubOnly", "audioTracksWithoutEnglish", "audioTracksWithoutJapanese"];
    let mut picks = Vec::new();
    for (index, decision) in decisions.iter().enumerate() {
        let Some(mapping) = decision.mapping.as_ref() else { continue };
        let wants_audio =
            loaded.context.rules.get(&mapping.franchise_id).is_some_and(|rules| rules.audio != sonoko_decision::language::AudioRule::Any);
        if !wants_audio || decision.release.audio_languages.is_some() {
            continue;
        }
        if !decision.rejections.iter().all(|rejection| AUDIO_CODES.contains(&rejection.code)) {
            continue;
        }
        let Some(lookup) = torrent_lookup(&decision.release) else { continue };
        picks.push((index, lookup));
        if picks.len() == AUDIO_CHECKS {
            break;
        }
    }
    if picks.is_empty() {
        return;
    }
    let Ok(client) = tosho_client(&loaded.settings.tosho_url) else { return };
    let client = &client;
    let found: Vec<(usize, Option<Vec<String>>)> = futures_util::stream::iter(picks)
        .map(|(index, lookup)| async move {
            if let Some(known) = state.audio_cache.get(&lookup) {
                return (index, known);
            }
            match client.torrent(&lookup).await {
                Ok(torrent) => {
                    let known = torrent.and_then(|torrent| torrent.audio_languages());
                    state.audio_cache.put(lookup, known.clone());
                    (index, known)
                }
                Err(error) => {
                    tracing::debug!(%error, "could not read a release's audio tracks from Anime Tosho");
                    (index, None)
                }
            }
        })
        .buffer_unordered(4)
        .collect()
        .await;
    for (index, known) in found {
        let Some(languages) = known else { continue };
        let mut release = decisions[index].release.clone();
        release.audio_languages = Some(languages);
        decisions[index] = sonoko_decision::decide::decide(&loaded.context, release);
    }
}

/// Search and decision settings (Settings → Indexers → Options).
#[derive(Debug, Clone)]
struct Settings {
    min_seeders: i64,
    retention_days: i64,
    minimum_age: i64,
    maximum_size: i64,
    auto_grab_confidence: f64,
    batch_min_coverage: f64,
    max_queries: usize,
    tosho: Option<ToshoSettings>,
    /// The library's audio-language rule, and the evidence it reads.
    audio_language: sonoko_decision::language::AudioRule,
    dub_terms: Vec<String>,
    dub_groups: Vec<String>,
    /// Check audio tracks with Anime Tosho before taking a release (for franchises with an audio rule).
    verify_audio: bool,
    /// Anime Tosho's feed, for those checks (whether or not it is searched).
    tosho_url: String,
    /// Learn a franchise's dub groups from the audio of its files in Shoko.
    learn_groups: bool,
}

/// Anime Tosho, when turned on.
#[derive(Debug, Clone)]
struct ToshoSettings {
    url: String,
    torrent: bool,
    usenet: bool,
    priority: i64,
    /// Whether automatic searches (commands, re-searches) use it; interactive searches always do.
    automatic: bool,
}

/// A settings list of strings, blanks dropped.
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(String::from)
        .collect()
}

async fn settings(state: &AppState) -> Result<Settings, ApiError> {
    let section = crate::app::read_section(state, "indexer").await?;
    let number = |key: &str, default: f64| section[key].as_f64().unwrap_or(default);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(Settings {
        min_seeders: number("minimumSeeders", 1.0) as i64,
        retention_days: number("retention", 0.0) as i64,
        minimum_age: number("minimumAge", 0.0) as i64,
        maximum_size: number("maximumSize", 0.0) as i64,
        auto_grab_confidence: (number("autoGrabConfidence", 85.0) / 100.0).clamp(0.0, 1.0),
        batch_min_coverage: (number("batchMinCoverage", 50.0) / 100.0).clamp(0.0, 1.0),
        max_queries: number("maxQueriesPerSearch", 6.0).clamp(1.0, 20.0) as usize,
        audio_language: sonoko_decision::language::AudioRule::parse(section["audioLanguage"].as_str().unwrap_or("any")),
        dub_terms: strings(&section["dubTerms"]),
        dub_groups: strings(&section["dubGroups"]),
        verify_audio: section["verifyAudioTracks"].as_bool().unwrap_or(true),
        learn_groups: section["learnDubGroups"].as_bool().unwrap_or(true),
        tosho_url: section["animeToshoUrl"]
            .as_str()
            .filter(|url| !url.trim().is_empty())
            .unwrap_or(sonoko_tosho::DEFAULT_URL)
            .trim()
            .to_string(),
        tosho: section["animeToshoEnabled"].as_bool().unwrap_or(false).then(|| ToshoSettings {
            url: section["animeToshoUrl"]
                .as_str()
                .filter(|url| !url.trim().is_empty())
                .unwrap_or(sonoko_tosho::DEFAULT_URL)
                .trim()
                .to_string(),
            torrent: section["animeToshoTorrent"].as_bool().unwrap_or(true),
            usenet: section["animeToshoUsenet"].as_bool().unwrap_or(false),
            priority: number("animeToshoPriority", 25.0) as i64,
            automatic: section["animeToshoAutomatic"].as_bool().unwrap_or(false),
        }),
    })
}

/// Everything loaded for one search.
pub(crate) struct Loaded {
    pub(crate) context: Context,
    settings: Settings,
    pub(crate) episodes: HashMap<i64, CatalogEpisode>,
    pub(crate) entries: HashMap<i64, EntryRow>,
    pub(crate) franchises: HashMap<i64, FranchiseRow>,
    titles: HashMap<i64, Vec<String>>,
    aliases: HashMap<i64, Vec<String>>,
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Loads the catalog, rules and state the decision engine needs.
pub(crate) async fn load(state: &AppState, automatic: bool) -> Result<Loaded, ApiError> {
    let store = &state.store;
    let settings = settings(state).await?;
    let franchises: HashMap<i64, FranchiseRow> = store.franchises().await?.into_iter().map(|row| (row.id, row)).collect();
    let entries: Vec<EntryRow> = store.all_entries().await?;
    let catalog_episodes = store.catalog_episodes().await?;
    let mut titles: HashMap<i64, Vec<String>> = HashMap::new();
    for (aid, title) in store.entry_titles().await? {
        titles.entry(aid).or_default().push(title);
    }
    let mut aliases: HashMap<i64, Vec<String>> = HashMap::new();
    for alias in store.search_aliases().await? {
        aliases.entry(alias.franchise_id).or_default().push(alias.alias);
    }
    let files = store.files_on_disk().await?;

    // The catalog.
    let mut by_entry: HashMap<(i64, i64), Vec<EpisodeInfo>> = HashMap::new();
    for episode in &catalog_episodes {
        by_entry.entry((episode.franchise_id, episode.aid)).or_default().push(EpisodeInfo {
            eid: episode.eid,
            ep_type: i32::try_from(episode.ep_type).unwrap_or(6),
            number: i32::try_from(episode.ep_number).unwrap_or(0),
            absolute: episode.absolute_number.and_then(|number| i32::try_from(number).ok()),
        });
    }
    let mut franchise_infos = Vec::new();
    for franchise in franchises.values() {
        let mut names: Vec<String> = franchise.title_override.iter().cloned().chain([franchise.title.clone()]).collect();
        names.extend(aliases.get(&franchise.id).cloned().unwrap_or_default());
        let infos = entries
            .iter()
            .filter(|entry| entry.franchise_id == franchise.id && entry.visibility != "detached")
            .map(|entry| EntryInfo {
                aid: entry.aid,
                kind: entry.kind.clone(),
                season_number: entry.season_number.and_then(|season| i32::try_from(season).ok()),
                titles: titles.get(&entry.aid).cloned().unwrap_or_default(),
                episodes: by_entry.remove(&(franchise.id, entry.aid)).unwrap_or_default(),
            })
            .collect();
        franchise_infos.push(FranchiseInfo { franchise_id: franchise.id, titles: names, entries: infos });
    }
    let mut known: BTreeMap<i64, KnownFile> = BTreeMap::new();
    for file in &files {
        if let (Some(group), Some(crc)) = (&file.release_group, &file.crc32) {
            known
                .entry(file.shoko_file_id)
                .or_insert_with(|| KnownFile { group: group.clone(), crc32: crc.clone(), aid: file.aid, eids: Vec::new() })
                .eids
                .push(file.eid);
        }
    }
    let mut context = Context::new(Catalog::new(franchise_infos, known.into_values().collect()));
    context.automatic = automatic;
    context.min_seeders = settings.min_seeders;
    context.retention_days = settings.retention_days;
    context.minimum_age_minutes = settings.minimum_age;
    context.maximum_size_mb = settings.maximum_size;
    context.auto_grab_confidence = settings.auto_grab_confidence;
    context.batch_min_coverage = settings.batch_min_coverage;
    context.dub_terms = settings.dub_terms.clone();
    context.dub_groups = settings.dub_groups.clone();

    // Shared rules.
    context.formats = crate::profiles::formats(state).await?;
    let names = crate::profiles::format_names(store).await?;
    let mut profiles: HashMap<i64, QualityProfile> = HashMap::new();
    for (id, body) in store.json_rows(JsonTable::QualityProfile).await? {
        profiles.insert(id, crate::profiles::read_profile(id, &body, &names)?);
    }
    for definition in store.quality_definitions().await? {
        if let Some(min) = definition.min_size {
            context.sizes.insert(
                definition.quality_id,
                SizeRange { min, max: definition.max_size, preferred: definition.preferred_size.unwrap_or(min) },
            );
        }
    }
    context.blocklist = store
        .blocklist()
        .await?
        .into_iter()
        .map(|row| Blocked { franchise_id: row.franchise_id, guid: row.guid, info_hash: row.info_hash, title: row.release_title })
        .collect();
    context.queue = store
        .open_grabs()
        .await?
        .into_iter()
        .map(|grab| QueuedGrab {
            eids: serde_json::from_str(&grab.eids_json).unwrap_or_default(),
            quality_id: sonoko_parser::parse_quality(&grab.release_title).quality.id().into(),
            format_score: grab.custom_format_score,
        })
        .collect();
    let downloaded = store.downloaded_grabs().await?;
    context.downloaded = downloaded
        .iter()
        .map(|grab| Downloaded {
            eids: grab.eids.clone(),
            guid: grab.guid.clone(),
            info_hash: grab.info_hash.clone(),
            title: grab.release_title.clone(),
        })
        .collect();
    for (gid, name, short) in store.anidb_groups().await? {
        for name in [name, short].into_iter().flatten() {
            context.anidb_groups.insert(name.to_lowercase(), gid);
        }
    }
    context.known_files = files
        .iter()
        .filter_map(|file| Some((file.release_group.as_deref()?.to_lowercase(), file.crc32.as_deref()?.to_lowercase())))
        .collect();

    // Each franchise's rules.
    let release_profiles = crate::profiles::release_profiles(state).await?;
    let delay_profiles = crate::profiles::delay_profiles(state).await?;
    let tags = store.franchise_tags().await?;
    // What each file is, by episode: judged by the release it came from when Sonoko downloaded it. Shoko may have
    // renamed the file, and AniDB calls a REPACK version 1.
    let taken: HashMap<i64, &DownloadedGrab> =
        downloaded.iter().flat_map(|grab| grab.shoko_file_ids.iter().map(move |file| (*file, grab))).collect();
    let mut on_disk: HashMap<i64, Vec<(ExistingFile, String, i64)>> = HashMap::new();
    for file in &files {
        let grab = taken.get(&file.shoko_file_id).filter(|grab| grab.shoko_file_ids.len() == 1);
        let name = grab.map_or_else(|| file_name(&file.path).to_string(), |grab| grab.release_title.clone());
        let parsed = sonoko_parser::parse_release(&name);
        let quality = parsed.as_ref().map_or_else(|| sonoko_parser::parse_quality(&name), |parsed| parsed.quality);
        let named = parsed.as_ref().map_or(quality.revision.version, |parsed| parsed.version.max(quality.revision.version));
        let version = file.version.and_then(|version| u32::try_from(version).ok()).unwrap_or(1).max(named);
        let existing = ExistingFile {
            quality_id: quality.quality.id().into(),
            format_score: 0,
            group: file.release_group.clone().or_else(|| parsed.as_ref().and_then(|parsed| parsed.group.clone())),
            version,
        };
        on_disk.entry(file.eid).or_default().push((existing, name, file.size));
    }
    let episodes: HashMap<i64, CatalogEpisode> = catalog_episodes.into_iter().map(|episode| (episode.eid, episode)).collect();
    for franchise in franchises.values() {
        let Some(profile) = profiles.get(&franchise.quality_profile_id).cloned() else { continue };
        let franchise_tags: HashSet<i64> = tags.get(&franchise.id).cloned().unwrap_or_default().into_iter().collect();
        let delay = delay_profiles
            .iter()
            .find(|delay| !delay.tags.is_empty() && delay.tags.iter().any(|tag| franchise_tags.contains(tag)))
            .or_else(|| delay_profiles.iter().find(|delay| delay.tags.is_empty()))
            .cloned()
            .unwrap_or_else(DelayProfile::default_profile);
        let release_profiles = release_profiles
            .iter()
            .filter(|profile| profile.tags.is_empty() || profile.tags.iter().any(|tag| franchise_tags.contains(tag)))
            .filter(|profile| !profile.excluded_tags.iter().any(|tag| franchise_tags.contains(tag)))
            .cloned()
            .collect();
        let mine: Vec<&CatalogEpisode> = episodes.values().filter(|episode| episode.franchise_id == franchise.id).collect();
        let mut missing_by_entry: HashMap<i64, Vec<i64>> = HashMap::new();
        for episode in mine.iter().filter(|episode| episode.monitored && episode.status == "missing") {
            missing_by_entry.entry(episode.aid).or_default().push(episode.eid);
        }
        #[allow(clippy::cast_precision_loss)]
        let runtime = mine.iter().filter_map(|episode| Some((episode.eid, episode.length_min? as f64))).collect();
        context.rules.insert(
            franchise.id,
            Rules {
                franchise_id: franchise.id,
                profile,
                release_profiles,
                delay,
                monitored: mine.iter().filter(|episode| episode.monitored && franchise.monitored).map(|episode| episode.eid).collect(),
                missing_by_entry,
                existing: HashMap::new(),
                runtime,
                // The franchise's own rule, else the library's.
                audio: franchise.audio_language.as_deref().map_or(settings.audio_language, sonoko_decision::language::AudioRule::parse),
                english_groups: Vec::new(),
            },
        );
        // The best file of each episode, by the franchise's own profile.
        let rules = &context.rules[&franchise.id];
        let best: HashMap<i64, ExistingFile> = mine
            .iter()
            .filter_map(|episode| {
                let scored = on_disk.get(&episode.eid)?.iter().map(|(file, name, size)| ExistingFile {
                    format_score: sonoko_decision::decide::score_of_name(&context, rules, name, *size),
                    ..file.clone()
                });
                let best = scored.max_by_key(|file| {
                    (sonoko_decision::decide::profile_rank(&rules.profile, file.quality_id), file.format_score, file.version)
                })?;
                Some((episode.eid, best))
            })
            .collect();
        if let Some(rules) = context.rules.get_mut(&franchise.id) {
            rules.existing = best;
        }
    }
    Ok(Loaded {
        context,
        settings,
        episodes,
        entries: entries.into_iter().map(|entry| (entry.aid, entry)).collect(),
        franchises,
        titles,
        aliases,
    })
}

/// What a search is for.
#[derive(Debug, Clone)]
pub enum Scope {
    Episodes(Vec<i64>),
    /// Every regular episode of an entry (interactive), or its monitored missing ones (automatic).
    Entry {
        franchise_id: i64,
        aid: i64,
    },
    /// A franchise's monitored missing episodes.
    Franchise(i64),
    /// Monitored missing episodes: these, or the ones searched longest ago.
    Missing(Option<Vec<i64>>),
}

fn wanted(loaded: &Loaded, scope: &Scope, automatic: bool) -> Vec<i64> {
    let missing = |episode: &&CatalogEpisode| episode.monitored && episode.status == "missing" && episode.ep_type <= 2;
    let mut eids: Vec<i64> = match scope {
        Scope::Episodes(eids) => eids.iter().copied().filter(|eid| loaded.episodes.contains_key(eid)).collect(),
        Scope::Entry { franchise_id, aid } => loaded
            .episodes
            .values()
            .filter(|episode| episode.franchise_id == *franchise_id && episode.aid == *aid && episode.ep_type == 1)
            .filter(|episode| !automatic || missing(episode))
            .map(|episode| episode.eid)
            .collect(),
        Scope::Franchise(id) => {
            loaded.episodes.values().filter(|episode| episode.franchise_id == *id).filter(missing).map(|episode| episode.eid).collect()
        }
        Scope::Missing(Some(eids)) => {
            eids.iter().copied().filter(|eid| loaded.episodes.get(eid).is_some_and(|episode| missing(&episode))).collect()
        }
        Scope::Missing(None) => {
            let mut all: Vec<&CatalogEpisode> = loaded
                .episodes
                .values()
                .filter(missing)
                .filter(|episode| loaded.franchises.get(&episode.franchise_id).is_some_and(|franchise| franchise.monitored))
                .collect();
            all.sort_by(|a, b| a.last_searched_at.cmp(&b.last_searched_at).then(a.eid.cmp(&b.eid)));
            all.into_iter().take(MISSING_SWEEP_BATCH).map(|episode| episode.eid).collect()
        }
    };
    eids.sort_unstable();
    eids.dedup();
    eids
}

/// Queries for the wanted episodes, entry by entry.
fn queries_for(loaded: &Loaded, eids: &[i64], whole_entry: bool) -> Vec<String> {
    let mut groups: BTreeMap<(i64, i64), Vec<&CatalogEpisode>> = BTreeMap::new();
    for eid in eids {
        if let Some(episode) = loaded.episodes.get(eid) {
            groups.entry((episode.franchise_id, episode.aid)).or_default().push(episode);
        }
    }
    let mut out: Vec<String> = Vec::new();
    for ((franchise_id, aid), episodes) in groups {
        let Some(franchise) = loaded.franchises.get(&franchise_id) else { continue };
        let entry = loaded.entries.get(&aid);
        let regular_count = loaded.episodes.values().filter(|episode| episode.aid == aid && episode.ep_type == 1).count();
        let policy: Value = franchise.policy_json.as_deref().and_then(|text| serde_json::from_str(text).ok()).unwrap_or(Value::Null);
        let target = SearchTarget {
            franchise_title: franchise.title_override.clone().unwrap_or_else(|| franchise.title.clone()),
            entry_titles: loaded.titles.get(&aid).cloned().unwrap_or_default(),
            aliases: loaded.aliases.get(&franchise_id).cloned().unwrap_or_default(),
            entry_kind: entry.map_or_else(|| "tv".to_string(), |entry| entry.kind.clone()),
            season_number: entry.and_then(|entry| entry.season_number).and_then(|season| i32::try_from(season).ok()),
            entry_episode_count: regular_count,
            episodes: episodes
                .iter()
                .map(|episode| {
                    (i32::try_from(episode.ep_number).unwrap_or(0), episode.absolute_number.and_then(|number| i32::try_from(number).ok()))
                })
                .collect(),
            specials: episodes.iter().all(|episode| episode.ep_type == 2),
            want_batch: whole_entry || episodes.len() > 1,
            season_tags: policy["season_tags"].as_bool().or(policy["seasonTags"].as_bool()).unwrap_or(false),
        };
        for query in build_queries(&target, loaded.settings.max_queries) {
            if !out.contains(&query) {
                out.push(query);
            }
        }
    }
    out
}

/// What indexers are asked for: each indexer's settings switch each on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    Interactive,
    Automatic,
    Rss,
}

/// The indexers to ask, their priorities, and the categories to ask for.
pub(crate) async fn indexers(state: &AppState, purpose: Purpose) -> Result<(Vec<i64>, HashMap<i64, i64>, Vec<i64>), ApiError> {
    let now = sonoko_store::now();
    let mut ids = Vec::new();
    let mut priorities = HashMap::new();
    let mut categories: Vec<i64> = vec![ANIME_CATEGORY];
    let mut known = state.store.prowlarr_indexers().await?;
    if known.is_empty() {
        // No list from Prowlarr yet (it is read in the background after the settings are saved, and every 15
        // minutes): read it now rather than report that no indexer is enabled.
        if let Err(error) = crate::integrations::refresh_indexers(state).await {
            tracing::debug!(?error, "could not read Prowlarr's indexers for a search");
        }
        known = state.store.prowlarr_indexers().await?;
    }
    for indexer in known {
        let setting = state.store.indexer_setting(indexer.id).await?;
        priorities.insert(indexer.id, setting.priority);
        let wanted = match purpose {
            Purpose::Interactive => setting.enable_interactive_search,
            Purpose::Automatic => setting.enable_automatic_search,
            Purpose::Rss => setting.enable_rss,
        };
        let backing_off = indexer.disabled_till.as_deref().is_some_and(|till| till > now.as_str());
        if !indexer.enabled || !wanted || backing_off {
            continue;
        }
        ids.push(indexer.id);
        for category in serde_json::from_str::<Vec<i64>>(&setting.extra_categories_json).unwrap_or_default() {
            if !categories.contains(&category) {
                categories.push(category);
            }
        }
    }
    Ok((ids, priorities, categories))
}

pub(crate) async fn prowlarr(state: &AppState) -> Result<ProwlarrClient, ApiError> {
    let row = state.store.prowlarr_config().await?.unwrap_or_default();
    crate::integrations::prowlarr_client(&row, state)?
        .ok_or_else(|| ApiError::bad_request("Prowlarr is not set up: add it in Settings > Indexers"))
}

pub(crate) fn release_info(candidate: ReleaseCandidate, priorities: &HashMap<i64, i64>) -> ReleaseInfo {
    ReleaseInfo {
        indexer_priority: priorities.get(&candidate.indexer_id).copied().unwrap_or(25),
        guid: candidate.guid,
        title: candidate.title,
        size: candidate.size,
        protocol: if candidate.protocol == "torrent" { Protocol::Torrent } else { Protocol::Usenet },
        indexer_id: candidate.indexer_id,
        indexer: candidate.indexer,
        age_minutes: candidate.age_minutes,
        seeders: candidate.seeders,
        leechers: candidate.leechers,
        download_url: candidate.download_url,
        magnet_url: candidate.magnet_url,
        info_hash: candidate.info_hash,
        info_url: candidate.info_url,
        publish_date: candidate.publish_date,
        categories: candidate.categories,
        indexer_flags: 0,
        anidb_aid: None,
        anidb_eid: None,
        audio_languages: None,
    }
}

/// One Anime Tosho lookup by AniDB IDs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ToshoLookup(sonoko_tosho::ToshoQuery);

impl ToshoLookup {
    /// For the search job's message.
    fn describe(&self) -> String {
        let (what, ids) = match &self.0 {
            sonoko_tosho::ToshoQuery::Episodes(ids) => ("episode", ids),
            sonoko_tosho::ToshoQuery::Anime(ids) => ("anime", ids),
        };
        let ids = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        format!("{TOSHO_NAME}: AniDB {what} {ids}")
    }

    /// The key it is cached under, beside Prowlarr's queries.
    fn cache_key(&self, url: &str) -> SearchQuery {
        SearchQuery { query: format!("{url} {}", self.describe()), indexer_ids: vec![TOSHO_INDEXER_ID], categories: Vec::new() }
    }
}

/// What to ask Anime Tosho: the wanted episodes by ID, and for a whole entry or several episodes their anime too,
/// since batches are tagged with the anime alone.
fn tosho_lookups(loaded: &Loaded, eids: &[i64], whole_entry: bool) -> Vec<ToshoLookup> {
    let mut out = Vec::new();
    if eids.is_empty() {
        return out;
    }
    out.push(ToshoLookup(sonoko_tosho::ToshoQuery::Episodes(eids.to_vec())));
    if whole_entry || eids.len() > 1 {
        let mut aids: Vec<i64> = eids.iter().filter_map(|eid| loaded.episodes.get(eid)).map(|episode| episode.aid).collect();
        aids.sort_unstable();
        aids.dedup();
        out.push(ToshoLookup(sonoko_tosho::ToshoQuery::Anime(aids)));
    }
    out
}

pub(crate) fn tosho_client(url: &str) -> Result<sonoko_tosho::ToshoClient, String> {
    let url: url::Url = url.parse().map_err(|_| format!("{TOSHO_NAME}'s URL {url} is not a URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("{TOSHO_NAME}'s URL must start with http:// or https://"));
    }
    sonoko_tosho::ToshoClient::new(url).map_err(|error| error.to_string())
}

/// Anime Tosho's releases for a lookup, as decision-engine releases (a torrent and, once mirrored, an NZB each).
async fn tosho_search(state: &AppState, settings: &ToshoSettings, lookup: &ToshoLookup) -> Result<Vec<ReleaseInfo>, String> {
    let key = lookup.cache_key(&settings.url);
    let entries = match state.tosho_cache.get(&key) {
        Some(entries) => entries,
        None => {
            let entries = tosho_client(&settings.url)?.search(&lookup.0, TOSHO_PAGES).await.map_err(|error| error.to_string())?;
            state.tosho_cache.put(key, entries.clone());
            entries
        }
    };
    let now = jiff::Timestamp::now().as_second();
    Ok(entries.iter().flat_map(|entry| tosho_releases(entry, settings, now)).collect())
}

fn tosho_releases(entry: &sonoko_tosho::ToshoEntry, settings: &ToshoSettings, now: i64) -> Vec<ReleaseInfo> {
    #[allow(clippy::cast_precision_loss)]
    let age_minutes = entry.timestamp.map_or(0.0, |at| ((now - at).max(0) as f64) / 60.0);
    let publish_date = entry.timestamp.and_then(|at| jiff::Timestamp::from_second(at).ok()).map(|at| at.to_string());
    let base = |protocol: Protocol, kind: &str| ReleaseInfo {
        guid: format!("animetosho:{}:{kind}", entry.id),
        title: entry.title.clone(),
        size: entry.total_size.unwrap_or(0).max(0),
        protocol,
        indexer_id: TOSHO_INDEXER_ID,
        indexer: TOSHO_NAME.into(),
        indexer_priority: settings.priority,
        age_minutes,
        seeders: None,
        leechers: None,
        download_url: None,
        magnet_url: None,
        info_hash: None,
        info_url: entry.link.clone(),
        publish_date: publish_date.clone(),
        categories: vec![ANIME_CATEGORY],
        indexer_flags: 0,
        anidb_aid: entry.anidb_aid,
        anidb_eid: entry.anidb_eid,
        audio_languages: None,
    };
    let mut out = Vec::new();
    if settings.torrent && (entry.torrent_url.is_some() || entry.magnet_uri.is_some()) {
        out.push(ReleaseInfo {
            seeders: entry.seeders,
            leechers: entry.leechers,
            download_url: entry.torrent_url.clone(),
            magnet_url: entry.magnet_uri.clone(),
            info_hash: entry.info_hash.as_ref().map(|hash| hash.to_uppercase()),
            ..base(Protocol::Torrent, "torrent")
        });
    }
    if settings.usenet && entry.complete() && entry.nzb_url.is_some() {
        out.push(ReleaseInfo { download_url: entry.nzb_url.clone(), ..base(Protocol::Usenet, "nzb") });
    }
    out
}

/// The outcome of a search.
pub struct Searched {
    pub decisions: Vec<Decision>,
    pub wanted: Vec<i64>,
    pub queries: Vec<String>,
    loaded: Loaded,
}

/// Runs a search: queries Prowlarr and Anime Tosho (or the cache) and decides on every result.
/// Episodes `held` back are not searched for.
pub async fn search(state: &AppState, scope: Scope, automatic: bool, held: &HashSet<i64>) -> Result<Searched, ApiError> {
    let mut loaded = load(state, automatic).await?;
    let mut wanted = wanted(&loaded, &scope, automatic);
    wanted.retain(|eid| !held.contains(eid));
    let whole_entry = matches!(scope, Scope::Entry { .. });
    let episodes_only = matches!(scope, Scope::Episodes(_));
    let mut queries = queries_for(&loaded, &wanted, whole_entry);
    if queries.is_empty() {
        return Ok(Searched { decisions: Vec::new(), wanted, queries, loaded });
    }
    // Anime Tosho joins automatic searches only when its own switch says so.
    let tosho = loaded.settings.tosho.clone().filter(|tosho| !automatic || tosho.automatic);
    let prowlarr_row = state.store.prowlarr_config().await?.unwrap_or_default();
    let client = crate::integrations::prowlarr_client(&prowlarr_row, state)?;
    if client.is_none() && loaded.settings.tosho.is_none() {
        return Err(ApiError::bad_request("Prowlarr is not set up: add it in Settings > Indexers"));
    }
    let purpose = if automatic { Purpose::Automatic } else { Purpose::Interactive };
    let (indexer_ids, priorities, categories) = if client.is_some() { indexers(state, purpose).await? } else { Default::default() };
    // No indexer enabled for this kind of search: ask Prowlarr nothing. An empty indexer list would mean "every
    // indexer" to Prowlarr, so an automatic search would have used indexers set to interactive search only.
    let client = client.filter(|_| !indexer_ids.is_empty());
    if client.is_none() && tosho.is_none() {
        let kind = if automatic { "automatic" } else { "interactive" };
        return Err(ApiError::bad_request(format!(
            "No indexer is enabled for {kind} search (Settings > Indexers), so nothing was searched"
        )));
    }
    let mut releases: Vec<ReleaseInfo> = Vec::new();
    let mut failures = Vec::new();
    let mut asked = 0;
    if let Some(client) = client {
        let mut candidates: Vec<ReleaseCandidate> = Vec::new();
        for text in &queries {
            asked += 1;
            let query = SearchQuery { query: text.clone(), indexer_ids: indexer_ids.clone(), categories: categories.clone() };
            let results = match state.search_cache.get(&query) {
                Some(results) => results,
                None => match client.search(&query).await {
                    Ok(results) => {
                        state.search_cache.put(query, results.clone());
                        results
                    }
                    Err(error) => {
                        failures.push(error.to_string());
                        continue;
                    }
                },
            };
            for result in results {
                if !candidates.iter().any(|have| have.guid == result.guid && have.indexer_id == result.indexer_id) {
                    candidates.push(result);
                }
            }
        }
        releases.extend(candidates.into_iter().map(|candidate| release_info(candidate, &priorities)));
    } else {
        queries.clear();
    }
    if let Some(tosho) = &tosho {
        for lookup in tosho_lookups(&loaded, &wanted, whole_entry) {
            asked += 1;
            queries.push(lookup.describe());
            match tosho_search(state, tosho, &lookup).await {
                Ok(found) => {
                    for release in found {
                        if !releases.iter().any(|have| have.guid == release.guid && have.indexer_id == release.indexer_id) {
                            releases.push(release);
                        }
                    }
                }
                Err(error) => failures.push(error),
            }
        }
    }
    if releases.is_empty() && failures.len() == asked {
        // The same failure from every query once ("could not reach Anime Tosho: …").
        let mut reasons: Vec<String> = Vec::new();
        for failure in failures {
            if !reasons.contains(&failure) {
                reasons.push(failure);
            }
        }
        return Err(ApiError::bad_request(format!("Search failed: {}", reasons.join("; "))));
    }
    let mut decisions = decide_all(&loaded.context, releases);
    // Releases for other episodes are shown, as in Sonarr, but not chosen.
    let wanted_set: HashSet<i64> = wanted.iter().copied().collect();
    for decision in &mut decisions {
        let Some(mapping) = decision.mapping.as_ref().filter(|mapping| !mapping.eids.is_empty()) else { continue };
        let requested = mapping.eids.iter().any(|eid| wanted_set.contains(eid));
        let extra = mapping.eids.iter().filter(|eid| !wanted_set.contains(eid)).count();
        if !requested {
            decision.rejections.push(Rejection {
                code: "episodeNotRequested",
                reason: "Not an episode this search asked for".into(),
                kind: RejectionType::Permanent,
            });
        } else if episodes_only && extra > 0 {
            // As in Sonarr: an episode search does not take a season pack.
            decision.rejections.push(Rejection {
                code: "batchForEpisodeSearch",
                reason: format!("Holds {extra} more episode(s) than this search asked for: search the season for batches"),
                kind: RejectionType::Permanent,
            });
        }
    }
    check_audio(state, &loaded, &mut decisions).await;
    learn_dub_groups(state, &mut loaded, &mut decisions).await;
    sort_best(&loaded.context, &mut decisions);
    // Any of them can be grabbed by guid for the next 30 minutes.
    state.releases.remember(&decisions);
    Ok(Searched { decisions, wanted, queries, loaded })
}

// ── Interactive search ──────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseQuery {
    episode_id: Option<i64>,
    series_id: Option<i64>,
    season_number: Option<i64>,
    /// Sonoko: an entry by its AniDB ID.
    season_aid: Option<i64>,
}

/// `GET /release`: interactive search for an episode or an entry (the UI's season is the entry's position).
pub async fn list(State(state): State<AppState>, Query(query): Query<ReleaseQuery>) -> Result<Json<Vec<Value>>, ApiError> {
    let scope = if let Some(eid) = query.episode_id {
        Scope::Episodes(vec![eid])
    } else if let Some(franchise_id) = query.series_id {
        let entries = state.store.entries(franchise_id).await?;
        let entry = match (query.season_aid, query.season_number) {
            (Some(aid), _) => entries.iter().find(|entry| entry.aid == aid),
            (None, Some(position)) => entries.iter().find(|entry| entry.sort_order == position),
            (None, None) => None,
        };
        match entry {
            Some(entry) => Scope::Entry { franchise_id, aid: entry.aid },
            None if query.season_number.is_none() && query.season_aid.is_none() => Scope::Franchise(franchise_id),
            None => return Err(ApiError::not_found()),
        }
    } else if let Some(aid) = query.season_aid {
        let franchise_id = state.store.franchise_of(aid).await?.ok_or_else(ApiError::not_found)?;
        Scope::Entry { franchise_id, aid }
    } else {
        return Err(ApiError::bad_request("give episodeId, or seriesId with seasonNumber"));
    };
    let searched = search(&state, scope, false, &HashSet::new()).await?;
    let wanted: HashSet<i64> = searched.wanted.iter().copied().collect();
    Ok(Json(searched.decisions.iter().map(|decision| release_resource(&searched.loaded, decision, &wanted)).collect()))
}

fn source_name(source: sonoko_parser::QualitySource) -> &'static str {
    use sonoko_parser::QualitySource as S;
    match source {
        S::Unknown => "unknown",
        S::Television => "television",
        S::TelevisionRaw => "televisionRaw",
        S::Web => "web",
        S::WebRip => "webRip",
        S::Dvd => "dvd",
        S::Bluray => "bluray",
        S::BlurayRaw => "blurayRaw",
    }
}

/// A decision in the shape the UI's interactive search reads (Sonarr's `ReleaseResource`, nested form).
fn release_resource(loaded: &Loaded, decision: &Decision, wanted: &HashSet<i64>) -> Value {
    let release = &decision.release;
    let parsed = decision.parsed.as_ref();
    let mapping = decision.mapping.as_ref();
    let quality = decision.quality;
    let entries = &loaded.entries;
    let mapped_episodes: Vec<Value> = mapping
        .map(|mapping| {
            mapping
                .eids
                .iter()
                .filter_map(|eid| loaded.episodes.get(eid))
                .map(|episode| {
                    json!({
                        "id": episode.eid,
                        "episodeFileId": 0,
                        "seasonNumber": entries.get(&episode.aid).map_or(0, |entry| entry.sort_order),
                        // Sonoko: the entry's title, shown in place of the season number.
                        "seasonTitle": loaded.titles.get(&episode.aid).and_then(|titles| titles.first()),
                        "episodeNumber": episode.ep_number,
                        "absoluteEpisodeNumber": episode.absolute_number,
                        "title": "",
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mapped_season = mapping.and_then(|mapping| entries.get(&mapping.aid)).map(|entry| entry.sort_order);
    let languages: Vec<Value> = parsed
        .map(|parsed| sonoko_decision::decide::languages(parsed, &release.title))
        .unwrap_or_default()
        .into_iter()
        .map(|id| json!({ "id": id, "name": if id == 1 { "English" } else { "Japanese" } }))
        .collect();
    let episode_requested = mapping.is_some_and(|mapping| mapping.eids.iter().any(|eid| wanted.contains(eid)));
    let hours = release.age_minutes / 60.0;
    json!({
        "id": 0,
        "guid": release.guid,
        "parsedInfo": {
            "quality": {
                "quality": { "id": quality.quality.id(), "name": quality.quality.name(), "source": source_name(quality.quality.source()), "resolution": quality.quality.resolution() },
                "revision": { "version": quality.revision.version, "real": quality.revision.real, "isRepack": quality.revision.is_repack },
            },
            "releaseGroup": parsed.and_then(|parsed| parsed.group.clone()).unwrap_or_default(),
            "releaseHash": parsed.and_then(|parsed| parsed.crc32.clone()).unwrap_or_default(),
            "fullSeason": parsed.is_some_and(|parsed| parsed.batch),
            "seasonNumbers": parsed.and_then(|parsed| parsed.season.or(parsed.season_hint)).map(|season| vec![season]).unwrap_or_default(),
            "seriesTitle": parsed.map(|parsed| parsed.title_raw.clone()).unwrap_or_default(),
            "episodeNumbers": parsed.filter(|parsed| !parsed.absolute).map(|parsed| parsed.episodes.clone()).unwrap_or_default(),
            "absoluteEpisodeNumbers": parsed.filter(|parsed| parsed.absolute).map(|parsed| parsed.episodes.clone()).unwrap_or_default(),
            "isDaily": parsed.is_some_and(|parsed| parsed.air_date.is_some()),
            "isAbsoluteNumbering": parsed.is_some_and(|parsed| parsed.absolute),
            "isPossibleSpecialEpisode": parsed.is_some_and(|parsed| parsed.special.is_some()),
            "special": parsed.is_some_and(|parsed| parsed.special.is_some()),
            // Sonoko: the anime fields.
            "anime": parsed,
        },
        "release": {
            "guid": release.guid,
            "age": (release.age_minutes / 1440.0).floor(),
            "ageHours": hours,
            "ageMinutes": release.age_minutes,
            "size": release.size,
            "indexerId": release.indexer_id,
            "indexer": release.indexer,
            "title": release.title,
            "tvdbId": 0,
            "tvRageId": 0,
            "publishDate": release.publish_date,
            "commentUrl": release.info_url,
            "downloadUrl": release.download_url,
            "infoUrl": release.info_url,
            "protocol": release.protocol.name(),
            "indexerFlags": release.indexer_flags,
            "seeders": release.seeders,
            "leechers": release.leechers,
            "magnetUrl": release.magnet_url,
            "infoHash": release.info_hash,
        },
        "decision": {
            "approved": decision.approved(),
            "temporarilyRejected": decision.temporarily_rejected(),
            "rejected": !decision.approved() && !decision.temporarily_rejected(),
            "rejections": decision.rejections.iter().map(|rejection| json!({
                "reason": rejection.code,
                "message": rejection.reason,
                "type": match rejection.kind { RejectionType::Permanent => "permanent", RejectionType::Temporary => "temporary" },
            })).collect::<Vec<_>>(),
        },
        "qualityWeight": decision.quality_rank.max(0) * 100 + i64::from(quality.revision.version),
        "languages": languages,
        "mappedSeriesId": mapping.map(|mapping| mapping.franchise_id),
        "mappedSeasonNumber": mapped_season,
        "mappedSeasonTitle": mapping.and_then(|mapping| loaded.titles.get(&mapping.aid)).and_then(|titles| titles.first()),
        "mappedEpisodeNumbers": mapped_episodes.iter().map(|episode| episode["episodeNumber"].clone()).collect::<Vec<_>>(),
        "mappedAbsoluteEpisodeNumbers": mapped_episodes.iter().filter_map(|episode| episode["absoluteEpisodeNumber"].as_i64()).collect::<Vec<_>>(),
        "mappedEpisodeInfo": mapped_episodes,
        "episodeRequested": episode_requested,
        "downloadAllowed": mapping.is_some_and(|mapping| !mapping.eids.is_empty()),
        "releaseWeight": 0,
        "customFormats": decision.custom_formats.iter().map(|format| json!({ "id": format.id, "name": format.name })).collect::<Vec<_>>(),
        "customFormatScore": decision.custom_format_score,
        // Sonoko: mapping confidence; below the automatic-grab threshold the UI marks the release uncertain.
        "mappingConfidence": mapping.map(|mapping| mapping.confidence),
        "uncertain": decision.uncertain,
        // Sonoko: its audio tracks' languages, when read from the files (Anime Tosho's MediaInfo).
        "audioLanguages": decision.release.audio_languages,
    })
}

// ── Automatic search ────────────────────────────────────────────────────────

/// The episodes automatic search leaves alone: a download of theirs is in the dump folder.
pub(crate) async fn held(state: &AppState) -> Result<HashSet<i64>, JobError> {
    state.store.held_episodes().await.map_err(|error| JobError::Retry(error.to_string()))
}

/// Refuses the releases that hold an episode automatic search leaves alone, batches too.
pub(crate) fn hold_back(decisions: &mut [Decision], held: &HashSet<i64>) {
    for decision in decisions {
        if decision.mapping.as_ref().is_some_and(|mapping| mapping.eids.iter().any(|eid| held.contains(eid))) {
            decision.rejections.push(Rejection {
                code: "setAside",
                reason: "A download of its episode is set aside in the dump folder (Activity > Dump Folder)".into(),
                kind: RejectionType::Permanent,
            });
        }
    }
}

/// Whether a release may be taken now: it covers wanted episodes nothing taken covers, and overlaps nothing taken.
fn takes(decision: &Decision, wanted: &HashSet<i64>, covered: &HashSet<i64>) -> bool {
    let Some(mapping) = decision.mapping.as_ref().filter(|_| decision.approved()) else { return false };
    mapping.eids.iter().any(|eid| wanted.contains(eid) && !covered.contains(eid)) && !mapping.eids.iter().any(|eid| covered.contains(eid))
}

/// Grabs the best accepted releases for the wanted episodes. Best first; a release that cannot be grabbed (no
/// client for its protocol, Prowlarr or the client down) gives way to the next one for the same episodes. Batches
/// sort with their quality, so they go first. Answers what was grabbed, what failed, and how many were tried.
pub(crate) async fn grab_best(
    state: &AppState,
    decisions: &[Decision],
    wanted: &HashSet<i64>,
    trigger: &str,
) -> (Vec<String>, Vec<String>, usize) {
    let mut covered: HashSet<i64> = HashSet::new();
    let mut grabbed = Vec::new();
    let mut failures = Vec::new();
    let mut accepted = 0;
    for decision in decisions {
        if !takes(decision, wanted, &covered) {
            continue;
        }
        accepted += 1;
        match crate::grab::grab(state, decision, None, None, trigger).await {
            Ok(grab) => {
                covered.extend(grab.eids.iter().copied());
                grabbed.push(grab.release_title);
            }
            Err(error) => failures.push(format!("'{}': {}", decision.release.title, error.message())),
        }
    }
    (grabbed, failures, accepted)
}

/// The queries, quoted, for a job's message.
fn quoted(queries: &[String]) -> String {
    if queries.is_empty() {
        return "no queries".into();
    }
    queries.iter().map(|query| format!("'{query}'")).collect::<Vec<_>>().join(", ")
}

/// Runs an automatic search job and records what it would grab.
/// Episodes whose download the user set aside in the dump folder are left alone, unless `held_too`: the user asked for
/// these very episodes.
pub async fn run_automatic(state: &AppState, scope: Scope, held_too: bool) -> JobResult {
    let held = if held_too { HashSet::new() } else { held(state).await? };
    let mut searched = search(state, scope, true, &held).await.map_err(|error| JobError::Fail(error.message()))?;
    hold_back(&mut searched.decisions, &held);
    if searched.wanted.is_empty() {
        return Ok("No monitored missing episodes to search for".into());
    }
    state.store.mark_searched(&searched.wanted).await.map_err(|error| JobError::Retry(error.to_string()))?;
    let wanted: HashSet<i64> = searched.wanted.iter().copied().collect();
    let (grabbed, failures, accepted) = grab_best(state, &searched.decisions, &wanted, "automatic").await;
    let rejected = searched.decisions.len() - searched.decisions.iter().filter(|decision| decision.approved()).count();
    if accepted == 0 {
        return Ok(format!(
            "Searched {} episode(s) with {}: {} release(s) found, none accepted",
            searched.wanted.len(),
            quoted(&searched.queries),
            searched.decisions.len()
        ));
    }
    if grabbed.is_empty() {
        // Nothing reached a client. Retrying cannot fix a missing client; the next search (or a manual one) will.
        return Err(JobError::Fail(format!("Could not grab: {}", failures.join("; "))));
    }
    let mut message = format!(
        "Searched {} episode(s) with {}: grabbed {} ({rejected} rejected)",
        searched.wanted.len(),
        quoted(&searched.queries),
        grabbed.iter().map(|title| format!("'{title}'")).collect::<Vec<_>>().join(", ")
    );
    if !failures.is_empty() {
        message.push_str(&format!(". Not grabbed: {}", failures.join("; ")));
    }
    Ok(message)
}

/// The scope a search command names.
pub async fn command_scope(state: &AppState, name: &str, payload: &Value) -> Result<Scope, JobError> {
    let ids = |key: &str| payload[key].as_array().map(|values| values.iter().filter_map(Value::as_i64).collect::<Vec<i64>>());
    match name {
        "EpisodeSearch" => Ok(Scope::Episodes(ids("episodeIds").unwrap_or_default())),
        "SeasonSearch" => {
            let franchise_id = payload["seriesId"].as_i64().ok_or_else(|| JobError::Fail("SeasonSearch needs seriesId".into()))?;
            let position = payload["seasonNumber"].as_i64();
            let aid = match payload["seasonAid"].as_i64() {
                Some(aid) => aid,
                None => {
                    let entries = state.store.entries(franchise_id).await.map_err(|error| JobError::Retry(error.to_string()))?;
                    entries
                        .iter()
                        .find(|entry| Some(entry.sort_order) == position)
                        .map(|entry| entry.aid)
                        .ok_or_else(|| JobError::Fail("no such season in the series".into()))?
                }
            };
            Ok(Scope::Entry { franchise_id, aid })
        }
        "SeriesSearch" => {
            Ok(Scope::Franchise(payload["seriesId"].as_i64().ok_or_else(|| JobError::Fail("SeriesSearch needs seriesId".into()))?))
        }
        _ => Ok(Scope::Missing(ids("episodeIds").filter(|ids| !ids.is_empty()))),
    }
}

/// Registers the search commands.
pub fn register(state: &AppState) {
    for name in ["EpisodeSearch", "SeasonSearch", "SeriesSearch", "MissingEpisodeSearch"] {
        let job_state = state.clone();
        state.jobs.register(name, sonoko_jobs::Lane::Indexer, move |context: JobContext| {
            let state = job_state.clone();
            async move {
                let scope = command_scope(&state, name, &context.payload).await?;
                // A search of the episode itself was asked for, unless a failed or deleted file set it off.
                let asked = name == "EpisodeSearch" && context.payload["trigger"].is_null();
                run_automatic(&state, scope, asked).await
            }
        });
    }
}

// ── Search aliases ──────────────────────────────────────────────────────────

/// `GET /series/{id}/searchalias`: the franchise's search aliases.
pub async fn get_aliases(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let aliases: Vec<Value> = state
        .store
        .search_aliases()
        .await?
        .into_iter()
        .filter(|alias| alias.franchise_id == id)
        .map(|alias| json!({ "alias": alias.alias, "learned": alias.learned }))
        .collect();
    Ok(Json(json!(aliases)))
}

#[derive(Debug, Deserialize)]
pub struct AliasBody {
    aliases: Vec<String>,
}

/// `PUT /series/{id}/searchalias`: replaces the typed-in aliases (learned ones stay).
pub async fn put_aliases(State(state): State<AppState>, Path(id): Path<i64>, Json(body): Json<AliasBody>) -> Result<Json<Value>, ApiError> {
    state.store.franchise(id).await?.ok_or_else(ApiError::not_found)?;
    state.store.set_search_aliases(id, &body.aliases).await?;
    get_aliases(State(state), Path(id)).await
}
