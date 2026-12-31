//! Shoko group sync (Settings > Shoko > Shoko Groups, off by default): franchises and Shoko's groups kept in step, in
//! the direction the user chooses (`groupSync`):
//!
//! - `franchises`: franchises drive groups. Each franchise's Shoko series go into one top-level group, optionally named
//!   after the franchise: the group it was synced to before, else the group already holding most of its series, as long
//!   as that group holds nothing but the franchise's series; else a new group. Series in no franchise are never moved,
//!   and a group shared with them is never taken over. Shoko removes the groups left empty.
//! - `groups`: groups drive franchises. Each top-level group becomes one franchise: the franchise holding the largest
//!   share of the group's series keeps it, the group's other series are pinned to that franchise, and a group no
//!   franchise is left for splits its first anime into a franchise of its own and pins the rest there.
//! - `hybrid`: franchises place new series, then groups win. A series Sonoko has not placed before goes into its
//!   franchise's group; one the user has moved in Shoko since the last sync takes its franchise along.
//!
//! Shoko keeps a series in exactly one group, but groups nest: the top-level group is the unit. When groups lead
//! (`groups`, `hybrid`), each franchise records its group's details: custom name (also the franchise's title) and
//! description, preferred series, the user's tags, preferred images, and its subgroups with their series and details
//! (see `details`). When franchises lead (`franchises`, `hybrid`), recorded details are written back, so a Shoko
//! installed afresh gets every group as it was. Without recorded details, subgroups are left as they are.
//!
//! Only anime with a series in Shoko take part: entries Shoko does not have yet (an upcoming sequel, say) stay where
//! AniDB's relations put them, so Sonoko keeps searching for them in the right franchise.
//!
//! `GET /api/v3/shoko/groups/preview?mode=` lists what a sync in that direction would change; the `SyncShokoGroups`
//! task (every 6 hours, and the Sync Now button) changes it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sonoko_jobs::{JobError, JobResult, Lane, TaskDef};
use sonoko_shoko::ShokoClient;
use sonoko_shoko::models::{GroupWrite, ShokoGroup, ShokoSeries};
use sonoko_store::GroupMeta;

mod details;

use crate::{ApiError, AppState};

pub const TASK: &str = "SyncShokoGroups";

/// Which way the sync goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    Franchises,
    Groups,
    Hybrid,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Franchises => "franchises",
            Self::Groups => "groups",
            Self::Hybrid => "hybrid",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "off" => Some(Self::Off),
            "franchises" => Some(Self::Franchises),
            "groups" => Some(Self::Groups),
            "hybrid" => Some(Self::Hybrid),
            _ => None,
        }
    }
}

/// When more than this share of the series Sonoko placed are in other groups at once, Shoko most likely regrouped
/// everything (its "recreate all groups"), not the user: hybrid places them again rather than reshaping franchises.
const REGROUPED_SHARE: f64 = 0.5;

struct Settings {
    mode: Mode,
    name_groups: bool,
}

async fn settings(state: &AppState) -> Result<Settings, ApiError> {
    let section = crate::app::read_section(state, "groups").await?;
    Ok(Settings {
        mode: Mode::parse(section["groupSync"].as_str().unwrap_or("off")).unwrap_or(Mode::Off),
        name_groups: section["nameGroupsAfterFranchises"].as_bool().unwrap_or(true),
    })
}

/// A change to Shoko's groups.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupChange {
    pub franchise_id: i64,
    pub franchise: String,
    /// `create`, or `update` an existing group.
    pub action: &'static str,
    pub group_id: Option<i64>,
    pub group_name: Option<String>,
    /// The name it gets (none: Shoko's automatic name, or unchanged).
    pub new_name: Option<String>,
    /// The series moved into it, by Shoko series ID, with their names and the groups they leave.
    pub series: Vec<i64>,
    pub series_names: Vec<String>,
    pub from_groups: Vec<String>,
    pub main_series: Option<i64>,
}

/// Where a franchise change puts an anime.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Destination {
    /// Into an existing franchise.
    Franchise { franchise_id: i64, franchise: String },
    /// Into a franchise of its own.
    Own,
    /// Into the franchise `leader` is split into just before.
    With { leader: i64, leader_name: String },
}

