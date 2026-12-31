//! `build_franchise`: the design bible's grouping algorithm, steps 1–9.
//! Identity reconciliation and diffing (steps 10–11) need the database and live in `sonoko-library`.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, VecDeque};

use serde::Serialize;

use crate::model::*;

/// Everything one run of the engine reads.
pub struct Input<'a> {
    /// The anime the franchise grows from (its anchor).
    pub seed: i64,
    /// Every cached anime the engine may use, by aid.
    pub anime: &'a HashMap<i64, AnimeFacts>,
    /// Relation rows; one-sided rows are fine.
    pub relations: &'a [RelationEdge],
    /// Episodes of anime in scope (others are ignored), for absolute numbering.
    pub episodes: &'a [EpisodeFacts],
    pub policy: &'a Policy,
    /// This franchise's overrides; applied in `id` order.
    pub overrides: &'a [Override],
    /// Edges cut by any franchise's detach or cut-edge overrides.
    pub global_cuts: &'a [(i64, i64)],
    /// Anime pinned to other franchises: never part of this one.
    pub excluded: &'a HashSet<i64>,
}

/// Why an entry outside the main line joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Badge {
    SideStory,
    Summary,
    AltVersion,
}

impl Badge {
    pub fn name(self) -> &'static str {
        match self {
            Badge::SideStory => "side_story",
            Badge::Summary => "summary",
            Badge::AltVersion => "alt_version",
        }
    }
}

/// One block of the franchise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EntryLayout {
    pub aid: i64,
    /// tv | web | ova | tv_special | movie | music_video | other
    pub kind: &'static str,
    pub badge: Option<Badge>,
    /// The start date as stored (partial dates allowed); `None` when not announced.
    pub sort_date: Option<String>,
    /// The start date is missing its day (shown as "approx.").
    pub approx: bool,
    /// 1..N in display order (oldest first).
    pub sort_order: i64,
    /// Main-line index, for absolute numbering and season-tagged searches.
    pub season_number: Option<i64>,
    pub merged_into: Option<i64>,
    pub hidden: bool,
}

/// The computed franchise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Layout {
    pub title: String,
    /// In display order, oldest first.
    pub entries: Vec<EntryLayout>,
    /// `(eid, absolute number)` for regular episodes on the main line.
    pub absolute: Vec<(i64, i64)>,
    /// Related anime that would join but Shoko has not cached: ask Shoko for them.
    pub missing: Vec<i64>,
    /// Relations from an entry to anime outside the franchise, for cross-links.
    pub links: Vec<RelationEdge>,
    /// The franchise hit `max_entries`.
    pub needs_review: bool,
    /// Overrides pointing at anime no longer in scope (kept, but flagged).
    pub orphaned: Vec<i64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Chain,
    Up,
    Down,
    Loose,
}

fn class(relation: Relation, policy: &Policy) -> Class {
    match relation {
        Relation::Sequel | Relation::Prequel => Class::Chain,
        Relation::ParentStory | Relation::FullStory => Class::Up,
        Relation::SideStory | Relation::Summary => Class::Down,
        Relation::AlternativeVersion if policy.join_alt_version => Class::Down,
        _ => Class::Loose,
    }
}

/// The sort key of a dated entry: earliest possible start, kind rank, aid.
type DateKey = ((u16, u8, u8), usize, i64);

pub(crate) type Adjacency = BTreeMap<i64, BTreeSet<(i64, Relation)>>;

pub(crate) struct Engine<'a> {
    pub(crate) input: &'a Input<'a>,
    pub(crate) adjacency: Adjacency,
    pub(crate) excluded: HashSet<i64>,
}

