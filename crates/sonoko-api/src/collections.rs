//! Franchise collections: a Jellyfin collection for each franchise with several shows or films there, so they stay
//! shows and films of their own and are still found together. Shoko's groups have no part in it.
//!
//! Sonoko only ever changes or deletes collections it made. Those are told by the provider ID `MARK` it gives them, or
//! by the rows of `franchise_collection`. Of what is in them it only takes out what it put in, and a name or picture
//! given in Jellyfin stays.
//!
//! `GET /api/v3/jellyfin/collections` says what a sync would do and how Jellyfin and Shokofin are set up for it. The
//! `SyncFranchiseCollections` task does it, after each scan and at least hourly; with `remove` it takes them all away.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};
use sonoko_decision::artwork::{Item, ItemKind, Label};
use sonoko_jellyfin::{JellyfinClient, field};
use sonoko_jobs::{FirstRun, JobContext, JobError, JobResult, Lane, TaskDef};
use sonoko_store::FranchiseCollection;

use crate::artwork::{self, Listed, jellyfin_problem};
use crate::artwork_change::{self as change, Slot};
use crate::artwork_missing::Franchises;
use crate::{ApiError, AppState};

pub const TASK: &str = "SyncFranchiseCollections";
/// The provider ID on Sonoko's collections: the AniDB ID of the anime the franchise is built from.
pub const MARK: &str = "SonokoFranchise";
const BETWEEN_SCANS: Duration = Duration::from_secs(60 * 60);
/// A scheduled sync that would delete more than this many, and more than half of them, waits for the user.
const MANY: usize = 3;

/// When the collections were last synced, and the scan that was the last one then.
pub type Checked = Arc<Mutex<Option<(Instant, Option<String>)>>>;

#[derive(Debug, Clone)]
struct Member {
    id: String,
    name: String,
    aid: Option<i64>,
    raw: Value,
}

/// A collection there should be.
struct Wanted {
    franchise_id: i64,
    title: String,
    anchor: i64,
    /// In the franchise's order, the main line first.
    members: Vec<Member>,
}

/// One of Sonoko's in Jellyfin.
struct Ours {
    id: String,
    name: String,
    franchise: Option<i64>,
    mark: Option<String>,
    row: Option<FranchiseCollection>,
}

struct Update {
    ours: Ours,
    wanted: Wanted,
    /// What is in it now.
    inside: HashSet<String>,
    add: Vec<Member>,
    remove: Vec<String>,
    rename: bool,
}

#[derive(Default)]
struct Plan {
    create: Vec<Wanted>,
    update: Vec<Update>,
    delete: Vec<Ours>,
    /// Franchises whose name another collection has.
    taken: Vec<String>,
    /// How many of Sonoko's there are now.
    ours: usize,
    /// The Jellyfin user to ask as.
    user: String,
}

fn text<'a>(value: &'a Value, name: &str) -> Option<&'a str> {
    field(value, name).and_then(Value::as_str)
}

fn mark(raw: &Value) -> Option<String> {
    field(raw, "ProviderIds").and_then(|ids| text(ids, MARK)).map(str::to_string)
}

/// The names a collection keeps others from having: its own, and the one its folder was made with.
fn names(raw: &Value) -> Vec<String> {
    let folder = text(raw, "Path").and_then(|path| path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next());
    let folder = folder.map(|folder| folder.trim_end_matches("[boxset]").trim());
    text(raw, "Name").into_iter().chain(folder).map(plain).collect()
}

/// A name as a folder has it, whatever its case: Jellyfin puts a space where a folder can't have a character.
fn plain(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).collect();
    name.trim().to_lowercase()
}

