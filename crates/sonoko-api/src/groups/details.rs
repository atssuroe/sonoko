//! A franchise's Shoko group details: recorded from Shoko when groups lead, written back when franchises lead.
//!
//! Everything a user sets on a Shoko group is kept: its custom name and description, its preferred series, the
//! signed-in user's tags, its preferred image of each type, and its subgroups, nested, with their series and their own
//! details. Series and images are kept by what is the same in every Shoko (the AniDB anime, the image's ID made from
//! its source), never by Shoko's own numbers, so the details can be written to a Shoko installed afresh. An image a user
//! uploaded exists only in the Shoko it was uploaded to: its bytes are kept, and uploaded again where it is missing.
//! What Shoko works out for itself (counts, sizes, dates, watched state) is not group data and is not kept.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;

use serde_json::{Value, json};
use sonoko_shoko::ShokoClient;
use sonoko_shoko::models::GroupWrite;
use sonoko_store::{FranchiseEdit, GroupImage, GroupMeta};

use super::{Snapshot, shoko_error};
use crate::{ApiError, AppState};

// ── Recording ───────────────────────────────────────────────────────────────

/// Records each franchise's group details from Shoko, and takes a group's custom name as the franchise's title. Answers
/// how many franchises' details changed.
pub(super) async fn record(
    state: &AppState,
    shoko: &ShokoClient,
    snapshot: &Snapshot,
    links: &HashMap<i64, i64>,
) -> Result<usize, ApiError> {
    let stored = state.store.all_group_meta().await?;
    let mut changed = 0;
    for franchise in &snapshot.franchises {
        let Some(top) = snapshot.franchise_group(franchise.id, links) else { continue };
        let ours: HashSet<i64> = snapshot.series_of(franchise.id).into_iter().collect();
        let kept: HashMap<String, Vec<u8>> = stored
            .get(&franchise.id)
            .map(|meta| all_images(meta).into_iter().filter_map(|image| Some((image.uid.clone(), image.data.clone()?))).collect())
            .unwrap_or_default();
        let meta = read_node(shoko, snapshot, top, &ours, &kept, true).await?;
        if stored.get(&franchise.id).map(without_ids) != Some(without_ids(&meta)) {
            state.store.set_group_meta(franchise.id, &meta).await?;
            changed += 1;
        }
        // Groups lead: a group's custom name is the franchise's title.
        if let Some(name) = &meta.name
            && *name != snapshot.title(franchise.id)
        {
            let edit = FranchiseEdit { title_override: Some(Some(name.clone())), ..FranchiseEdit::default() };
            state.library.edit(franchise.id, edit).await.map_err(|error| ApiError::internal(error.to_string()))?;
        }
    }
    Ok(changed)
}

/// A group and the subgroups holding any of `ours`, as details.
fn read_node<'a>(
    shoko: &'a ShokoClient,
    snapshot: &'a Snapshot,
    group_id: i64,
    ours: &'a HashSet<i64>,
    kept: &'a HashMap<String, Vec<u8>>,
    top: bool,
) -> Pin<Box<dyn Future<Output = Result<GroupMeta, ApiError>> + Send + 'a>> {
    Box::pin(async move {
        let group = snapshot.groups.get(&group_id).cloned().unwrap_or_default();
        let tags = shoko.group_user_data(group_id).await.map_err(shoko_error)?.user_tags;
        let mut images = Vec::new();
        for (kind, image) in shoko.group_images(group_id).await.map_err(shoko_error)?.preferred() {
            let source = image.source_name();
            let data = if source.eq_ignore_ascii_case("user") {
                match kept.get(&image.uid) {
                    Some(bytes) => Some(bytes.clone()),
                    None => shoko.image_bytes(&image.uid).await.map_err(shoko_error)?,
                }
            } else {
                None
            };
            images.push(GroupImage {
                image_type: kind.into(),
                uid: image.uid.clone(),
                source,
                resource_id: image.resource_id.clone(),
                content_type: image.content_type.clone(),
                data,
            });
        }
        let members: Vec<i64> = if top {
            Vec::new()
        } else {
            let mut aids: Vec<i64> = ours
                .iter()
                .filter(|series| snapshot.direct_group_of.get(series) == Some(&group_id))
                .filter_map(|series| snapshot.aid_of.get(series).copied())
                .collect();
            aids.sort_unstable();
            aids
        };
        let mut children = Vec::new();
        for child in snapshot.children.get(&group_id).into_iter().flatten() {
            if subtree_series(snapshot, *child).iter().any(|series| ours.contains(series)) {
                children.push(read_node(shoko, snapshot, *child, ours, kept, false).await?);
            }
        }
        Ok(GroupMeta {
            id: 0,
            name: group.has_custom_name.then(|| group.name.clone()),
            description: if group.has_custom_description { group.description.clone() } else { None },
            preferred_aid: group.ids.preferred_series.and_then(|series| snapshot.aid_of.get(&series).copied()),
            user_tags: tags,
            images,
            members,
            children,
        })
    })
}