impl Engine<'_> {
    fn facts(&self, aid: i64) -> Option<&AnimeFacts> {
        self.input.anime.get(&aid)
    }

    /// Cached, and allowed in this franchise.
    pub(crate) fn usable(&self, aid: i64) -> bool {
        self.facts(aid).is_some() && !self.excluded.contains(&aid)
    }

    pub(crate) fn neighbours(&self, aid: i64) -> impl Iterator<Item = (i64, Relation)> + '_ {
        self.adjacency.get(&aid).into_iter().flatten().copied()
    }

    fn class(&self, relation: Relation) -> Class {
        class(relation, self.input.policy)
    }

    /// Whether the relation makes two anime one franchise.
    pub(crate) fn joins(&self, relation: Relation) -> bool {
        self.class(relation) != Class::Loose
    }

    fn rank(&self, aid: i64) -> usize {
        self.facts(aid).map(|facts| self.input.policy.rank(facts.kind)).unwrap_or(usize::MAX)
    }

    fn date_key(&self, aid: i64) -> Option<DateKey> {
        let facts = self.facts(aid)?;
        Some((facts.start?.earliest(), self.rank(aid), aid))
    }

    fn eligible(&self, aid: i64) -> bool {
        let Some(facts) = self.facts(aid) else { return false };
        let policy = self.input.policy;
        policy.main_line_types.contains(&facts.kind)
            && (facts.kind != AnimeKind::Ova || facts.eps_regular.unwrap_or(0) >= policy.ova_min_eps)
    }

    /// Closure over chain and upward edges.
    fn climb(&self, start: impl IntoIterator<Item = i64>) -> BTreeSet<i64> {
        let mut seen: BTreeSet<i64> = start.into_iter().collect();
        let mut queue: VecDeque<i64> = seen.iter().copied().collect();
        while let Some(aid) = queue.pop_front() {
            for (next, relation) in self.neighbours(aid) {
                if matches!(self.class(relation), Class::Chain | Class::Up) && self.usable(next) && seen.insert(next) {
                    queue.push_back(next);
                }
            }
        }
        seen
    }

    /// Everything a franchise around `seed` takes in, and what it would once Shoko has it. Climbs from the seed to the
    /// main works (anime with no parent), so the layout does not depend on which entry seeded it; then walks out from
    /// them, side edges costing one hop each.
    pub(crate) fn closure(&self, seed: i64) -> (BTreeSet<i64>, BTreeSet<i64>) {
        let reach = self.climb([seed]);
        let tops: Vec<i64> = reach
            .iter()
            .copied()
            .filter(|&aid| !self.neighbours(aid).any(|(next, relation)| self.class(relation) == Class::Up && self.usable(next)))
            .collect();
        let core = if tops.is_empty() { reach } else { self.climb(tops) };

        let depth = self.input.policy.side_story_depth;
        let mut cost: BTreeMap<i64, u32> = core.iter().map(|&aid| (aid, 0)).collect();
        let mut queue: VecDeque<i64> = core.iter().copied().collect();
        let mut missing: BTreeSet<i64> = BTreeSet::new();
        while let Some(aid) = queue.pop_front() {
            let here = cost[&aid];
            for (next, relation) in self.neighbours(aid) {
                let step = match self.class(relation) {
                    Class::Loose => continue,
                    Class::Chain => 0,
                    Class::Up if here == 0 => 0,
                    Class::Up | Class::Down => 1,
                };
                let there = here + step;
                if there > depth || self.excluded.contains(&next) {
                    continue;
                }
                if self.facts(next).is_none() {
                    missing.insert(next);
                    continue;
                }
                if cost.get(&next).is_none_or(|&known| there < known) {
                    cost.insert(next, there);
                    if step == 0 {
                        queue.push_front(next);
                    } else {
                        queue.push_back(next);
                    }
                }
            }
        }
        (cost.into_keys().collect(), missing)
    }
}

/// Every anime's relations from both sides (AniDB's can be one-sided), without the cut ones.
pub(crate) fn adjacency(relations: &[RelationEdge], cuts: &HashSet<(i64, i64)>) -> Adjacency {
    let mut adjacency = Adjacency::new();
    for edge in relations {
        if edge.aid == edge.related_aid || cuts.contains(&(edge.aid.min(edge.related_aid), edge.aid.max(edge.related_aid))) {
            continue;
        }
        adjacency.entry(edge.aid).or_default().insert((edge.related_aid, edge.relation));
        adjacency.entry(edge.related_aid).or_default().insert((edge.aid, edge.relation.reverse()));
    }
    adjacency
}

