//! Franchises in the database.
//!
//! Runs the pure franchise engine over the mirror and keeps what it computes:
//! entries, links, orphaned overrides and episode states. Handles the parts of
//! the bible's algorithm that need the database: identity (step 10: a merge
//! keeps the older franchise; a split-off part becomes a new franchise with the
//! same monitoring) and the diff (step 11: new entries follow "monitor new
//! entries").

mod audit;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde::Serialize;
use sonoko_franchise::{
    AnimeFacts, AnimeKind, EpisodeFacts, Input, Layout, Override, OverrideAction, PartialDate, Policy, Relation, RelationEdge,
    build_franchise,
};
use sonoko_store::{FranchiseEdit, NewEntry, SqliteConnection, Store, StoreError};
use thiserror::Error;
use tokio::sync::{Mutex, broadcast};
use tracing::{info, warn};

pub use audit::{FranchiseAudit, Home, Misplaced, Named, Reason, Step};
pub use sonoko_franchise::{Layout as FranchiseLayout, OverrideAction as Action};

/// A related anime the franchise is waiting for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub aid: i64,
    /// The entry whose relation names it.
    pub from_aid: i64,
    /// As AniDB names it, from `from_aid`'s side: `sequel`, `side_story`, …
    pub relation: String,
    /// When Sonoko last asked Shoko to fetch it, if ever.
    pub requested_at: Option<String>,
}

#[derive(Debug, Error)]
pub enum LibraryError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("{0}")]
    Invalid(String),
}

impl From<sonoko_store::SqlError> for LibraryError {
    fn from(error: sonoko_store::SqlError) -> Self {
        LibraryError::Store(StoreError::Sql(error))
    }
}

pub type Result<T, E = LibraryError> = std::result::Result<T, E>;

/// How a new franchise is monitored.
#[derive(Debug, Clone)]
pub struct AddOptions {
    pub monitored: bool,
    /// none | main_only | all
    pub monitor_new_entries: String,
}

impl Default for AddOptions {
    fn default() -> Self {
        Self { monitored: true, monitor_new_entries: "all".into() }
    }
}

/// What one franchise write did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub franchise_id: i64,
    pub created: bool,
    /// Related anime Shoko has not cached.
    pub missing: Vec<i64>,
    /// Franchises merged into this one (and deleted).
    pub merged: Vec<i64>,
    /// Anime that left this franchise.
    pub removed: Vec<i64>,
}

/// The result of adding a franchise.
#[derive(Debug, Clone, PartialEq)]
pub enum Added {
    Created(Outcome),
    /// The anime already belongs to this franchise.
    Exists(i64),
    /// The mirror does not hold this anime yet.
    NotCached,
}

/// What a bulk run did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub created: Vec<i64>,
    pub updated: Vec<i64>,
    pub merged: Vec<i64>,
    pub missing: BTreeSet<i64>,
}

impl Summary {
    fn absorb(&mut self, outcome: &Outcome) {
        if outcome.created {
            self.created.push(outcome.franchise_id);
        } else {
            self.updated.push(outcome.franchise_id);
        }
        self.merged.extend(&outcome.merged);
        self.missing.extend(&outcome.missing);
    }
}

/// The mirror as the engine reads it.
struct EngineData {
    anime: HashMap<i64, AnimeFacts>,
    relations: Vec<RelationEdge>,
    episodes: Vec<EpisodeFacts>,
}

impl EngineData {
    async fn load(conn: &mut SqliteConnection) -> Result<Self> {
        let anime = sonoko_store::all_anime_facts(conn)
            .await?
            .into_iter()
            .map(|row| {
                let facts = AnimeFacts {
                    aid: row.aid,
                    kind: AnimeKind::parse(&row.kind),
                    title: row.title,
                    start: row.start_date.as_deref().and_then(PartialDate::parse),
                    end: row.end_date.as_deref().and_then(PartialDate::parse),
                    eps_regular: row.eps_regular,
                    start_text: row.start_date,
                };
                (row.aid, facts)
            })
            .collect();
        let relations = sonoko_store::all_relations(conn)
            .await?
            .into_iter()
            .map(|(aid, related_aid, kind)| RelationEdge { aid, related_aid, relation: Relation::parse(&kind) })
            .collect();
        let episodes = sonoko_store::regular_episodes(conn)
            .await?
            .into_iter()
            .map(|(eid, aid, number)| EpisodeFacts { eid, aid, ep_type: 1, number })
            .collect();
        Ok(Self { anime, relations, episodes })
    }
}