/// Every Shoko series in a group and its subgroups.
fn subtree_series(snapshot: &Snapshot, group_id: i64) -> Vec<i64> {
    let mut groups = vec![group_id];
    let mut index = 0;
    while index < groups.len() {
        groups.extend(snapshot.children.get(&groups[index]).into_iter().flatten().copied());
        index += 1;
    }
    let set: HashSet<i64> = groups.into_iter().collect();
    snapshot.direct_group_of.iter().filter(|(_, group)| set.contains(group)).map(|(series, _)| *series).collect()
}

fn all_images(meta: &GroupMeta) -> Vec<&GroupImage> {
    let mut out: Vec<&GroupImage> = meta.images.iter().collect();
    for child in &meta.children {
        out.extend(all_images(child));
    }
    out
}

fn without_ids(meta: &GroupMeta) -> GroupMeta {
    GroupMeta { id: 0, children: meta.children.iter().map(without_ids).collect(), ..meta.clone() }
}

// ── Writing ─────────────────────────────────────────────────────────────────

/// A group a step works on: one that exists, or the n-th one created earlier in the same run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GroupRef {
    Existing(i64),
    Created(usize),
}

#[derive(Debug, Clone)]
pub(super) enum Action {
    Create { parent: GroupRef, write: GroupWrite },
    Update { group: i64, write: GroupWrite },
    Tags { group: GroupRef, tags: Vec<String> },
    Image { group: GroupRef, image: GroupImage },
}

/// One change to Shoko's groups that brings them in line with recorded details.
#[derive(Debug, Clone)]
pub(super) struct Step {
    franchise_id: i64,
    franchise: String,
    what: String,
    action: Action,
}

impl Step {
    pub(super) fn preview(&self) -> Value {
        json!({ "franchiseId": self.franchise_id, "franchise": self.franchise, "change": self.what })
    }
}

/// The steps that give each franchise's group (once it exists) its recorded details, compared with Shoko as it is.
pub(super) async fn plan(
    shoko: &ShokoClient,
    snapshot: &Snapshot,
    metas: &HashMap<i64, GroupMeta>,
    links: &HashMap<i64, i64>,
) -> Result<Vec<Step>, ApiError> {
    let mut steps = Vec::new();
    let mut created = 0usize;
    for franchise in &snapshot.franchises {
        let Some(meta) = metas.get(&franchise.id) else { continue };
        let Some(top) = snapshot.franchise_group(franchise.id, links) else { continue };
        let ours: HashSet<i64> = snapshot.series_of(franchise.id).into_iter().collect();
        let mut planner = Planner {
            shoko,
            snapshot,
            franchise_id: franchise.id,
            franchise: snapshot.title(franchise.id),
            steps: &mut steps,
            created: &mut created,
        };
        // The franchise's series no subgroup holds belong directly in the group (those in the group's tree only: a series
        // the user placed in another group stays there).
        let nested: HashSet<i64> =
            meta.nested_members().iter().filter_map(|aid| snapshot.by_aid.get(aid).map(|series| series.ids.id)).collect();
        let direct: Vec<i64> = sorted(
            ours.iter()
                .copied()
                .filter(|series| !nested.contains(series))
                .filter(|series| snapshot.group_of.get(series) == Some(&top) && snapshot.direct_group_of.get(series) != Some(&top)),
        );
        planner.existing(top, meta, direct, &ours).await?;
        planner.children(GroupRef::Existing(top), Some(top), &meta.children, &mut HashSet::new()).await?;
    }
    Ok(steps)
}

struct Planner<'a> {
    shoko: &'a ShokoClient,
    snapshot: &'a Snapshot,
    franchise_id: i64,
    franchise: String,
    steps: &'a mut Vec<Step>,
    created: &'a mut usize,
}