/// Builds the franchise layout around `input.seed`.
pub fn build_franchise(input: &Input<'_>) -> Layout {
    let policy = input.policy;
    let mut overrides: Vec<&Override> = input.overrides.iter().collect();
    overrides.sort_by_key(|item| item.id);

    // Cuts (global and this franchise's), detached and pinned anime.
    let mut cuts: HashSet<(i64, i64)> = HashSet::new();
    let mut add_cut = |a: i64, b: i64| {
        cuts.insert((a.min(b), a.max(b)));
    };
    for &(a, b) in input.global_cuts {
        add_cut(a, b);
    }
    let mut excluded = input.excluded.clone();
    let mut pinned = Vec::new();
    for item in &overrides {
        for (a, b) in item.action.global_cuts(item.aid) {
            add_cut(a, b);
        }
        match (&item.action, item.aid) {
            (OverrideAction::Detach { .. }, Some(aid)) if aid != input.seed => {
                excluded.insert(aid);
            }
            (OverrideAction::Pin {}, Some(aid)) => pinned.push(aid),
            _ => {}
        }
    }
    for aid in &pinned {
        excluded.remove(aid);
    }

    let adjacency = adjacency(input.relations, &cuts);
    let engine = Engine { input, adjacency, excluded };

    let Some(seed_facts) = engine.facts(input.seed) else {
        return Layout {
            title: String::new(),
            entries: Vec::new(),
            absolute: Vec::new(),
            missing: vec![input.seed],
            links: Vec::new(),
            needs_review: false,
            orphaned: Vec::new(),
        };
    };

    // 1. Closure.
    let (mut scope, mut missing) = engine.closure(input.seed);
    scope.insert(input.seed);
    for &aid in &pinned {
        if engine.facts(aid).is_some() {
            scope.insert(aid);
        }
    }

    // 2. Guard rail: keep the max_entries nearest the seed.
    let mut needs_review = false;
    if scope.len() > policy.max_entries {
        needs_review = true;
        let hops = hops_from(&engine, input.seed, &scope);
        let mut ranked: Vec<i64> = scope.iter().copied().collect();
        ranked.sort_by_key(|aid| (hops.get(aid).copied().unwrap_or(usize::MAX), *aid));
        ranked.truncate(policy.max_entries.max(1));
        scope = ranked.into_iter().collect();
    }

    // Sequel order (for undated entries and the main line).
    let components = sequel_components(&engine, &scope);
    let mut chain_index: HashMap<i64, usize> = HashMap::new();
    for component in &components {
        for (index, aid) in component.iter().enumerate() {
            chain_index.insert(*aid, index);
        }
    }

    // The sequel chain holding the most entries that can join the main line (step 6).
    let main_component = components.iter().filter(|component| component.iter().any(|&aid| engine.eligible(aid))).min_by_key(|component| {
        let eligible: Vec<i64> = component.iter().copied().filter(|&aid| engine.eligible(aid)).collect();
        let first = eligible.iter().copied().min_by_key(|&aid| date_or_max(&engine, aid)).expect("non-empty");
        (std::cmp::Reverse(eligible.len()), date_or_max(&engine, first), engine.rank(first), first)
    });
    // 3–5. Order by air time, with the run rule and undated entries last.
    let mut dated: Vec<(DateKey, i64)> = scope.iter().filter_map(|&aid| engine.date_key(aid).map(|key| (key, aid))).collect();
    dated.sort();
    let mut keyed: Vec<((DateKey, u8, DateKey), i64)> = dated
        .iter()
        .map(|&(key, aid)| {
            let start = engine.facts(aid).and_then(|facts| facts.start).expect("dated");
            let host = if start.is_approx() {
                dated.iter().find(|&&(other, other_aid)| other_aid != aid && other.0 > start.earliest() && other.0 <= start.latest())
            } else {
                None
            };
            match host {
                Some(&(host_key, _)) => ((host_key, 1, key), aid),
                None => ((key, 0, key), aid),
            }
        })
        .collect();
    keyed.sort();
    let mut order: Vec<i64> = keyed.into_iter().map(|(_, aid)| aid).collect();
    let mut undated: Vec<i64> = scope.iter().copied().filter(|&aid| engine.date_key(aid).is_none()).collect();
    // Main-line entries first, in chain order; then the rest by their own chain order and kind.
    let in_main = |aid: i64| main_component.is_some_and(|component| component.contains(&aid));
    undated.sort_by_key(|&aid| (!in_main(aid), chain_index.get(&aid).copied().unwrap_or(usize::MAX), engine.rank(aid), aid));
    order.extend(undated);

    let mut orphaned = Vec::new();
    let in_scope = |aid: Option<i64>| aid.is_some_and(|aid| scope.contains(&aid));

    // 9a. Order overrides.
    for item in &overrides {
        if let OverrideAction::Order { after_aid } = item.action {
            if !in_scope(item.aid) || !scope.contains(&after_aid) {
                orphaned.push(item.id);
                continue;
            }
            let aid = item.aid.expect("in scope");
            if aid == after_aid {
                continue;
            }
            order.retain(|&other| other != aid);
            let at = order.iter().position(|&other| other == after_aid).expect("in scope") + 1;
            order.insert(at, aid);
        }
    }
    let position: HashMap<i64, usize> = order.iter().enumerate().map(|(index, aid)| (*aid, index)).collect();

    // 6. Main line: the eligible entries of the sequel chain holding the most of them, in chain order.
    let mut main_line: Vec<i64> =
        main_component.map(|component| component.iter().copied().filter(|&aid| engine.eligible(aid)).collect()).unwrap_or_default();
    for item in &overrides {
        if let OverrideAction::MainLine { on } = item.action {
            if !in_scope(item.aid) {
                orphaned.push(item.id);
                continue;
            }
            let aid = item.aid.expect("in scope");
            main_line.retain(|&other| other != aid);
            if on {
                let at = main_line.iter().rposition(|other| position[other] < position[&aid]).map_or(0, |index| index + 1);
                main_line.insert(at, aid);
            }
        }
    }
    let season: HashMap<i64, i64> = main_line.iter().enumerate().map(|(index, aid)| (*aid, index as i64 + 1)).collect();

    // 9b. Display overrides.
    let mut merged: HashMap<i64, i64> = HashMap::new();
    let mut hidden: HashSet<i64> = HashSet::new();
    let mut title = None;
    for item in &overrides {
        match &item.action {
            OverrideAction::MergeDisplay { into_aid } => {
                if in_scope(item.aid) && scope.contains(into_aid) && item.aid != Some(*into_aid) {
                    merged.insert(item.aid.expect("in scope"), *into_aid);
                } else {
                    orphaned.push(item.id);
                }
            }
            OverrideAction::Hide {} => {
                if in_scope(item.aid) {
                    hidden.insert(item.aid.expect("in scope"));
                } else {
                    orphaned.push(item.id);
                }
            }
            OverrideAction::Pin {} => {
                if !in_scope(item.aid) {
                    orphaned.push(item.id);
                }
            }
            OverrideAction::Title { text } => title = Some(text.clone()),
            _ => {}
        }
    }
    orphaned.sort_unstable();
    orphaned.dedup();

    // 7. Badges, for entries off the main line.
    let badge = |aid: i64| -> Option<Badge> {
        if season.contains_key(&aid) {
            return None;
        }
        let related: Vec<(i64, Relation)> = engine.neighbours(aid).filter(|(other, _)| scope.contains(other)).collect();
        if related.iter().any(|(_, relation)| *relation == Relation::ParentStory) {
            Some(Badge::SideStory)
        } else if related.iter().any(|(_, relation)| *relation == Relation::FullStory) {
            Some(Badge::Summary)
        } else if policy.join_alt_version
            && related.iter().any(|(other, relation)| *relation == Relation::AlternativeVersion && position[other] < position[&aid])
        {
            Some(Badge::AltVersion)
        } else {
            None
        }
    };

    // 8. Absolute numbers along the main line.
    let mut regular: HashMap<i64, Vec<(i64, i64)>> = HashMap::new();
    for episode in input.episodes.iter().filter(|episode| episode.ep_type == 1) {
        regular.entry(episode.aid).or_default().push((episode.number, episode.eid));
    }
    let mut absolute = Vec::new();
    for aid in &main_line {
        let mut episodes = regular.get(aid).cloned().unwrap_or_default();
        episodes.sort_unstable();
        for (_, eid) in episodes {
            absolute.push((eid, absolute.len() as i64 + 1));
        }
    }

    // Links: loose relations out of the franchise, and joining ones to cached anime left out.
    let mut links: BTreeSet<RelationEdge> = BTreeSet::new();
    for &aid in &scope {
        for (related_aid, relation) in engine.neighbours(aid) {
            if scope.contains(&related_aid) || (missing.contains(&related_aid) && engine.class(relation) != Class::Loose) {
                continue;
            }
            links.insert(RelationEdge { aid, related_aid, relation });
        }
    }
    missing.retain(|aid| !scope.contains(aid));

    let entries = order
        .iter()
        .enumerate()
        .map(|(index, &aid)| {
            let facts = engine.facts(aid).expect("scope is cached");
            EntryLayout {
                aid,
                kind: facts.kind.entry_kind(),
                badge: badge(aid),
                sort_date: facts.start_text.clone(),
                approx: facts.start.is_some_and(PartialDate::is_approx),
                sort_order: index as i64 + 1,
                season_number: season.get(&aid).copied(),
                merged_into: merged.get(&aid).copied(),
                hidden: hidden.contains(&aid),
            }
        })
        .collect();

    let title = title
        .or_else(|| main_line.first().and_then(|aid| engine.facts(*aid)).map(|facts| facts.title.clone()))
        .unwrap_or_else(|| seed_facts.title.clone());

    Layout { title, entries, absolute, missing: missing.into_iter().collect(), links: links.into_iter().collect(), needs_review, orphaned }
}

