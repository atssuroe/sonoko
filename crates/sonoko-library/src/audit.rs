//! The Franchise Audit: which anime sit in another franchise than AniDB's relations alone would give them, why, and
//! putting them back.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;
use sonoko_franchise::{OverrideAction, Placed};

use crate::{EngineData, Library, LibraryEvent, OverrideSet, Result, build};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Named {
    pub aid: i64,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Home {
    pub franchise_id: i64,
    pub title: String,
}

/// One relation on the way: `aid` is a `relation` of the anime before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub aid: i64,
    pub title: String,
    pub relation: &'static str,
}

/// Why an anime is out of place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// Kept in its franchise by an override: pulled in by the user, by the group sync, or by an earlier merge.
    Placed,
    /// Split off into a franchise of its own.
    Split,
    /// A relation of it was cut.
    Cut,
    /// Nothing about it: something it is related to was moved.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Misplaced {
    pub aid: i64,
    pub title: String,
    /// tv | web | ova | tv_special | movie | music_video | other
    pub kind: &'static str,
    /// Whether Shoko has it as a series.
    pub collected: bool,
    pub from: Home,
    /// `None`: a franchise of its own.
    pub to: Option<Home>,
    /// The relations to an anime of `to`.
    pub path: Vec<Step>,
    /// The anime that belong with it, wherever they are.
    pub with: Vec<Named>,
    pub reason: Reason,
    /// The user wants it where it is.
    pub kept: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FranchiseAudit {
    pub franchises: usize,
    pub anime: usize,
    /// Related anime Shoko has no data on yet: relations over them are not known.
    pub missing: usize,
    pub misplaced: Vec<Misplaced>,
}

impl Library {
    /// Compares every franchise with AniDB's relations as the mirror has them. Changes nothing.
    pub async fn audit(&self) -> Result<FranchiseAudit> {
        let franchises = self.store.franchises().await?;
        let mut conn = self.store.pool().acquire().await?;
        let data = EngineData::load(&mut conn).await?;
        let overrides = OverrideSet::load(&mut conn).await?;
        let kept = sonoko_store::audit_kept(&mut conn).await?;
        let collected: HashSet<i64> = sonoko_store::all_anime_facts(&mut conn)
            .await?
            .into_iter()
            .filter(|row| row.shoko_series_id.is_some())
            .map(|row| row.aid)
            .collect();
        let mut entries: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
        for (aid, franchise) in sonoko_store::entry_owners(&mut conn).await? {
            entries.entry(franchise).or_default().push(aid);
        }
        drop(conn);

        let placed: Vec<Placed> = franchises
            .iter()
            .map(|row| Placed { id: row.id, anchor_aid: row.anchor_aid, aids: entries.remove(&row.id).unwrap_or_default() })
            .collect();
        let anime = placed.iter().map(|one| one.aids.len()).sum();
        let found = sonoko_franchise::audit(&data.anime, &data.relations, &self.policy, &placed);

        let titles: HashMap<i64, &str> =
            franchises.iter().map(|row| (row.id, row.title_override.as_deref().unwrap_or(&row.title))).collect();
        let home = |id: i64| Home { franchise_id: id, title: titles.get(&id).copied().unwrap_or_default().to_string() };
        let title = |aid: i64| data.anime.get(&aid).map(|facts| facts.title.clone()).unwrap_or_default();
        let mut misplaced: Vec<Misplaced> = found
            .misplaced
            .into_iter()
            .map(|one| Misplaced {
                aid: one.aid,
                title: title(one.aid),
                kind: data.anime.get(&one.aid).map_or("other", |facts| facts.kind.entry_kind()),
                collected: collected.contains(&one.aid),
                from: home(one.from),
                to: one.to.map(home),
                path: one
                    .path
                    .iter()
                    .map(|edge| Step { aid: edge.related_aid, title: title(edge.related_aid), relation: edge.relation.name() })
                    .collect(),
                reason: overrides.reason(one.aid, one.from, &one.group),
                with: one.group.into_iter().map(|aid| Named { aid, title: title(aid) }).collect(),
                kept: kept.get(&one.aid) == Some(&one.from),
            })
            .collect();
        misplaced.sort_by_cached_key(|one| (one.from.title.to_lowercase(), one.from.franchise_id, one.title.to_lowercase(), one.aid));
        Ok(FranchiseAudit { franchises: franchises.len(), anime, missing: found.missing.len(), misplaced })
    }