/// A change to Sonoko's franchises, because of Shoko's groups.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FranchiseChange {
    pub aid: i64,
    pub anime: String,
    pub from_franchise_id: i64,
    pub from_franchise: String,
    pub to: Destination,
    /// The Shoko group it is in.
    pub group: String,
}

/// Shoko's series and groups, and Sonoko's franchises, as they are now.
struct Snapshot {
    series: Vec<ShokoSeries>,
    groups: HashMap<i64, ShokoGroup>,
    /// Shoko series by AniDB anime.
    by_aid: HashMap<i64, ShokoSeries>,
    /// Each Shoko series' top-level group.
    group_of: HashMap<i64, i64>,
    /// Each Shoko series' own group (a subgroup, or the top-level group), and its AniDB anime.
    direct_group_of: HashMap<i64, i64>,
    aid_of: HashMap<i64, i64>,
    /// Each group's subgroups, in ID order.
    children: BTreeMap<i64, Vec<i64>>,
    /// Each franchise's anime, and each anime's franchise.
    entries: BTreeMap<i64, Vec<i64>>,
    franchise_of: HashMap<i64, i64>,
    franchises: Vec<sonoko_store::FranchiseRow>,
}

impl Snapshot {
    async fn read(state: &AppState, shoko: &ShokoClient) -> Result<Self, ApiError> {
        let series = all_series(shoko).await?;
        let groups: HashMap<i64, ShokoGroup> = all_groups(shoko).await?.into_iter().map(|group| (group.ids.id, group)).collect();
        let by_aid: HashMap<i64, ShokoSeries> =
            series.iter().filter(|series| series.ids.anidb > 0).map(|series| (series.ids.anidb, series.clone())).collect();
        let group_of: HashMap<i64, i64> = series.iter().map(|series| (series.ids.id, series.ids.top_level_group)).collect();
        let direct_group_of: HashMap<i64, i64> = series
            .iter()
            .map(|series| (series.ids.id, if series.ids.parent_group > 0 { series.ids.parent_group } else { series.ids.top_level_group }))
            .collect();
        let aid_of: HashMap<i64, i64> = by_aid.iter().map(|(aid, series)| (series.ids.id, *aid)).collect();
        let mut children: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        for group in groups.values() {
            if let Some(parent) = group.ids.parent_group.filter(|parent| *parent > 0 && *parent != group.ids.id) {
                children.entry(parent).or_default().push(group.ids.id);
            }
        }
        for list in children.values_mut() {
            list.sort_unstable();
        }
        let mut entries: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        let mut franchise_of = HashMap::new();
        for entry in state.store.all_entries().await? {
            entries.entry(entry.franchise_id).or_default().push(entry.aid);
            franchise_of.insert(entry.aid, entry.franchise_id);
        }
        let franchises = state.store.franchises().await?;
        Ok(Self { series, groups, by_aid, group_of, direct_group_of, aid_of, children, entries, franchise_of, franchises })
    }

    fn title(&self, franchise_id: i64) -> String {
        self.franchises
            .iter()
            .find(|franchise| franchise.id == franchise_id)
            .map(|franchise| franchise.title_override.clone().unwrap_or_else(|| franchise.title.clone()))
            .unwrap_or_else(|| format!("#{franchise_id}"))
    }

    fn group_name(&self, group: i64) -> String {
        self.groups.get(&group).map(|group| group.name.clone()).unwrap_or_else(|| format!("#{group}"))
    }

    /// Each franchise anime's Shoko series and its top-level group, for anime Shoko has.
    fn placements(&self) -> HashMap<i64, (i64, i64)> {
        self.franchise_of
            .keys()
            .filter_map(|aid| {
                let series = self.by_aid.get(aid)?.ids.id;
                Some((*aid, (series, *self.group_of.get(&series)?)))
            })
            .collect()
    }

    /// A franchise's Shoko series.
    fn series_of(&self, franchise_id: i64) -> Vec<i64> {
        self.entries.get(&franchise_id).into_iter().flatten().filter_map(|aid| self.by_aid.get(aid).map(|series| series.ids.id)).collect()
    }