/// The franchises with two or more different shows or films in Jellyfin.
async fn wanted(state: &AppState, listed: &Listed) -> Result<Vec<Wanted>, ApiError> {
    let franchises = Franchises::read(state).await?;
    let mut items: Vec<(Item, &Value)> = Vec::new();
    let mut seen = HashSet::new();
    for (_, page) in listed.pages.iter().filter(|(library, _)| library.is_some()) {
        items.extend(page.iter().filter_map(|raw| Some((artwork::item(raw)?, raw))).filter(|(item, _)| seen.insert(item.id.clone())));
    }

    // In the TheMovieDb structure an item names only one of the anime in it. The others are found by what Shoko links
    // them to.
    let entries = state.store.all_entries().await?;
    let mut of_label: HashMap<Label, BTreeSet<i64>> = HashMap::new();
    if items.iter().any(|(item, _)| matches!(item.label, Some(Label::Tmdb(_) | Label::TmdbMovie(_))))
        && let Some(shoko) = state.shoko.client()
    {
        let named: HashSet<i64> = items.iter().filter_map(|(item, _)| item.series).collect();
        let problem = |error: sonoko_shoko::ShokoError| ApiError::bad_request(format!("Shoko: {error}"));
        for (series, aid) in franchises.anime.iter().filter(|(series, _)| !named.contains(series)) {
            let Some(franchise) = franchises.of_anime.get(aid) else { continue };
            for season in shoko.series_tmdb_seasons(*series).await.map_err(problem)? {
                of_label.entry(Label::Tmdb(season.id)).or_default().insert(*franchise);
            }
            for movie in shoko.series_tmdb_movies(*series).await.map_err(problem)? {
                of_label.entry(Label::TmdbMovie(movie.id)).or_default().insert(*franchise);
            }
        }
    }

    // Each franchise's shows and films. A show is also in the franchises of its seasons.
    let shows: HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .filter(|(_, (item, _))| item.kind == ItemKind::Show)
        .map(|(at, (item, _))| (item.id.as_str(), at))
        .collect();
    let mut members: BTreeMap<i64, BTreeSet<usize>> = BTreeMap::new();
    for (at, (item, _)) in items.iter().enumerate() {
        let at = match item.kind {
            ItemKind::Show | ItemKind::Movie => at,
            ItemKind::Season => match item.show_id.as_deref().and_then(|show| shows.get(show)) {
                Some(show) => *show,
                None => continue,
            },
            _ => continue,
        };
        let linked = item.label.as_ref().and_then(|label| of_label.get(label)).into_iter().flatten().copied();
        for franchise in franchises.of(item).into_iter().chain(linked) {
            members.entry(franchise).or_default().insert(at);
        }
    }

    let order: HashMap<i64, (bool, i64)> =
        entries.iter().map(|entry| (entry.aid, (entry.season_number.is_none(), entry.sort_order))).collect();
    let rows: HashMap<i64, _> = state.store.franchises().await?.into_iter().map(|row| (row.id, row)).collect();
    let mut found = Vec::new();
    for (franchise, at) in members {
        let Some(row) = rows.get(&franchise) else { continue };
        // The same film in two libraries is one film.
        let same: HashSet<String> = at
            .iter()
            .map(|at| &items[*at].0)
            .map(|item| match (&item.label, item.series) {
                (Some(label), _) => format!("{label:?}"),
                (None, Some(series)) => format!("series {series}"),
                (None, None) => item.id.clone(),
            })
            .collect();
        if same.len() < 2 {
            continue;
        }
        let mut members: Vec<Member> = at
            .into_iter()
            .map(|at| {
                let (item, raw) = &items[at];
                Member {
                    id: item.id.clone(),
                    name: text(raw, "Name").unwrap_or_default().into(),
                    aid: item.series.and_then(|series| franchises.anime.get(&series)).copied(),
                    raw: (*raw).clone(),
                }
            })
            .collect();
        members.sort_by_key(|member| member.aid.and_then(|aid| order.get(&aid)).copied().unwrap_or((true, i64::MAX)));
        let title = row.title_override.clone().unwrap_or_else(|| row.title.clone());
        found.push(Wanted { franchise_id: franchise, title, anchor: row.anchor_aid, members });
    }
    found.sort_by_key(|one| one.title.to_lowercase());
    Ok(found)
}

