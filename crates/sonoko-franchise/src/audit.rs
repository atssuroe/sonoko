//! Which anime sit in another franchise than AniDB's relations alone would give them.
//!
//! The reference is what the engine builds without anyone's overrides: anime whose franchises would share an anime are
//! one group, as franchises that meet are merged. Each group is then paired with the franchise that holds most of it,
//! and whatever sits elsewhere is out of place.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use crate::engine::{Engine, Input, adjacency};
use crate::model::{AnimeFacts, Policy, RelationEdge};

/// A franchise as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub id: i64,
    pub anchor_aid: i64,
    pub aids: Vec<i64>,
}

/// An anime out of place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misplaced {
    pub aid: i64,
    /// The franchise it is in.
    pub from: i64,
    /// The one it belongs in; `None` when no franchise is its group's yet.
    pub to: Option<i64>,
    /// How it is related to an anime of `to`: the relations on the way, each from the anime before it.
    pub path: Vec<RelationEdge>,
    /// The rest of its group in the library.
    pub group: Vec<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Audit {
    pub misplaced: Vec<Misplaced>,
    /// Related anime Shoko has not cached: their own relations are unknown.
    pub missing: BTreeSet<i64>,
}

/// Compares franchises with AniDB's relations. The size limit of `policy` is left out: it only bounds what is added.
pub fn audit(anime: &HashMap<i64, AnimeFacts>, relations: &[RelationEdge], policy: &Policy, franchises: &[Placed]) -> Audit {
    let none = HashSet::new();
    let input = Input { seed: 0, anime, relations, episodes: &[], policy, overrides: &[], global_cuts: &[], excluded: &none };
    let engine = Engine { input: &input, adjacency: adjacency(relations, &HashSet::new()), excluded: HashSet::new() };

    // An anime that left the mirror has no facts to go by.
    let owner: BTreeMap<i64, i64> = franchises
        .iter()
        .flat_map(|franchise| franchise.aids.iter().map(|&aid| (aid, franchise.id)))
        .filter(|(aid, _)| engine.usable(*aid))
        .collect();
    let mut groups = Groups::default();
    let mut missing = BTreeSet::new();
    for &aid in owner.keys() {
        let (scope, unknown) = engine.closure(aid);
        missing.extend(unknown);
        for other in scope {
            groups.join(aid, other);
        }
    }
    let mut members: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    for &aid in owner.keys() {
        members.entry(groups.of(aid)).or_default().push(aid);
    }

    // One franchise for each group: the pairs sharing the most anime first, then those whose anchor is of the group.
    let mut shared: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    for (&aid, &franchise) in &owner {
        *shared.entry((franchise, groups.of(aid))).or_default() += 1;
    }
    let anchors: HashMap<i64, i64> = franchises.iter().map(|franchise| (franchise.id, groups.of(franchise.anchor_aid))).collect();
    let mut pairs: Vec<(Reverse<usize>, bool, i64, i64)> =
        shared.into_iter().map(|((franchise, group), count)| (Reverse(count), anchors[&franchise] != group, franchise, group)).collect();
    pairs.sort_unstable();
    let mut home: HashMap<i64, i64> = HashMap::new();
    let mut taken = HashSet::new();
    for (_, _, franchise, group) in pairs {
        if !home.contains_key(&group) && taken.insert(franchise) {
            home.insert(group, franchise);
        }
    }

    let mut misplaced = Vec::new();
    for (&aid, &from) in &owner {
        let group = groups.of(aid);
        let to = home.get(&group).copied();
        if to == Some(from) {
            continue;
        }
        let path = to.map(|to| path(&engine, aid, |other| owner.get(&other) == Some(&to))).unwrap_or_default();
        let group = members[&group].iter().copied().filter(|other| *other != aid).collect();
        misplaced.push(Misplaced { aid, from, to, path, group });
    }
    Audit { misplaced, missing }
}

/// The shortest way over joining relations from an anime to one that will do.
fn path(engine: &Engine<'_>, aid: i64, found: impl Fn(i64) -> bool) -> Vec<RelationEdge> {
    let mut came: HashMap<i64, RelationEdge> = HashMap::new();
    let mut queue = VecDeque::from([aid]);
    while let Some(here) = queue.pop_front() {
        if here != aid && found(here) {
            let mut path = Vec::new();
            let mut at = here;
            while let Some(edge) = came.get(&at).filter(|_| at != aid) {
                path.push(*edge);
                at = edge.aid;
            }
            path.reverse();
            return path;
        }
        for (next, relation) in engine.neighbours(here) {
            if engine.joins(relation) && engine.usable(next) && next != aid && !came.contains_key(&next) {
                came.insert(next, RelationEdge { aid: here, related_aid: next, relation });
                queue.push_back(next);
            }
        }
    }
    Vec::new()
}

/// Sets of anime that belong together.
#[derive(Default)]
struct Groups(HashMap<i64, i64>);

impl Groups {
    fn of(&mut self, aid: i64) -> i64 {
        let mut root = aid;
        while let Some(&up) = self.0.get(&root) {
            root = up;
        }
        let mut at = aid;
        while at != root {
            at = self.0.insert(at, root).expect("on the way to the root");
        }
        root
    }

    fn join(&mut self, a: i64, b: i64) {
        let (a, b) = (self.of(a), self.of(b));
        if a != b {
            self.0.insert(a.max(b), a.min(b));
        }
    }
}