    /// The top-level group holding most of a franchise's series (the one it was synced to, on a tie).
    fn franchise_group(&self, franchise_id: i64, links: &HashMap<i64, i64>) -> Option<i64> {
        let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
        for id in self.series_of(franchise_id) {
            if let Some(group) = self.group_of.get(&id).filter(|group| self.groups.contains_key(group)) {
                *counts.entry(*group).or_default() += 1;
            }
        }
        let linked = links.get(&franchise_id).copied();
        counts.into_iter().max_by_key(|(group, count)| (*count, Some(*group) == linked, -group)).map(|(group, _)| group)
    }
}

async fn all_series(shoko: &ShokoClient) -> Result<Vec<ShokoSeries>, ApiError> {
    let mut out = Vec::new();
    for page in 1..=500 {
        let answer = shoko.series_page(page, 100).await.map_err(shoko_error)?;
        let count = answer.list.len();
        out.extend(answer.list);
        if count < 100 || out.len() as i64 >= answer.total {
            break;
        }
    }
    Ok(out)
}

async fn all_groups(shoko: &ShokoClient) -> Result<Vec<ShokoGroup>, ApiError> {
    let mut out = Vec::new();
    for page in 1..=500 {
        let answer = shoko.groups_page(page, 100).await.map_err(shoko_error)?;
        let count = answer.list.len();
        out.extend(answer.list);
        if count < 100 || out.len() as i64 >= answer.total {
            break;
        }
    }
    Ok(out)
}

fn shoko_error(error: sonoko_shoko::ShokoError) -> ApiError {
    ApiError::bad_request(format!("Shoko: {error}"))
}

// ── Franchises drive groups ─────────────────────────────────────────────────