/// Overrides across all franchises, as the engine needs them.
#[derive(Default)]
struct OverrideSet {
    by_franchise: HashMap<i64, Vec<Override>>,
    global_cuts: Vec<(i64, i64)>,
    /// Pinned aid → franchise.
    pins: HashMap<i64, i64>,
}

impl OverrideSet {
    async fn load(conn: &mut SqliteConnection) -> Result<Self> {
        Ok(Self::without(&sonoko_store::all_overrides(conn).await?, None))
    }

    /// Those stored, but for one.
    fn without(rows: &[sonoko_store::OverrideRow], left_out: Option<i64>) -> Self {
        let mut set = OverrideSet::default();
        for row in rows.iter().filter(|row| Some(row.id) != left_out) {
            let action: OverrideAction = match serde_json::from_str(&row.payload_json) {
                Ok(action) => action,
                Err(error) => {
                    warn!(id = row.id, %error, "skipping an override that does not parse");
                    continue;
                }
            };
            set.global_cuts.extend(action.global_cuts(row.aid));
            if let (OverrideAction::Pin {}, Some(aid)) = (&action, row.aid) {
                set.pins.insert(aid, row.franchise_id);
            }
            set.by_franchise.entry(row.franchise_id).or_default().push(Override { id: row.id, aid: row.aid, action });
        }
        set
    }

    fn excluded_for(&self, franchise_id: Option<i64>) -> HashSet<i64> {
        self.pins.iter().filter(|(_, owner)| Some(**owner) != franchise_id).map(|(aid, _)| *aid).collect()
    }
}

/// What changed in the library, for live updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryEvent {
    /// A franchise was created or its layout, settings or episodes changed.
    Changed(i64),
    /// A franchise was created (sent with `Changed`).
    Added(i64),
    /// Anime left a franchise, or other franchises were merged into it (sent with `Changed`).
    Restructured(i64),
    /// Anime joined an existing franchise as new entries.
    EntriesAdded { franchise_id: i64, aids: Vec<i64> },
    /// Episodes whose status changed (files came or went, air dates passed).
    EpisodesChanged(Vec<sonoko_store::EpisodeStatusChange>),
    /// A franchise was merged away or deleted.
    Removed(i64),
    /// Episode statuses were recomputed (files came or went): any franchise's counts may differ.
    StatusRefreshed,
}

/// The id used for a franchise's title override, applied after every stored override.
const TITLE_OVERRIDE_ID: i64 = i64::MAX;

/// Franchise operations. Cheap to clone; writes are serialized.
#[derive(Clone)]
pub struct Library {
    store: Store,
    policy: Arc<Policy>,
    lock: Arc<Mutex<()>>,
    events: broadcast::Sender<LibraryEvent>,
}

enum Target {
    Existing(i64),
    New { seed: i64, options: AddOptions },
}

impl Library {
    pub fn new(store: Store) -> Self {
        let (events, _) = broadcast::channel(256);
        Self { store, policy: Arc::new(Policy::default()), lock: Arc::new(Mutex::new(())), events }
    }

    /// Live changes to the library. A receiver that falls behind misses events (and should reload everything).
    pub fn subscribe(&self) -> broadcast::Receiver<LibraryEvent> {
        self.events.subscribe()
    }