/// Sonoko's collections in Jellyfin.
async fn ours(state: &AppState, listed: &[Value]) -> Result<Vec<Ours>, ApiError> {
    let mut rows: HashMap<String, FranchiseCollection> =
        state.store.franchise_collections().await?.into_iter().map(|row| (row.jellyfin_id.clone(), row)).collect();
    let known: HashSet<i64> = state.store.franchises().await?.into_iter().map(|row| row.id).collect();
    let mut found = Vec::new();
    for raw in listed {
        let Some(id) = text(raw, "Id") else { continue };
        let (mark, row) = (mark(raw), rows.remove(id));
        if mark.is_none() && row.is_none() {
            continue;
        }
        // A franchise merged into another, or a database started afresh: the anime tells.
        let mut franchise = row.as_ref().map(|row| row.franchise_id).filter(|id| known.contains(id));
        if let (None, Some(aid)) = (franchise, mark.as_deref().and_then(|mark| mark.parse().ok())) {
            franchise = state.store.franchise_of(aid).await?;
        }
        found.push(Ours { id: id.into(), name: text(raw, "Name").unwrap_or_default().into(), franchise, mark, row });
    }
    Ok(found)
}

async fn plan(state: &AppState, client: &JellyfinClient, listed: &Listed) -> Result<Plan, ApiError> {
    let boxsets: Vec<Value> = listed.pages.iter().filter(|(library, _)| library.is_none()).flat_map(|(_, page)| page.clone()).collect();
    let mut ours = ours(state, &boxsets).await?;
    let mut plan = Plan { ours: ours.len(), ..Plan::default() };
    plan.user =
        client.some_user().await.map_err(jellyfin_problem)?.ok_or_else(|| ApiError::bad_request("Jellyfin has no user to ask as"))?;
    let mut taken: HashSet<String> = boxsets.iter().flat_map(names).collect();
    for wanted in wanted(state, listed).await? {
        let Some(at) = ours.iter().position(|one| one.franchise == Some(wanted.franchise_id)) else {
            // Jellyfin would put it in the other's folder, and the two would be one.
            if taken.insert(plain(&wanted.title)) {
                plan.create.push(wanted);
            } else {
                plan.taken.push(wanted.title);
            }
            continue;
        };
        let ours = ours.remove(at);
        let inside: HashSet<String> = client.collection_items(&ours.id, &plan.user).await.map_err(jellyfin_problem)?.into_iter().collect();
        let should: HashSet<&str> = wanted.members.iter().map(|member| member.id.as_str()).collect();
        let placed = ours.row.as_ref().map(|row| row.placed.clone()).unwrap_or_default();
        let remove = placed.into_iter().filter(|id| inside.contains(id) && !should.contains(id.as_str())).collect();
        let add = wanted.members.iter().filter(|member| !inside.contains(&member.id)).cloned().collect();
        // Renamed in Jellyfin since: that name stays.
        let rename = ours.name != wanted.title && ours.row.as_ref().is_some_and(|row| row.name == ours.name);
        plan.update.push(Update { ours, wanted, inside, add, remove, rename });
    }
    plan.delete = ours;
    Ok(plan)
}

/// How Jellyfin and Shokofin are set up for it.
async fn setup(client: &JellyfinClient, listed: &Listed) -> Result<Value, ApiError> {
    let (movies, shows) = client.groups_into_collections().await.map_err(jellyfin_problem)?;
    let config = listed.shokofin().map(|config| {
        let of = |name: &str| text(config, name).map(str::to_string);
        (of("DefaultLibraryStructure"), of("CollectionGrouping"))
    });
    let (structure, collections) = config.unwrap_or_default();
    Ok(json!({
        "groupsMovies": movies,
        "groupsShows": shows,
        "structure": structure,
        // Its collections of shows and films would stand beside Sonoko's.
        "shokofinCollections": collections,
        "blocked": collections.as_deref() == Some("Shared"),
    }))
}