/// The group changes that put each franchise's series in one group. Only series `movable` answers yes for are moved.
fn push_plan(
    snapshot: &Snapshot,
    links: &HashMap<i64, i64>,
    metas: &HashMap<i64, GroupMeta>,
    name_groups: bool,
    movable: &dyn Fn(i64) -> bool,
) -> (Vec<GroupChange>, Vec<(i64, i64)>) {
    let names: HashMap<i64, String> = snapshot.series.iter().map(|series| (series.ids.id, series.name.clone())).collect();
    let mut group_of = snapshot.group_of.clone();
    let groups = &snapshot.groups;
    let mut changes = Vec::new();
    let mut in_step = Vec::new();
    let mut next_new = -1;
    for franchise in &snapshot.franchises {
        let ours: Vec<i64> = snapshot
            .entries
            .get(&franchise.id)
            .into_iter()
            .flatten()
            .filter_map(|aid| snapshot.by_aid.get(aid).map(|series| series.ids.id))
            .collect();
        if ours.is_empty() {
            continue;
        }
        let our_set: HashSet<i64> = ours.iter().copied().collect();
        let title = snapshot.title(franchise.id);
        let meta = metas.get(&franchise.id);
        // Recorded details (from Shoko's group) name the group and pick its series; else the franchise does, if asked.
        let name = meta
            .and_then(|meta| franchise.title_override.clone().or_else(|| meta.name.clone()))
            .or_else(|| name_groups.then(|| title.clone()));
        let main = match meta {
            Some(meta) => meta.preferred_aid.and_then(|aid| snapshot.by_aid.get(&aid)).map(|series| series.ids.id),
            None => snapshot.by_aid.get(&franchise.anchor_aid).map(|series| series.ids.id),
        }
        .filter(|id| our_set.contains(id));
        // A group can be this franchise's only if every series in it is the franchise's.
        let pure = |group: i64, group_of: &HashMap<i64, i64>| group_of.iter().all(|(series, of)| *of != group || our_set.contains(series));
        let linked = links.get(&franchise.id).copied().filter(|group| groups.contains_key(group) && pure(*group, &group_of));
        let target = linked.or_else(|| {
            let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
            for id in &ours {
                if let Some(group) = group_of.get(id).filter(|group| groups.contains_key(group)) {
                    *counts.entry(*group).or_default() += 1;
                }
            }
            counts
                .into_iter()
                .filter(|(group, _)| pure(*group, &group_of))
                .max_by_key(|(group, count)| (*count, -group))
                .map(|(group, _)| group)
        });
        let moving: Vec<i64> = ours.iter().copied().filter(|id| Some(group_of[id]) != target && movable(*id)).collect();
        let from_groups: Vec<String> = moving
            .iter()
            .filter_map(|id| groups.get(&group_of[id]).map(|group| group.name.clone()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .take(10)
            .collect();
        let series_names: Vec<String> = moving.iter().filter_map(|id| names.get(id).cloned()).collect();
        match target {
            Some(group_id) => {
                let group = &groups[&group_id];
                let rename = name.as_deref().is_some_and(|name| !group.has_custom_name || group.name != name);
                let main_change = main.is_some_and(|main| main != group.ids.main_series);
                if moving.is_empty() && !rename && !main_change {
                    in_step.push((franchise.id, group_id));
                    continue;
                }
                for id in &moving {
                    group_of.insert(*id, group_id);
                }
                changes.push(GroupChange {
                    franchise_id: franchise.id,
                    franchise: title,
                    action: "update",
                    group_id: Some(group_id),
                    group_name: Some(group.name.clone()),
                    new_name: if rename { name } else { None },
                    series: moving,
                    series_names,
                    from_groups,
                    main_series: if main_change { main } else { None },
                });
            }
            None if moving.is_empty() => {}
            None => {
                for id in &moving {
                    group_of.insert(*id, next_new);
                }
                next_new -= 1;
                changes.push(GroupChange {
                    franchise_id: franchise.id,
                    franchise: title,
                    action: "create",
                    group_id: None,
                    group_name: None,
                    new_name: name,
                    series: moving,
                    series_names,
                    from_groups,
                    main_series: main,
                });
            }
        }
    }
    (changes, in_step)
}

// ── Groups drive franchises ─────────────────────────────────────────────────

/// The franchise changes that make each top-level group one franchise. With `only`, just those anime move (the rest
/// of each group decides where they go).
fn pull_plan(snapshot: &Snapshot, only: Option<&HashSet<i64>>) -> Vec<FranchiseChange> {
    // Each group's franchise anime that Shoko has.
    let mut members: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for aid in snapshot.franchise_of.keys() {
        if let Some(group) = snapshot.by_aid.get(aid).and_then(|series| snapshot.group_of.get(&series.ids.id)) {
            members.entry(*group).or_default().push(*aid);
        }
    }
    for aids in members.values_mut() {
        aids.sort_unstable();
    }
    let mut totals: HashMap<i64, usize> = HashMap::new();
    for aids in members.values() {
        for aid in aids {
            *totals.entry(snapshot.franchise_of[aid]).or_default() += 1;
        }
    }
    let moving = |aid: &i64| only.is_none_or(|only| only.contains(aid));
    // Pair groups with franchises: most series first, then the franchise with the largest share of its series there.
    // With `only`, the anime that stay decide.
    let mut candidates: Vec<(usize, f64, i64, i64)> = Vec::new();
    for (group, aids) in &members {
        let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
        for aid in aids.iter().filter(|aid| only.is_none() || !moving(aid)) {
            *counts.entry(snapshot.franchise_of[aid]).or_default() += 1;
        }
        for (franchise, count) in counts {
            candidates.push((count, count as f64 / totals[&franchise] as f64, *group, franchise));
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3)));
    let mut franchise_for: HashMap<i64, i64> = HashMap::new();
    let mut taken: HashSet<i64> = HashSet::new();
    for (_, _, group, franchise) in candidates {
        if !franchise_for.contains_key(&group) && !taken.contains(&franchise) {
            franchise_for.insert(group, franchise);
            taken.insert(franchise);
        }
    }
    let name = |aid: i64| snapshot.by_aid.get(&aid).map(|series| series.name.clone()).unwrap_or_else(|| format!("a{aid}"));
    let mut changes = Vec::new();
    for (group, aids) in &members {
        let group_name = snapshot.group_name(*group);
        let change = |aid: i64, to: Destination| FranchiseChange {
            aid,
            anime: name(aid),
            from_franchise_id: snapshot.franchise_of[&aid],
            from_franchise: snapshot.title(snapshot.franchise_of[&aid]),
            to,
            group: group_name.clone(),
        };
        match franchise_for.get(group) {
            Some(target) => {
                for aid in aids.iter().filter(|aid| moving(aid) && snapshot.franchise_of[aid] != *target) {
                    changes.push(change(*aid, Destination::Franchise { franchise_id: *target, franchise: snapshot.title(*target) }));
                }
            }
            None => {
                // No franchise is left for this group: its first anime moving splits off, the others join it.
                let movers: Vec<i64> = aids.iter().copied().filter(|aid| moving(aid)).collect();
                let Some(leader) = movers.first().copied() else { continue };
                let leader_alone = snapshot
                    .entries
                    .get(&snapshot.franchise_of[&leader])
                    .is_some_and(|entries| entries.iter().all(|aid| *aid == leader || !snapshot.by_aid.contains_key(aid)));
                if !leader_alone {
                    changes.push(change(leader, Destination::Own));
                }
                for aid in movers.iter().skip(1) {
                    changes.push(change(*aid, Destination::With { leader, leader_name: name(leader) }));
                }
            }
        }
    }
    changes
}

/// Applies franchise changes through the library: a move into the receiving franchise (a pin; the franchise left is
/// re-anchored if needed, so the two never merge), or a split into a franchise of its own.
async fn apply_pull(state: &AppState, changes: &[FranchiseChange]) -> (usize, Vec<String>) {
    let mut done = 0;
    let mut failures = Vec::new();
    for change in changes {
        let result = match &change.to {
            Destination::Franchise { franchise_id, .. } => {
                state.library.move_anime(change.aid, *franchise_id).await.map_err(|error| error.to_string())
            }
            Destination::Own => state.library.split_anime(change.aid).await.map_err(|error| error.to_string()),
            Destination::With { leader, .. } => match state.store.franchise_of(*leader).await {
                Ok(Some(franchise_id)) => state.library.move_anime(change.aid, franchise_id).await.map_err(|error| error.to_string()),
                Ok(None) => Err(format!("{} has no franchise", change.to.leader_name())),
                Err(error) => Err(error.to_string()),
            },
        };
        match result {
            Ok(()) => done += 1,
            Err(error) => failures.push(format!("{}: {error}", change.anime)),
        }
    }
    (done, failures)
}

impl Destination {
    fn leader_name(&self) -> &str {
        match self {
            Destination::With { leader_name, .. } => leader_name,
            _ => "",
        }
    }
}

// ── Hybrid ──────────────────────────────────────────────────────────────────

/// The anime the user moved in Shoko since the last sync, and whether so many moved that Shoko regrouped instead.
fn moved_in_shoko(snapshot: &Snapshot, placed: &HashMap<i64, (i64, i64)>) -> (HashSet<i64>, bool) {
    let now = snapshot.placements();
    // The same series as last time (another Shoko numbers them anew: nothing there was moved by the user).
    let known: Vec<(i64, i64)> = placed
        .iter()
        .filter(|(aid, (series, _))| now.get(aid).is_some_and(|(now_series, _)| now_series == series))
        .map(|(aid, (_, group))| (*aid, *group))
        .collect();
    let moved: HashSet<i64> = known.iter().filter(|(aid, group)| now[aid].1 != *group).map(|(aid, _)| *aid).collect();
    let regrouped = known.len() >= 4 && moved.len() as f64 > known.len() as f64 * REGROUPED_SHARE;
    (moved, regrouped)
}

/// The saved direction, as the settings have it.
pub(crate) async fn direction(state: &AppState) -> Result<&'static str, ApiError> {
    Ok(settings(state).await?.mode.name())
}