    /// Whether the audit leaves an anime where it is.
    pub async fn audit_keep(&self, aids: &[i64], keep: bool) -> Result<()> {
        let _guard = self.lock.lock().await;
        let mut tx = self.store.begin().await?;
        for &aid in aids {
            sonoko_store::set_audit_kept(&mut tx, aid, keep).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Puts an anime where AniDB's relations have it. `false` when it is there already.
    pub async fn audit_restore(&self, aid: i64) -> Result<bool> {
        let Some(one) = self.audit().await?.misplaced.into_iter().find(|one| one.aid == aid) else { return Ok(false) };
        match one.to {
            Some(to) => {
                self.move_anime(aid, to.franchise_id).await?;
                self.drop_spent_overrides(aid, to.franchise_id).await?;
            }
            None => self.own_franchise(aid, one.from.franchise_id).await?,
        }
        Ok(true)
    }

    /// Lets an anime go from a franchise it has no relation to: without what kept it there if that will do, as
    /// AniDB's relations need no override; else split off.
    async fn own_franchise(&self, aid: i64, from: i64) -> Result<()> {
        let is_anchor = self.store.franchise(from).await?.is_some_and(|franchise| franchise.anchor_aid == aid);
        if !is_anchor {
            {
                let _guard = self.lock.lock().await;
                let mut tx = self.store.begin().await?;
                sonoko_store::delete_pins_of(&mut tx, aid).await?;
                tx.commit().await?;
            }
            self.recompute(from).await?;
            let _guard = self.lock.lock().await;
            let data = EngineData::load(&mut *self.store.pool().acquire().await?).await?;
            self.sync_unassigned_locked(&data).await?;
            self.refresh_status_locked().await?;
        }
        if self.store.franchise_of(aid).await? == Some(from) {
            self.split_anime(aid).await?;
        }
        Ok(())
    }

    /// Removes the overrides that did nothing but hold apart what is now together in `franchise_id`: with them, an
    /// anime moved back would stay off the main line, and AniDB's later changes would not reach it. One is kept when
    /// any franchise would be another without it.
    async fn drop_spent_overrides(&self, moved: i64, franchise_id: i64) -> Result<()> {
        {
            let _guard = self.lock.lock().await;
            let mut tx = self.store.begin().await?;
            let data = EngineData::load(&mut tx).await?;
            let mut rows = sonoko_store::all_overrides(&mut tx).await?;
            let owners = sonoko_store::entry_owners(&mut tx).await?;
            let here = |aid: i64| owners.get(&aid) == Some(&franchise_id);
            // The splits and cuts first: a pin holds an anime in only while one of them holds it out.
            let mut freed = HashSet::from([moved]);
            let mut spent = Vec::new();
            for row in &rows {
                let Ok(action) = serde_json::from_str::<OverrideAction>(&row.payload_json) else { continue };
                let cuts = action.global_cuts(row.aid);
                let is_ours = match (&action, row.aid) {
                    (OverrideAction::Detach { .. }, Some(aid)) => here(aid),
                    (OverrideAction::CutEdge { related_aid }, Some(aid)) => aid == moved || *related_aid == moved,
                    _ => false,
                };
                if is_ours && cuts.iter().all(|(a, b)| here(*a) && here(*b)) {
                    spent.push(row.id);
                    freed.extend(row.aid);
                }
            }
            spent.extend(
                rows.iter()
                    .filter(|row| row.kind == "pin" && row.franchise_id == franchise_id && row.aid.is_some_and(|aid| freed.contains(&aid)))
                    .map(|row| row.id),
            );
            let aids: Vec<i64> = owners.keys().copied().filter(|aid| here(*aid)).collect();
            let touched = sonoko_store::franchises_touching(&mut tx, &aids).await?;
            for id in spent {
                let left = OverrideSet::without(&rows, Some(id));
                let mut is_same = true;
                for &franchise in &touched {
                    let Some(row) = sonoko_store::franchise_row(&mut tx, franchise).await? else { continue };
                    let policy = self.policy_for(row.policy_json.as_deref());
                    let own = left.by_franchise.get(&franchise).map(Vec::as_slice).unwrap_or_default();
                    let layout = build(&data, row.anchor_aid, &policy, own, &left.global_cuts, &left.excluded_for(Some(franchise)));
                    let would: HashSet<i64> = layout.entries.iter().map(|entry| entry.aid).collect();
                    let is: HashSet<i64> = owners.iter().filter(|(_, owner)| **owner == franchise).map(|(aid, _)| *aid).collect();
                    is_same &= would == is;
                }
                if is_same {
                    sonoko_store::delete_override(&mut tx, id).await?;
                    rows.retain(|row| row.id != id);
                }
            }
            tx.commit().await?;
        }
        self.recompute(franchise_id).await?;
        self.emit(LibraryEvent::Changed(franchise_id));
        Ok(())
    }
}

impl OverrideSet {
    /// What put an anime where it is, apart from the rest of its group.
    fn reason(&self, aid: i64, franchise_id: i64, group: &[i64]) -> Reason {
        if self.pins.get(&aid) == Some(&franchise_id) {
            return Reason::Placed;
        }
        let mut reason = Reason::Other;
        for item in self.by_franchise.values().flatten() {
            let apart = item
                .action
                .global_cuts(item.aid)
                .iter()
                .any(|&(a, b)| (a == aid && group.contains(&b)) || (b == aid && group.contains(&a)));
            match item.action {
                OverrideAction::Detach { .. } if item.aid == Some(aid) => return Reason::Split,
                OverrideAction::CutEdge { .. } if apart => reason = Reason::Cut,
                _ => {}
            }
        }
        reason
    }
}