    fn emit(&self, event: LibraryEvent) {
        // Nobody listening is fine.
        let _ = self.events.send(event);
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    fn policy_for(&self, policy_json: Option<&str>) -> Policy {
        policy_json.and_then(|json| serde_json::from_str(json).ok()).unwrap_or_else(|| (*self.policy).clone())
    }

    /// The layout an anime would get as a new franchise, without saving anything.
    pub async fn preview(&self, aid: i64) -> Result<Layout> {
        let mut conn = self.store.pool().acquire().await?;
        let data = EngineData::load(&mut conn).await?;
        let overrides = OverrideSet::load(&mut conn).await?;
        Ok(build(&data, aid, &self.policy, &[], &overrides.global_cuts, &overrides.excluded_for(None)))
    }

    /// Related anime a franchise would take in once Shoko has them (the engine's `missing`: bible, "waiting for AniDB
    /// data"), each with the entry that names it, the relation and when Shoko was last asked for it.
    pub async fn waiting(&self, franchise_id: i64) -> Result<Vec<Waiting>> {
        let mut conn = self.store.pool().acquire().await?;
        let Some(franchise) = sonoko_store::franchise_row(&mut conn, franchise_id).await? else { return Ok(Vec::new()) };
        let data = EngineData::load(&mut conn).await?;
        let overrides = OverrideSet::load(&mut conn).await?;
        let policy = self.policy_for(franchise.policy_json.as_deref());
        let own = overrides.by_franchise.get(&franchise_id).cloned().unwrap_or_default();
        let layout = build(&data, franchise.anchor_aid, &policy, &own, &overrides.global_cuts, &overrides.excluded_for(Some(franchise_id)));
        let entries: HashSet<i64> = layout.entries.iter().map(|entry| entry.aid).collect();
        let mut waiting = Vec::new();
        for (aid, related_aid, relation) in sonoko_store::all_relations(&mut conn).await? {
            if entries.contains(&aid) && layout.missing.contains(&related_aid) && !waiting.iter().any(|w: &Waiting| w.aid == related_aid) {
                let requested_at = sonoko_store::fetch_requested_at(&mut conn, related_aid).await?;
                waiting.push(Waiting { aid: related_aid, from_aid: aid, relation, requested_at });
            }
        }
        waiting.sort_by_key(|w| w.aid);
        Ok(waiting)
    }

    /// Adds the franchise around an anime.
    pub async fn add(&self, aid: i64, options: AddOptions) -> Result<Added> {
        let _guard = self.lock.lock().await;
        if let Some(id) = self.store.franchise_of(aid).await? {
            return Ok(Added::Exists(id));
        }
        let data = EngineData::load(&mut *self.store.pool().acquire().await?).await?;
        if !data.anime.contains_key(&aid) {
            return Ok(Added::NotCached);
        }
        let outcome = self.persist(&data, Target::New { seed: aid, options }).await?;
        self.home_removed(&data, std::slice::from_ref(&outcome)).await?;
        Ok(Added::Created(outcome))
    }

    /// Recomputes one franchise. `None` when it does not exist.
    pub async fn recompute(&self, franchise_id: i64) -> Result<Option<Outcome>> {
        let _guard = self.lock.lock().await;
        if self.store.franchise(franchise_id).await?.is_none() {
            return Ok(None);
        }
        let data = EngineData::load(&mut *self.store.pool().acquire().await?).await?;
        let outcome = self.persist(&data, Target::Existing(franchise_id)).await?;
        self.home_removed(&data, std::slice::from_ref(&outcome)).await?;
        Ok(Some(outcome))
    }

    /// Recomputes every franchise, then gives every collected anime without one a franchise (bible mirror step 7).
    pub async fn recompute_all(&self) -> Result<Summary> {
        let _guard = self.lock.lock().await;
        let data = EngineData::load(&mut *self.store.pool().acquire().await?).await?;
        let mut summary = Summary::default();
        let mut outcomes = Vec::new();
        for franchise in self.store.franchises().await? {
            // A franchise merged away earlier in this run is gone.
            if self.store.franchise(franchise.id).await?.is_none() {
                continue;
            }
            let outcome = self.persist(&data, Target::Existing(franchise.id)).await?;
            breathe().await;
            summary.absorb(&outcome);
            outcomes.push(outcome);
        }
        let homed = self.home_removed(&data, &outcomes).await?;
        merge_summary(&mut summary, homed);
        let unassigned = self.sync_unassigned_locked(&data).await?;
        merge_summary(&mut summary, unassigned);
        self.refresh_status_locked().await?;
        info!(created = summary.created.len(), updated = summary.updated.len(), merged = summary.merged.len(), "franchises recomputed");
        Ok(summary)
    }

    /// After a files-only re-sync: files never change a franchise's layout, so only episode status is refreshed, and
    /// collected anime that have no franchise yet get one.
    pub async fn files_synced(&self) -> Result<Summary> {
        let _guard = self.lock.lock().await;
        let data = EngineData::load(&mut *self.store.pool().acquire().await?).await?;
        let summary = self.sync_unassigned_locked(&data).await?;
        self.refresh_status_locked().await?;
        Ok(summary)
    }

    /// Recomputes the franchises an anime change can affect (those holding it or a relation of it), then gives
    /// collected anime without a franchise one.
    pub async fn anime_changed(&self, aids: &[i64]) -> Result<Summary> {
        let _guard = self.lock.lock().await;
        let data = EngineData::load(&mut *self.store.pool().acquire().await?).await?;
        let touched = sonoko_store::franchises_touching(&mut *self.store.pool().acquire().await?, aids).await?;
        let mut summary = Summary::default();
        let mut outcomes = Vec::new();
        for id in touched {
            if self.store.franchise(id).await?.is_none() {
                continue;
            }
            let outcome = self.persist(&data, Target::Existing(id)).await?;
            breathe().await;
            summary.absorb(&outcome);
            outcomes.push(outcome);
        }
        let homed = self.home_removed(&data, &outcomes).await?;
        merge_summary(&mut summary, homed);
        let unassigned = self.sync_unassigned_locked(&data).await?;
        merge_summary(&mut summary, unassigned);
        self.refresh_status_locked().await?;
        Ok(summary)
    }

    async fn sync_unassigned_locked(&self, data: &EngineData) -> Result<Summary> {
        let mut summary = Summary::default();
        loop {
            let unassigned = sonoko_store::collected_unassigned(&mut *self.store.pool().acquire().await?).await?;
            let Some(&seed) = unassigned.first() else { break };
            let outcome = self.persist(data, Target::New { seed, options: AddOptions::default() }).await?;
            breathe().await;
            let made_progress = self.store.franchise_of(seed).await?.is_some();
            summary.absorb(&outcome);
            if !made_progress {
                warn!(seed, "could not place a collected anime in a franchise");
                break;
            }
        }
        Ok(summary)
    }

    /// Anime that left a franchise and still have files become a franchise of their own, monitored like the old one.
    /// Those pinned to a franchise are on their way there: one of their own would take in their relations, and then merge
    /// with where they are going.
    async fn home_removed(&self, data: &EngineData, outcomes: &[Outcome]) -> Result<Summary> {
        let mut summary = Summary::default();
        for outcome in outcomes {
            if outcome.removed.is_empty() {
                continue;
            }
            let Some(old) = self.store.franchise(outcome.franchise_id).await? else { continue };
            let with_files = sonoko_store::aids_with_files(&mut *self.store.pool().acquire().await?, &outcome.removed).await?;
            let pins = OverrideSet::load(&mut *self.store.pool().acquire().await?).await?.pins;
            for &aid in &outcome.removed {
                if pins.contains_key(&aid) {
                    continue;
                }
                if !with_files.contains(&aid) || self.store.franchise_of(aid).await?.is_some() {
                    continue;
                }
                let options = AddOptions { monitored: old.monitored, monitor_new_entries: old.monitor_new_entries.clone() };
                let split = self.persist(data, Target::New { seed: aid, options }).await?;
                let mut tx = self.store.begin().await?;
                let detail = serde_json::json!({ "splitFrom": outcome.franchise_id, "anchor": aid }).to_string();
                sonoko_store::add_history(&mut tx, "franchise.restructured", Some(split.franchise_id), &detail).await?;
                tx.commit().await?;
                summary.absorb(&split);
            }
        }
        Ok(summary)
    }

    /// Recomputes every episode's status from the files Shoko has.
    pub async fn refresh_status(&self) -> Result<()> {
        let _guard = self.lock.lock().await;
        self.refresh_status_locked().await
    }

    async fn refresh_status_locked(&self) -> Result<()> {
        let mut conn = self.store.pool().acquire().await?;
        let changed = sonoko_store::refresh_episode_status(&mut conn, &today()).await?;
        self.emit(LibraryEvent::StatusRefreshed);
        if !changed.is_empty() {
            self.emit(LibraryEvent::EpisodesChanged(changed));
        }
        Ok(())
    }

    /// Adds an override to a franchise and recomputes it. Answers the override's id.
    pub async fn add_override(&self, franchise_id: i64, aid: Option<i64>, action: OverrideAction) -> Result<i64> {
        let id = {
            let _guard = self.lock.lock().await;
            let Some(_) = self.store.franchise(franchise_id).await? else {
                return Err(LibraryError::Invalid(format!("no franchise {franchise_id}")));
            };
            let entries: HashSet<i64> = self.store.entries(franchise_id).await?.into_iter().map(|entry| entry.aid).collect();
            let action = match action {
                OverrideAction::Title { .. } => action,
                OverrideAction::Pin {} => {
                    let aid = aid.ok_or_else(|| LibraryError::Invalid("pin needs an aid".into()))?;
                    if self.store.anime(aid).await?.is_none() {
                        return Err(LibraryError::Invalid(format!("anime {aid} is not in the mirror")));
                    }
                    action
                }
                OverrideAction::Detach { .. } => {
                    let aid = aid
                        .filter(|aid| entries.contains(aid))
                        .ok_or_else(|| LibraryError::Invalid("detach needs an aid of this franchise".into()))?;
                    // Cut every relation between the anime and the rest of this franchise.
                    let mut cuts = BTreeSet::new();
                    for relation in self.store.relations_of(aid).await? {
                        if entries.contains(&relation.related_aid) {
                            cuts.insert((aid, relation.related_aid));
                        }
                    }
                    for other in &entries {
                        if self.store.relations_of(*other).await?.iter().any(|relation| relation.related_aid == aid) {
                            cuts.insert((*other, aid));
                        }
                    }
                    OverrideAction::Detach { cuts: cuts.into_iter().collect() }
                }
                _ => {
                    if !aid.is_some_and(|aid| entries.contains(&aid)) {
                        return Err(LibraryError::Invalid(format!("{} needs an aid of this franchise", action.name())));
                    }
                    action
                }
            };
            let payload = serde_json::to_string(&action).expect("overrides serialize");
            let mut tx = self.store.begin().await?;
            let id = sonoko_store::insert_override(&mut tx, franchise_id, aid, action.name(), &payload).await?;
            tx.commit().await?;
            id
        };
        self.recompute(franchise_id).await?;
        // A detached anime gets its franchise (if collected) right away.
        let data = EngineData::load(&mut *self.store.pool().acquire().await?).await?;
        let _guard = self.lock.lock().await;
        self.sync_unassigned_locked(&data).await?;
        self.refresh_status_locked().await?;
        Ok(id)
    }

    /// Moves an anime into another franchise and keeps it there, whatever AniDB's relations say (a pin; earlier pins of
    /// it give way). The franchise it leaves is built from its next entry if the anime was its anchor, or removed when
    /// it has no other entry; it is recomputed before the receiving one, so the two never merge.
    pub async fn move_anime(&self, aid: i64, to: i64) -> Result<()> {
        let from = {
            let _guard = self.lock.lock().await;
            if self.store.franchise(to).await?.is_none() {
                return Err(LibraryError::Invalid(format!("no franchise {to}")));
            }
            if self.store.anime(aid).await?.is_none() {
                return Err(LibraryError::Invalid(format!("anime {aid} is not in the mirror")));
            }
            let from = self.store.franchise_of(aid).await?;
            if from == Some(to) {
                return Ok(());
            }
            let mut tx = self.store.begin().await?;
            sonoko_store::delete_pins_of(&mut tx, aid).await?;
            let payload = serde_json::to_string(&OverrideAction::Pin {}).expect("overrides serialize");
            sonoko_store::insert_override(&mut tx, to, Some(aid), "pin", &payload).await?;
            if let Some(from) = from {
                self.leave_locked(&mut tx, from, aid).await?;
            }
            tx.commit().await?;
            from
        };
        if let Some(from) = from {
            if self.store.franchise(from).await?.is_some() {
                self.recompute(from).await?;
            } else {
                self.emit(LibraryEvent::Removed(from));
            }
        }
        self.recompute(to).await?;
        let _guard = self.lock.lock().await;
        self.refresh_status_locked().await
    }

    /// Splits an anime off into a franchise of its own (a detach), re-anchoring the franchise it leaves first if the
    /// anime was its anchor. Nothing to do when it is alone in its franchise already.
    pub async fn split_anime(&self, aid: i64) -> Result<()> {
        let Some(from) = self.store.franchise_of(aid).await? else { return Ok(()) };
        if self.store.entries(from).await?.iter().all(|entry| entry.aid == aid) {
            return Ok(());
        }
        {
            let _guard = self.lock.lock().await;
            let mut tx = self.store.begin().await?;
            sonoko_store::delete_pins_of(&mut tx, aid).await?;
            self.leave_locked(&mut tx, from, aid).await?;
            tx.commit().await?;
        }
        self.add_override(from, Some(aid), OverrideAction::Detach { cuts: Vec::new() }).await?;
        Ok(())
    }

    /// Readies a franchise for losing an anime: built from its next entry if the anime was its anchor, or removed when
    /// the anime was its only entry.
    async fn leave_locked(&self, tx: &mut sonoko_store::SqliteConnection, from: i64, aid: i64) -> Result<()> {
        let Some(franchise) = sonoko_store::franchise_row(tx, from).await? else { return Ok(()) };
        if franchise.anchor_aid != aid {
            return Ok(());
        }
        let next = sonoko_store::entry_rows(tx, from).await?.into_iter().map(|entry| entry.aid).find(|other| *other != aid);
        match next {
            Some(next) => sonoko_store::set_franchise_anchor(tx, from, next).await?,
            None => {
                sonoko_store::delete_franchise(tx, from).await?;
            }
        }
        Ok(())
    }

    /// Removes an override and recomputes its franchise. `false` when there was none.
    pub async fn delete_override(&self, id: i64) -> Result<bool> {
        let franchise_id = {
            let _guard = self.lock.lock().await;
            let mut tx = self.store.begin().await?;
            let franchise_id = sonoko_store::delete_override(&mut tx, id).await?;
            tx.commit().await?;
            franchise_id
        };
        match franchise_id {
            Some(franchise_id) => {
                self.recompute(franchise_id).await?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Edits a franchise; a title change recomputes it.
    pub async fn edit(&self, franchise_id: i64, edit: FranchiseEdit) -> Result<bool> {
        {
            let _guard = self.lock.lock().await;
            if self.store.franchise(franchise_id).await?.is_none() {
                return Ok(false);
            }
            let mut tx = self.store.begin().await?;
            sonoko_store::edit_franchise(&mut tx, franchise_id, &edit).await?;
            tx.commit().await?;
        }
        self.emit(LibraryEvent::Changed(franchise_id));
        if edit.title_override.is_some() {
            self.recompute(franchise_id).await?;
        }
        Ok(true)
    }

    /// Removes a franchise from Sonoko. Files are never touched; collected anime get a franchise again on the next sync.
    pub async fn delete(&self, franchise_id: i64) -> Result<bool> {
        let _guard = self.lock.lock().await;
        let mut tx = self.store.begin().await?;
        let deleted = sonoko_store::delete_franchise(&mut tx, franchise_id).await?;
        tx.commit().await?;
        if deleted {
            self.emit(LibraryEvent::Removed(franchise_id));
        }
        Ok(deleted)
    }

    /// Runs the engine for a target and writes the result, merging with franchises that share anime.
    async fn persist(&self, data: &EngineData, mut target: Target) -> Result<Outcome> {
        let mut merged = Vec::new();
        let mut must_include: Option<i64> = None;
        for _ in 0..4 {
            let mut tx = self.store.begin().await?;
            let overrides = OverrideSet::load(&mut tx).await?;
            let (franchise_id, seed, franchise) = match &target {
                Target::Existing(id) => {
                    let franchise = sonoko_store::franchise_row(&mut tx, *id)
                        .await?
                        .ok_or_else(|| LibraryError::Invalid(format!("no franchise {id}")))?;
                    (Some(*id), franchise.anchor_aid, Some(franchise))
                }
                Target::New { seed, .. } => (None, *seed, None),
            };
            let policy = self.policy_for(franchise.as_ref().and_then(|franchise| franchise.policy_json.as_deref()));
            let mut own = franchise_id.and_then(|id| overrides.by_franchise.get(&id).cloned()).unwrap_or_default();
            if let Some(title) = franchise.as_ref().and_then(|franchise| franchise.title_override.clone()) {
                own.push(Override { id: TITLE_OVERRIDE_ID, aid: None, action: OverrideAction::Title { text: title } });
            }
            let layout = build(data, seed, &policy, &own, &overrides.global_cuts, &overrides.excluded_for(franchise_id));
            if layout.entries.is_empty() {
                // The anchor left the mirror: keep the franchise as it is until it comes back.
                tx.rollback().await?;
                return Ok(Outcome { franchise_id: franchise_id.unwrap_or(0), missing: layout.missing, ..Outcome::default() });
            }

            // Step 10: anime already in other franchises merge them; the oldest franchise survives.
            let owners = sonoko_store::entry_owners(&mut tx).await?;
            let others: BTreeSet<i64> = layout
                .entries
                .iter()
                .filter_map(|entry| owners.get(&entry.aid))
                .copied()
                .filter(|owner| Some(*owner) != franchise_id)
                .collect();
            if let Some(&oldest_other) = others.first()
                && franchise_id.is_none_or(|id| oldest_other < id)
            {
                // This franchise folds into the older one.
                if let Some(id) = franchise_id {
                    sonoko_store::move_overrides(&mut tx, id, oldest_other).await?;
                    sonoko_store::delete_franchise(&mut tx, id).await?;
                    let detail = serde_json::json!({ "mergedInto": oldest_other }).to_string();
                    sonoko_store::add_history(&mut tx, "franchise.restructured", Some(id), &detail).await?;
                    merged.push(id);
                }
                tx.commit().await?;
                must_include = Some(seed);
                target = Target::Existing(oldest_other);
                continue;
            }
            // Nothing changed since the last rebuild (no merges, the same layout, monitoring mode and episodes): write
            // nothing, so the rebuild takes no write lock. A full re-sync of a large library rebuilt every franchise
            // back to back, and the stream of writes starved the job lanes into "database is locked".
            let aids: Vec<i64> = layout.entries.iter().map(|entry| entry.aid).collect();
            let fingerprint = {
                let episodes = sonoko_store::episodes_fingerprint(&mut tx, &aids).await?;
                // The mode the franchise is written with: a new one's from its options.
                let mode = match (&target, &franchise) {
                    (Target::New { options, .. }, _) => options.monitor_new_entries.clone(),
                    (Target::Existing(_), Some(franchise)) => franchise.monitor_new_entries.clone(),
                    (Target::Existing(_), None) => String::new(),
                };
                let text = serde_json::json!({ "layout": &layout, "mode": mode, "episodes": episodes }).to_string();
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&text, &mut hasher);
                format!("{:016x}", std::hash::Hasher::finish(&hasher))
            };
            if let Some(id) = franchise_id
                && others.is_empty()
                && must_include.is_none()
                && sonoko_store::franchise_layout_hash(&mut tx, id).await?.as_deref() == Some(fingerprint.as_str())
            {
                tx.rollback().await?;
                return Ok(Outcome { franchise_id: id, missing: layout.missing, merged, ..Outcome::default() });
            }
            // Only an existing franchise gets here with others: a new one folds into the oldest above.
            if let Some(id) = franchise_id {
                for &other in &others {
                    sonoko_store::move_overrides(&mut tx, other, id).await?;
                    sonoko_store::delete_franchise(&mut tx, other).await?;
                    let detail = serde_json::json!({ "mergedInto": id }).to_string();
                    sonoko_store::add_history(&mut tx, "franchise.restructured", Some(other), &detail).await?;
                    merged.push(other);
                }
            }

            let created = franchise_id.is_none();
            let (id, mode) = match (&target, &franchise) {
                (Target::New { options, .. }, _) => {
                    let id = sonoko_store::insert_franchise(&mut tx, seed, &layout.title, options.monitored, &options.monitor_new_entries)
                        .await?;
                    (id, options.monitor_new_entries.clone())
                }
                (Target::Existing(id), Some(franchise)) => (*id, franchise.monitor_new_entries.clone()),
                (Target::Existing(_), None) => unreachable!("an existing franchise was loaded"),
            };
            sonoko_store::update_franchise_layout(&mut tx, id, &layout.title, layout.needs_review).await?;
            sonoko_store::set_franchise_layout_hash(&mut tx, id, &fingerprint).await?;
            let entries: Vec<NewEntry> = layout
                .entries
                .iter()
                .map(|entry| NewEntry {
                    aid: entry.aid,
                    kind: entry.kind.to_string(),
                    relation_badge: entry.badge.map(|badge| badge.name().to_string()),
                    hidden: entry.hidden,
                    sort_date: entry.sort_date.clone(),
                    approx_date: entry.approx,
                    season_number: entry.season_number,
                    merged_into_aid: entry.merged_into,
                })
                .collect();
            let before: std::collections::HashSet<i64> = if created {
                std::collections::HashSet::new()
            } else {
                sonoko_store::entry_rows(&mut tx, id).await?.into_iter().map(|row| row.aid).collect()
            };
            let joined: Vec<i64> =
                if created { Vec::new() } else { entries.iter().map(|entry| entry.aid).filter(|aid| !before.contains(aid)).collect() };
            let removed = sonoko_store::write_entries(&mut tx, id, &entries, |entry| {
                !entry.hidden
                    && match mode.as_str() {
                        "none" => false,
                        "main_only" => entry.season_number.is_some(),
                        _ => true,
                    }
            })
            .await?;
            let links: Vec<(i64, i64, String)> =
                layout.links.iter().map(|link| (link.aid, link.related_aid, link.relation.name().to_string())).collect();
            sonoko_store::replace_links(&mut tx, id, &links).await?;
            let orphaned: Vec<i64> = layout.orphaned.iter().copied().filter(|id| *id != TITLE_OVERRIDE_ID).collect();
            sonoko_store::flag_orphans(&mut tx, id, &orphaned).await?;
            let absolute: HashMap<i64, i64> = layout.absolute.iter().copied().collect();
            sonoko_store::write_episode_states(&mut tx, id, &absolute).await?;
            // This franchise's episodes only: the whole library's refresh runs once, outside, after a batch.
            let status_changes = sonoko_store::refresh_franchise_status(&mut tx, &today(), id).await?;
            if created {
                let detail = serde_json::json!({ "anchor": seed, "entries": entries.len() }).to_string();
                sonoko_store::add_history(&mut tx, "franchise.added", Some(id), &detail).await?;
            }
            // An anime merged in from outside this franchise's closure is pinned, so it stays.
            if let Some(aid) = must_include.take()
                && !entries.iter().any(|entry| entry.aid == aid)
                && data.anime.contains_key(&aid)
            {
                let payload = serde_json::to_string(&OverrideAction::Pin {}).expect("overrides serialize");
                sonoko_store::insert_override(&mut tx, id, Some(aid), "pin", &payload).await?;
                tx.commit().await?;
                target = Target::Existing(id);
                continue;
            }
            tx.commit().await?;
            for &gone in &merged {
                self.emit(LibraryEvent::Removed(gone));
            }
            self.emit(LibraryEvent::Changed(id));
            if created {
                self.emit(LibraryEvent::Added(id));
            }
            if !merged.is_empty() || !removed.is_empty() {
                self.emit(LibraryEvent::Restructured(id));
            }
            if !joined.is_empty() {
                self.emit(LibraryEvent::EntriesAdded { franchise_id: id, aids: joined });
            }
            if !status_changes.is_empty() {
                self.emit(LibraryEvent::EpisodesChanged(status_changes));
            }
            return Ok(Outcome { franchise_id: id, created: created && merged.is_empty(), missing: layout.missing, merged, removed });
        }
        Err(LibraryError::Invalid("franchise layout did not settle after merges".into()))
    }
}

/// A pause between franchise rebuilds in a batch, so job lanes and scheduled tasks waiting for the write lock get it
/// between two rebuilds instead of timing out behind a stream of them.
async fn breathe() {
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
}

fn merge_summary(into: &mut Summary, from: Summary) {
    into.created.extend(from.created);
    into.updated.extend(from.updated);
    into.merged.extend(from.merged);
    into.missing.extend(from.missing);
}

fn build(
    data: &EngineData,
    seed: i64,
    policy: &Policy,
    overrides: &[Override],
    global_cuts: &[(i64, i64)],
    excluded: &HashSet<i64>,
) -> Layout {
    build_franchise(&Input {
        seed,
        anime: &data.anime,
        relations: &data.relations,
        episodes: &data.episodes,
        policy,
        overrides,
        global_cuts,
        excluded,
    })
}

/// Today's date in UTC, `YYYY-MM-DD`.
pub fn today() -> String {
    let now = time::OffsetDateTime::now_utc();
    format!("{:04}-{:02}-{:02}", now.year(), u8::from(now.month()), now.day())
}