// ── Preview and sync ────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub struct PreviewQuery {
    pub mode: Option<String>,
}

/// `GET /api/v3/shoko/groups/preview?mode=`: what a sync in that direction (else the saved one) would change now.
pub async fn preview(State(state): State<AppState>, Query(query): Query<PreviewQuery>) -> Result<Json<Value>, ApiError> {
    let shoko = state.shoko.client().ok_or_else(|| ApiError::bad_request("Shoko is not connected"))?;
    let saved = settings(&state).await?;
    let mode = match query.mode.as_deref() {
        Some(text) => Mode::parse(text).ok_or_else(|| ApiError::bad_request("mode is off, franchises, groups or hybrid"))?,
        None => saved.mode,
    };
    let snapshot = Snapshot::read(&state, &shoko).await?;
    let links = state.store.shoko_group_links().await?;
    let metas = state.store.all_group_meta().await?;
    let (group_changes, franchise_changes, regrouped) = match mode {
        Mode::Off => (Vec::new(), Vec::new(), false),
        Mode::Franchises => (push_plan(&snapshot, &links, &metas, saved.name_groups, &|_| true).0, Vec::new(), false),
        Mode::Groups => (Vec::new(), pull_plan(&snapshot, None), false),
        Mode::Hybrid => {
            let placed = state.store.shoko_series_placements().await?;
            let (moved, regrouped) = moved_in_shoko(&snapshot, &placed);
            let pull = if regrouped || moved.is_empty() { Vec::new() } else { pull_plan(&snapshot, Some(&moved)) };
            let placed_series: HashSet<i64> = placed
                .keys()
                .filter(|aid| !regrouped || !moved.contains(aid))
                .filter_map(|aid| snapshot.by_aid.get(aid).map(|series| series.ids.id))
                .collect();
            let push = push_plan(&snapshot, &links, &metas, saved.name_groups, &|id| !placed_series.contains(&id)).0;
            (push, pull, regrouped)
        }
    };
    // Recorded details Sonoko would write to groups that exist now (a group created by the sync gets them right after).
    let detail_changes = match mode {
        Mode::Franchises | Mode::Hybrid if franchise_changes.is_empty() => {
            details::plan(&shoko, &snapshot, &metas, &links).await?.into_iter().map(|step| step.preview()).collect()
        }
        _ => Vec::new(),
    };
    let moved: usize = group_changes.iter().map(|change| change.series.len()).sum();
    Ok(Json(json!({
        "groupChanges": group_changes,
        "franchiseChanges": franchise_changes,
        "detailChanges": detail_changes,
        "seriesMoved": moved,
        "groupsCreated": group_changes.iter().filter(|change| change.action == "create").count(),
        "regrouped": regrouped,
    })))
}