impl Planner<'_> {
    fn push(&mut self, what: String, action: Action) {
        self.steps.push(Step { franchise_id: self.franchise_id, franchise: self.franchise.clone(), what, action });
    }

    fn series_of(&self, aids: &[i64]) -> Vec<i64> {
        sorted(aids.iter().filter_map(|aid| self.snapshot.by_aid.get(aid).map(|series| series.ids.id)))
    }

    fn label(&self, group: i64) -> String {
        self.snapshot.group_name(group)
    }

    /// Details of a group that exists: what differs is updated; `series` are moved into it.
    async fn existing(&mut self, group_id: i64, meta: &GroupMeta, series: Vec<i64>, ours: &HashSet<i64>) -> Result<(), ApiError> {
        let group = self.snapshot.groups.get(&group_id).cloned().unwrap_or_default();
        let label = self.label(group_id);
        let mut write = GroupWrite { series: series.clone(), ..GroupWrite::default() };
        let mut what = Vec::new();
        if !series.is_empty() {
            what.push(format!("{} series moved in", series.len()));
        }
        if let Some(name) = &meta.name
            && (!group.has_custom_name || group.name != *name)
        {
            write.name = Some(name.clone());
            what.push(format!("named \"{name}\""));
        }
        if let Some(description) = &meta.description
            && (!group.has_custom_description || group.description.as_deref() != Some(description))
        {
            write.description = Some(description.clone());
            what.push("its description".into());
        }
        if let Some(preferred) = meta.preferred_aid.and_then(|aid| self.snapshot.by_aid.get(&aid)).map(|series| series.ids.id)
            && ours.contains(&preferred)
            && group.ids.preferred_series != Some(preferred)
        {
            write.preferred_series = Some(preferred);
            what.push("its preferred series".into());
        }
        if write != GroupWrite::default() {
            self.push(format!("group \"{label}\": {}", what.join(", ")), Action::Update { group: group_id, write });
        }
        if !meta.user_tags.is_empty() {
            let now = self.shoko.group_user_data(group_id).await.map_err(shoko_error)?.user_tags;
            if now.iter().collect::<BTreeSet<_>>() != meta.user_tags.iter().collect::<BTreeSet<_>>() {
                self.push(
                    format!("group \"{label}\": tags {}", meta.user_tags.join(", ")),
                    Action::Tags { group: GroupRef::Existing(group_id), tags: meta.user_tags.clone() },
                );
            }
        }
        if !meta.images.is_empty() {
            let now = self.shoko.group_images(group_id).await.map_err(shoko_error)?;
            let preferred: HashMap<&str, &str> = now.preferred().into_iter().map(|(kind, image)| (kind, image.uid.as_str())).collect();
            for image in &meta.images {
                if preferred.get(image.image_type.as_str()) != Some(&image.uid.as_str()) {
                    self.push(
                        format!("group \"{label}\": its {} image", image.image_type.to_lowercase()),
                        Action::Image { group: GroupRef::Existing(group_id), image: image.clone() },
                    );
                }
            }
        }
        Ok(())
    }

    /// Subgroups under `parent`: each recorded one is matched with the existing subgroup holding most of its series, or
    /// created.
    fn children<'b>(
        &'b mut self,
        parent: GroupRef,
        parent_now: Option<i64>,
        nodes: &'b [GroupMeta],
        claimed: &'b mut HashSet<i64>,
    ) -> Pin<Box<dyn Future<Output = Result<(), ApiError>> + Send + 'b>> {
        Box::pin(async move {
            for node in nodes {
                let series = self.series_of(&node.members);
                let below = self.series_of(&node.nested_members());
                if series.is_empty() && below.is_empty() {
                    continue; // Nothing of it is in Shoko yet.
                }
                let ours: HashSet<i64> = series.iter().chain(&below).copied().collect();
                let candidates: Vec<i64> = parent_now
                    .and_then(|parent| self.snapshot.children.get(&parent))
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|group| !claimed.contains(group))
                    .collect();
                let direct_count = |group: i64| series.iter().filter(|id| self.snapshot.direct_group_of.get(id) == Some(&group)).count();
                let tree_count = |group: i64| subtree_series(self.snapshot, group).iter().filter(|id| ours.contains(id)).count();
                let matched = candidates
                    .iter()
                    .copied()
                    .map(|group| (direct_count(group), tree_count(group), group))
                    .filter(|(direct, tree, _)| direct + tree > 0)
                    .max_by_key(|(direct, tree, group)| (*direct, *tree, -group))
                    .map(|(_, _, group)| group);
                match matched {
                    Some(group) => {
                        claimed.insert(group);
                        let moving: Vec<i64> =
                            series.iter().copied().filter(|id| self.snapshot.direct_group_of.get(id) != Some(&group)).collect();
                        self.existing(group, node, moving, &ours).await?;
                        self.children(GroupRef::Existing(group), Some(group), &node.children, &mut HashSet::new()).await?;
                    }
                    None => {
                        // A new group needs a series to start with: a subgroup holding only subgroups borrows one, which
                        // its own subgroup takes back next.
                        let start = if series.is_empty() { below[..1].to_vec() } else { series.clone() };
                        let write = GroupWrite {
                            series: start,
                            name: node.name.clone(),
                            description: node.description.clone(),
                            preferred_series: node
                                .preferred_aid
                                .and_then(|aid| self.snapshot.by_aid.get(&aid))
                                .map(|series| series.ids.id)
                                .filter(|id| ours.contains(id)),
                            parent_group: None,
                        };
                        let index = *self.created;
                        *self.created += 1;
                        let label = node.name.clone().unwrap_or_else(|| "subgroup".into());
                        self.push(format!("new subgroup \"{label}\" with {} series", series.len()), Action::Create { parent, write });
                        let here = GroupRef::Created(index);
                        if !node.user_tags.is_empty() {
                            self.push(
                                format!("subgroup \"{label}\": tags {}", node.user_tags.join(", ")),
                                Action::Tags { group: here, tags: node.user_tags.clone() },
                            );
                        }
                        for image in &node.images {
                            self.push(
                                format!("subgroup \"{label}\": its {} image", image.image_type.to_lowercase()),
                                Action::Image { group: here, image: image.clone() },
                            );
                        }
                        self.children(here, None, &node.children, &mut HashSet::new()).await?;
                    }
                }
            }
            Ok(())
        })
    }
}