pub async fn preview(State(state): State<AppState>) -> Result<Json<Value>, ApiError> {
    let client = change::jellyfin(&state).await?;
    let listed = artwork::list(&state).await?;
    let plan = plan(&state, &client, &listed).await?;
    let named = |members: &[Member]| members.iter().map(|member| member.name.clone()).collect::<Vec<_>>();
    let names: HashMap<&str, &str> = listed
        .pages
        .iter()
        .flat_map(|(_, page)| page)
        .filter_map(|raw| Some((text(raw, "Id")?, text(raw, "Name").unwrap_or_default())))
        .collect();
    let update: Vec<Value> = plan
        .update
        .iter()
        .filter(|one| one.rename || !one.add.is_empty() || !one.remove.is_empty())
        .map(|one| {
            json!({
                "seriesId": one.wanted.franchise_id,
                "title": one.ours.name,
                "newTitle": one.rename.then_some(&one.wanted.title),
                "add": named(&one.add),
                "remove": one.remove.iter().map(|id| names.get(id.as_str()).copied().unwrap_or_default()).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(Json(json!({
        "setup": setup(&client, &listed).await?,
        "count": plan.ours,
        "create": plan.create.iter().map(|one| json!({ "seriesId": one.franchise_id, "title": one.title, "add": named(&one.members) })).collect::<Vec<_>>(),
        "update": update,
        "delete": plan.delete.iter().map(|one| &one.name).collect::<Vec<_>>(),
        "taken": plan.taken,
    })))
}

/// Gives a collection its main show's poster and backdrop, and follows them until the user gives it others.
async fn pictures(client: &JellyfinClient, row: &mut FranchiseCollection, wanted: &Wanted) -> Result<(), String> {
    let mut kept: Value = serde_json::from_str(&row.pictures_json).unwrap_or_else(|_| json!({}));
    for slot in [Slot::Primary, Slot::Backdrop] {
        let Some((member, tag)) = wanted.members.iter().find_map(|member| Some((member, crate::artwork_keep::tag(&member.raw, slot)?)))
        else {
            continue;
        };
        let from = format!("{}:{tag}", member.id);
        let tag_now = async || -> Result<Option<String>, String> {
            let items = client.items_by_id(std::slice::from_ref(&row.jellyfin_id)).await.map_err(|error| error.to_string())?;
            Ok(items.first().and_then(|item| crate::artwork_keep::tag(item, slot)))
        };
        let known = kept[slot.name()].clone();
        if known.is_object() {
            let now = tag_now().await?;
            if now.is_some() && (known["from"] == from || known["tag"].as_str() != now.as_deref()) {
                continue;
            }
        }
        let Some(image) = client.image(&member.id, slot.kind(), 0, None).await.map_err(|error| error.to_string())? else { continue };
        change::put(client, &row.jellyfin_id, slot, &image.bytes, &image.content_type).await.map_err(|error| error.to_string())?;
        kept[slot.name()] = json!({ "from": from, "tag": tag_now().await? });
    }
    row.pictures_json = kept.to_string();
    Ok(())
}

/// Puts items in a collection and sees that they are there. Jellyfin saves a new or renamed collection more than once, and
/// an add in between can be lost.
async fn hold(client: &JellyfinClient, id: &str, user: &str, items: &[String]) -> Result<(), sonoko_jellyfin::JellyfinError> {
    for wait in [500, 1000, 2000, 4000] {
        let inside: HashSet<String> = client.collection_items(id, user).await?.into_iter().collect();
        let missing: Vec<String> = items.iter().filter(|item| !inside.contains(*item)).cloned().collect();
        if missing.is_empty() {
            return Ok(());
        }
        client.add_to_collection(id, &missing).await?;
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }
    Ok(())
}

#[derive(Default)]
struct Done {
    created: usize,
    updated: usize,
    deleted: usize,
    failed: Vec<String>,
}

async fn apply(state: &AppState, client: &JellyfinClient, plan: Plan) -> Result<Done, sonoko_store::StoreError> {
    let mut done = Done::default();
    // First, as a franchise may take over the name.
    for one in plan.delete {
        match client.delete_collection(&one.id).await {
            Ok(()) => {
                state.store.forget_franchise_collection(&one.id).await?;
                done.deleted += 1;
            }
            Err(error) => done.failed.push(format!("{}: {error}", one.name)),
        }
    }
    let ids = |members: &[Member]| members.iter().map(|member| member.id.clone()).collect::<Vec<_>>();
    for wanted in plan.create {
        let placed = ids(&wanted.members);
        let id = match client.create_collection(&wanted.title).await {
            Ok(id) => id,
            Err(error) => {
                done.failed.push(format!("{}: {error}", wanted.title));
                continue;
            }
        };
        let mut row = FranchiseCollection {
            jellyfin_id: id.clone(),
            franchise_id: wanted.franchise_id,
            name: wanted.title.clone(),
            placed,
            pictures_json: "{}".into(),
        };
        // Known before anything else is asked of it, so it is Sonoko's even if the rest fails.
        state.store.save_franchise_collection(&row).await?;
        done.created += 1;
        let made = async {
            client.label_collection(&id, &wanted.title, MARK, &wanted.anchor.to_string()).await?;
            hold(client, &id, &plan.user, &row.placed).await
        };
        if let Err(error) = made.await {
            done.failed.push(format!("{}: {error}", wanted.title));
        }
        if let Err(error) = pictures(client, &mut row, &wanted).await {
            done.failed.push(format!("{}: {error}", wanted.title));
        }
        state.store.save_franchise_collection(&row).await?;
    }
    for Update { ours, wanted, inside, add, remove, rename } in plan.update {
        let mut row = ours.row.unwrap_or_else(|| FranchiseCollection {
            jellyfin_id: ours.id.clone(),
            name: ours.name.clone(),
            pictures_json: "{}".into(),
            ..FranchiseCollection::default()
        });
        row.franchise_id = wanted.franchise_id;
        let anchor = wanted.anchor.to_string();
        let changes = async {
            if !remove.is_empty() {
                client.remove_from_collection(&ours.id, &remove).await?;
            }
            let relabel = rename || ours.mark.as_deref() != Some(anchor.as_str());
            if relabel {
                client.label_collection(&ours.id, if rename { &wanted.title } else { &ours.name }, MARK, &anchor).await?;
            }
            if relabel || !add.is_empty() {
                let keep = inside.into_iter().filter(|id| !remove.contains(id)).chain(ids(&add)).collect::<Vec<_>>();
                hold(client, &ours.id, &plan.user, &keep).await?;
            }
            Ok::<_, sonoko_jellyfin::JellyfinError>(())
        };
        if let Err(error) = changes.await {
            done.failed.push(format!("{}: {error}", ours.name));
            continue;
        }
        if rename {
            row.name = wanted.title.clone();
        }
        // What the user put in, and Sonoko would have too, stays the user's.
        let (placed, added): (HashSet<String>, HashSet<String>) = (row.placed.iter().cloned().collect(), ids(&add).into_iter().collect());
        row.placed = ids(&wanted.members).into_iter().filter(|id| placed.contains(id) || added.contains(id)).collect();
        if let Err(error) = pictures(client, &mut row, &wanted).await {
            done.failed.push(format!("{}: {error}", ours.name));
        }
        state.store.save_franchise_collection(&row).await?;
        done.updated += usize::from(rename || !add.is_empty() || !remove.is_empty());
    }
    Ok(done)
}

async fn run(state: &AppState, context: &JobContext) -> JobResult {
    let store = |error: sonoko_store::StoreError| JobError::Fail(error.to_string());
    let away = |error: sonoko_jellyfin::JellyfinError| JobError::Retry(format!("Jellyfin: {error}"));
    let away_too = |error: ApiError| JobError::Retry(error.message());
    let by_hand = context.trigger != "scheduled";
    let remove = context.payload["remove"] == true;
    let section = crate::app::stored_section(state, "collections").await.map_err(|error| JobError::Fail(error.message()))?;
    if section["enabled"] != true && !remove {
        return Ok("Franchise collections are off (Settings > Connect > Franchise Collections)".into());
    }
    let Some(client) = crate::jellyfin::stored_client(state).await.map_err(JobError::Fail)? else {
        return Ok("Jellyfin is not set up".into());
    };
    let (scanning, ended) = client.last_scan().await.map_err(away)?;
    if scanning {
        let message = "Jellyfin is scanning. Trying again once it is done";
        return if by_hand { Err(JobError::Retry(message.into())) } else { Ok(message.into()) };
    }
    if !by_hand {
        let checked = state.collections.lock().unwrap_or_else(PoisonError::into_inner);
        if checked.as_ref().is_some_and(|(at, scan)| *scan == ended && at.elapsed() < BETWEEN_SCANS) {
            return Ok("Jellyfin has not scanned since the last sync".into());
        }
    }

    let _one = state.artwork.changing.lock().await;
    if remove {
        let boxsets = client.collections().await.map_err(away)?;
        let delete = ours(state, &boxsets).await.map_err(away_too)?;
        let done = apply(state, &client, Plan { delete, ..Plan::default() }).await.map_err(store)?;
        return said(done, "", &[]);
    }
    let listed = artwork::list(state).await.map_err(away_too)?;
    if listed.pages.iter().all(|(library, page)| library.is_none() || page.is_empty()) {
        return Err(JobError::Fail("Jellyfin has no shows or films in a library Shokofin fills, so nothing was changed".into()));
    }
    let setup = setup(&client, &listed).await.map_err(away_too)?;
    if setup["blocked"] == true {
        return Err(JobError::Fail(
            "Shokofin makes collections for movies and shows itself, so each franchise would have two. Set Collections to Do not create collections in Shokofin's settings first".into(),
        ));
    }
    let plan = plan(state, &client, &listed).await.map_err(away_too)?;
    if !by_hand && plan.delete.len() > MANY && plan.delete.len() * 2 > plan.ours {
        return Err(JobError::Fail(format!(
            "{} of {} collections would be deleted, so nothing was changed. Look at Preview Changes, and press Sync Now if that is right",
            plan.delete.len(),
            plan.ours
        )));
    }
    // Rows of collections deleted in Jellyfin.
    let there: HashSet<&str> = listed.pages.iter().flat_map(|(_, page)| page).filter_map(|raw| text(raw, "Id")).collect();
    for row in state.store.franchise_collections().await.map_err(store)? {
        if !there.contains(row.jellyfin_id.as_str()) {
            state.store.forget_franchise_collection(&row.jellyfin_id).await.map_err(store)?;
        }
    }
    let (taken, kept) = (plan.taken.clone(), plan.update.len());
    let done = apply(state, &client, plan).await.map_err(store)?;
    if done.failed.is_empty() {
        *state.collections.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), ended));
    }
    let total = format!("{} in all", kept + done.created);
    said(done, &total, &taken)
}

fn said(done: Done, total: &str, taken: &[String]) -> JobResult {
    let mut message = format!("{} collections created, {} updated, {} deleted", done.created, done.updated, done.deleted);
    if !total.is_empty() {
        message.push_str(&format!(", {total}"));
    }
    if !taken.is_empty() {
        message.push_str(&format!(". Left out, as another collection has the name: {}", taken.join(", ")));
    }
    if done.failed.is_empty() {
        return Ok(message);
    }
    message.push_str(&format!(". Failed: {}", done.failed.join("; ")));
    if done.created + done.updated + done.deleted == 0 { Err(JobError::Fail(message)) } else { Ok(message) }
}

pub fn register(state: &AppState) {
    let job_state = state.clone();
    state.jobs.register(TASK, Lane::Housekeeping, move |context: JobContext| {
        let state = job_state.clone();
        async move { run(&state, &context).await }
    });
}

pub fn task() -> TaskDef {
    TaskDef {
        name: TASK.into(),
        title: "Sync Franchise Collections".into(),
        interval: Duration::from_secs(5 * 60),
        first_run: FirstRun::After(Duration::from_secs(180)),
        enabled: true,
    }
}