async fn apply_push(
    state: &AppState,
    shoko: &ShokoClient,
    changes: &[GroupChange],
    in_step: &[(i64, i64)],
) -> (usize, usize, usize, Vec<String>) {
    for (franchise_id, group_id) in in_step {
        let _ = state.store.set_shoko_group_link(*franchise_id, *group_id).await;
    }
    let (mut created, mut updated, mut moved) = (0, 0, 0);
    let mut failures = Vec::new();
    for change in changes {
        let write = GroupWrite {
            series: change.series.clone(),
            name: change.new_name.clone(),
            preferred_series: change.main_series,
            ..GroupWrite::default()
        };
        let done = match change.group_id {
            None => shoko.create_group(&write).await,
            Some(group) => shoko.update_group(group, &write).await,
        };
        match done {
            Ok(group) => {
                if change.group_id.is_none() {
                    created += 1;
                } else {
                    updated += 1;
                }
                moved += change.series.len();
                let _ = state.store.set_shoko_group_link(change.franchise_id, group.ids.id).await;
            }
            Err(error) => failures.push(format!("{}: {error}", change.franchise)),
        }
    }
    (created, updated, moved, failures)
}

/// One sync in the saved direction. A change refused is reported and skipped.
async fn sync(state: &AppState) -> JobResult {
    let fail = |error: ApiError| JobError::Fail(error.message());
    let section = settings(state).await.map_err(fail)?;
    if section.mode == Mode::Off {
        return Ok("Shoko group sync is off (Settings > Shoko > Shoko Groups)".into());
    }
    let shoko = state.shoko.client().ok_or_else(|| JobError::Retry("Shoko is not connected".into()))?;
    let retry = |error: ApiError| JobError::Retry(error.message());
    let snapshot = Snapshot::read(state, &shoko).await.map_err(retry)?;
    let links = state.store.shoko_group_links().await.map_err(|error| JobError::Fail(error.to_string()))?;
    let metas = state.store.all_group_meta().await.map_err(|error| JobError::Fail(error.to_string()))?;
    let mut parts = Vec::new();
    let mut failures = Vec::new();
    let mut changed_anything = false;
    match section.mode {
        Mode::Off => {}
        Mode::Franchises => {
            let (changes, in_step) = push_plan(&snapshot, &links, &metas, section.name_groups, &|_| true);
            let (created, updated, moved, refused) = apply_push(state, &shoko, &changes, &in_step).await;
            changed_anything |= created + updated > 0;
            parts.push(format!("{created} group(s) created, {updated} updated, {moved} series moved"));
            failures.extend(refused);
            changed_anything |= write_details(state, &shoko, &metas, &mut parts, &mut failures).await.map_err(retry)?;
        }
        Mode::Groups => {
            let changes = pull_plan(&snapshot, None);
            let (done, refused) = apply_pull(state, &changes).await;
            changed_anything |= done > 0;
            parts.push(format!("{done} anime moved between franchises to match Shoko's groups"));
            failures.extend(refused);
            let snapshot = Snapshot::read(state, &shoko).await.map_err(retry)?;
            let links = state.store.shoko_group_links().await.map_err(|error| JobError::Fail(error.to_string()))?;
            let recorded = details::record(state, &shoko, &snapshot, &links).await.map_err(retry)?;
            parts.push(format!("details of {recorded} group(s) recorded"));
        }
        Mode::Hybrid => {
            let placed = state.store.shoko_series_placements().await.map_err(|error| JobError::Fail(error.to_string()))?;
            let (moved, regrouped) = moved_in_shoko(&snapshot, &placed);
            if regrouped {
                parts.push(format!("{} series changed groups at once: taken as Shoko regrouping, so they are placed again", moved.len()));
            } else if !moved.is_empty() {
                let changes = pull_plan(&snapshot, Some(&moved));
                let (done, refused) = apply_pull(state, &changes).await;
                changed_anything |= done > 0;
                parts.push(format!("{done} anime followed their series to another group"));
                failures.extend(refused);
            }
            // Groups win: record their details as they are now, then place what Sonoko has not placed yet.
            let snapshot = Snapshot::read(state, &shoko).await.map_err(retry)?;
            if !regrouped {
                let recorded = details::record(state, &shoko, &snapshot, &links).await.map_err(retry)?;
                if recorded > 0 {
                    parts.push(format!("details of {recorded} group(s) recorded"));
                }
            }
            let metas = state.store.all_group_meta().await.map_err(|error| JobError::Fail(error.to_string()))?;
            let placed_series: HashSet<i64> = placed
                .keys()
                .filter(|aid| !regrouped || !moved.contains(aid))
                .filter_map(|aid| snapshot.by_aid.get(aid).map(|series| series.ids.id))
                .collect();
            let (changes, in_step) = push_plan(&snapshot, &links, &metas, section.name_groups, &|id| !placed_series.contains(&id));
            let (created, updated, count, refused) = apply_push(state, &shoko, &changes, &in_step).await;
            changed_anything |= created + updated > 0;
            parts.push(format!("{created} group(s) created, {updated} updated, {count} new series placed"));
            failures.extend(refused);
            changed_anything |= write_details(state, &shoko, &metas, &mut parts, &mut failures).await.map_err(retry)?;
            // Remember where everything is now, to tell the user's moves from Sonoko's next time.
            let after = Snapshot::read(state, &shoko).await.map_err(retry)?;
            state.store.set_shoko_series_placements(&after.placements()).await.map_err(|error| JobError::Fail(error.to_string()))?;
        }
    }
    let mut message = parts.join("; ");
    if !failures.is_empty() {
        message.push_str(&format!(". Refused: {}", failures.join("; ")));
        if !changed_anything {
            return Err(JobError::Fail(message));
        }
    }
    Ok(message)
}