fn sorted(items: impl Iterator<Item = i64>) -> Vec<i64> {
    let mut out: Vec<i64> = items.collect();
    out.sort_unstable();
    out.dedup();
    out
}

#[derive(Debug, Default)]
pub(super) struct Outcome {
    pub done: usize,
    /// Images this Shoko does not have yet (its metadata may still be coming): tried again next sync.
    pub waiting: usize,
    pub failures: Vec<String>,
}

/// Carries out the steps in order. A step on a group whose creation failed is skipped.
pub(super) async fn apply(shoko: &ShokoClient, steps: &[Step]) -> Outcome {
    let mut outcome = Outcome::default();
    let mut created: Vec<Option<i64>> = Vec::new();
    let resolve = |group: GroupRef, created: &Vec<Option<i64>>| match group {
        GroupRef::Existing(id) => Some(id),
        GroupRef::Created(index) => created.get(index).copied().flatten(),
    };
    for step in steps {
        let result = match &step.action {
            Action::Create { parent, write } => {
                let Some(parent) = resolve(*parent, &created) else {
                    created.push(None);
                    continue;
                };
                let write = GroupWrite { parent_group: Some(parent), ..write.clone() };
                let done = shoko.create_group(&write).await;
                created.push(done.as_ref().ok().map(|group| group.ids.id));
                done.map(|_| ())
            }
            Action::Update { group, write } => shoko.update_group(*group, write).await.map(|_| ()),
            Action::Tags { group, tags } => {
                let Some(group) = resolve(*group, &created) else { continue };
                shoko.set_group_user_tags(group, tags).await
            }
            Action::Image { group, image } => {
                let Some(group) = resolve(*group, &created) else { continue };
                match shoko.set_group_default_image(group, &image.image_type, &image.uid).await {
                    Ok(true) => Ok(()),
                    Ok(false) => match &image.data {
                        Some(bytes) => shoko.upload_group_image(group, &image.image_type, bytes.clone(), &image.content_type).await,
                        None => {
                            outcome.waiting += 1;
                            continue;
                        }
                    },
                    Err(error) => Err(error),
                }
            }
        };
        match result {
            Ok(()) => outcome.done += 1,
            Err(error) => outcome.failures.push(format!("{} ({}): {error}", step.franchise, step.what)),
        }
    }
    outcome
}