fn date_or_max(engine: &Engine<'_>, aid: i64) -> (u16, u8, u8) {
    engine.facts(aid).and_then(|facts| facts.start).map_or((u16::MAX, u8::MAX, u8::MAX), PartialDate::earliest)
}

/// Hops from the seed over joining edges inside the scope.
fn hops_from(engine: &Engine<'_>, seed: i64, scope: &BTreeSet<i64>) -> HashMap<i64, usize> {
    let mut hops = HashMap::from([(seed, 0)]);
    let mut queue = VecDeque::from([seed]);
    while let Some(aid) = queue.pop_front() {
        let here = hops[&aid];
        for (next, relation) in engine.neighbours(aid) {
            if engine.class(relation) != Class::Loose && scope.contains(&next) && !hops.contains_key(&next) {
                hops.insert(next, here + 1);
                queue.push_back(next);
            }
        }
    }
    hops
}

/// Entries joined by sequel/prequel edges, each component in chain order (ties and cycles by air date).
/// Ready-queue key: (sort date, kind rank, aid).
type ReadyKey = ((u16, u8, u8), usize, i64);

fn sequel_components(engine: &Engine<'_>, scope: &BTreeSet<i64>) -> Vec<Vec<i64>> {
    let mut sequels: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    let mut undirected: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    for &aid in scope {
        for (next, relation) in engine.neighbours(aid) {
            if !scope.contains(&next) {
                continue;
            }
            let (from, to) = match relation {
                Relation::Sequel => (aid, next),
                Relation::Prequel => (next, aid),
                _ => continue,
            };
            sequels.entry(from).or_default().insert(to);
            undirected.entry(from).or_default().insert(to);
            undirected.entry(to).or_default().insert(from);
        }
    }
    let key = |aid: i64| (date_or_max(engine, aid), engine.rank(aid), aid);
    let mut seen = HashSet::new();
    let mut components = Vec::new();
    for &start in scope {
        if seen.contains(&start) {
            continue;
        }
        let mut members = BTreeSet::from([start]);
        let mut queue = VecDeque::from([start]);
        seen.insert(start);
        while let Some(aid) = queue.pop_front() {
            for &next in undirected.get(&aid).into_iter().flatten() {
                if seen.insert(next) {
                    members.insert(next);
                    queue.push_back(next);
                }
            }
        }
        // Kahn's algorithm, earliest first among the ready.
        let mut incoming: HashMap<i64, usize> = members.iter().map(|&aid| (aid, 0)).collect();
        for &aid in &members {
            for next in sequels.get(&aid).into_iter().flatten() {
                *incoming.get_mut(next).expect("same component") += 1;
            }
        }
        let mut ready: BinaryHeap<Reverse<ReadyKey>> =
            incoming.iter().filter(|(_, count)| **count == 0).map(|(&aid, _)| Reverse(key(aid))).collect();
        let mut ordered = Vec::with_capacity(members.len());
        while let Some(Reverse((_, _, aid))) = ready.pop() {
            ordered.push(aid);
            for next in sequels.get(&aid).into_iter().flatten() {
                let count = incoming.get_mut(next).expect("same component");
                *count -= 1;
                if *count == 0 {
                    ready.push(Reverse(key(*next)));
                }
            }
        }
        // A sequel cycle: the rest by air date.
        let mut rest: Vec<i64> = members.iter().copied().filter(|aid| !ordered.contains(aid)).collect();
        rest.sort_by_key(|&aid| key(aid));
        ordered.extend(rest);
        components.push(ordered);
    }
    components
}