/// Writes recorded group details to Shoko's groups as they are after the series were placed.
async fn write_details(
    state: &AppState,
    shoko: &ShokoClient,
    metas: &HashMap<i64, GroupMeta>,
    parts: &mut Vec<String>,
    failures: &mut Vec<String>,
) -> Result<bool, ApiError> {
    if metas.is_empty() {
        return Ok(false);
    }
    let snapshot = Snapshot::read(state, shoko).await?;
    let links = state.store.shoko_group_links().await?;
    let steps = details::plan(shoko, &snapshot, metas, &links).await?;
    let outcome = details::apply(shoko, &steps).await;
    if outcome.done > 0 {
        parts.push(format!("{} group detail(s) written", outcome.done));
    }
    if outcome.waiting > 0 {
        parts.push(format!("{} image(s) wait for Shoko to have them", outcome.waiting));
    }
    failures.extend(outcome.failures);
    Ok(outcome.done > 0)
}

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(TASK, Lane::Shoko, move |_| {
        let state = job_state.clone();
        async move { sync(&state).await }
    });
}

pub fn task() -> TaskDef {
    TaskDef {
        name: TASK.into(),
        title: "Sync Shoko Groups".into(),
        interval: Duration::from_secs(6 * 60 * 60),
        first_run: sonoko_jobs::FirstRun::After(Duration::from_secs(300)),
        enabled: true,
    }
}
