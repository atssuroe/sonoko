//! Choosing a picture on the Artwork page (`docs/artwork.md`, phase 2): what Shoko offers for an entry, making one its
//! preferred image, and undoing that.
//!
//! A choice is kept by Shoko, on the entry behind the item, so Shokofin gives it to Jellyfin at every refresh. Shokofin
//! remembers Shoko's answers for a while, so the same picture is also set straight on every Jellyfin item with that
//! entry, in every library. Undo puts back Shoko's previous preferred image and each item's previous picture.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sonoko_jellyfin::{JellyfinClient, JellyfinError, field};
use sonoko_shoko::models::{ImageEntity, ImageLink, ShokoImage, ShokoImages};
use sonoko_shoko::{ShokoClient, ShokoError};
use sonoko_store::ArtworkChange;

use crate::artwork::{self, jellyfin_problem};
use crate::{ApiError, AppState, artwork_keep, artwork_sources};

/// The largest upload taken.
pub const MAX_UPLOAD: usize = 20 * 1024 * 1024;
/// How long a page that was read still says what a choice made on it changes. Reading one takes every item of the
/// libraries, too much for each choice.
const PAGE_FOR: Duration = Duration::from_secs(15 * 60);
const CHANGES_SHOWN: i64 = 20;
const NOT_ADMIN: &str = "Shoko refused to set the image. The Shoko API key in Settings > Shoko must be an administrator's";

/// When the pictures were last checked, and the end of Jellyfin's last scan then.
type Checked = Option<(Instant, Option<String>)>;

/// The pages as last read, and the lock choices are made under: one at a time, as each reads what it then changes.
#[derive(Clone, Default)]
pub struct ArtworkState {
    pages: Arc<Mutex<HashMap<i64, (Instant, Value)>>>,
    pub(crate) changing: Arc<tokio::sync::Mutex<()>>,
    pub(crate) checked: Arc<Mutex<Checked>>,
}

impl ArtworkState {
    pub fn keep(&self, franchise_id: i64, page: &Value) {
        let mut pages = self.pages.lock().unwrap_or_else(PoisonError::into_inner);
        pages.retain(|_, (at, _)| at.elapsed() < PAGE_FOR);
        pages.insert(franchise_id, (Instant::now(), page.clone()));
    }

    /// Forgets every page, when pictures were changed without them.
    pub(crate) fn forget(&self) {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    fn kept(&self, franchise_id: i64) -> Option<Value> {
        let pages = self.pages.lock().unwrap_or_else(PoisonError::into_inner);
        pages.get(&franchise_id).filter(|(at, _)| at.elapsed() < PAGE_FOR).map(|(_, page)| page.clone())
    }
}

pub(crate) async fn page(state: &AppState, franchise_id: i64) -> Result<Value, ApiError> {
    let mut page = match state.artwork.kept(franchise_id) {
        Some(page) => page,
        None => artwork::read(state, franchise_id).await?,
    };
    artwork_keep::mark(state, &mut page).await?;
    Ok(page)
}

/// A kind of picture that can be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Slot {
    Primary,
    Backdrop,
    Logo,
    Thumb,
    Banner,
    Art,
    Disc,
    /// An episode's one picture: its primary image in Jellyfin, a backdrop in Shoko.
    Still,
}

impl Slot {
    pub const ALL: [Self; 8] = [Self::Primary, Self::Backdrop, Self::Logo, Self::Thumb, Self::Banner, Self::Art, Self::Disc, Self::Still];

    /// Its name in Jellyfin's routes.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Primary | Self::Still => "Primary",
            Self::Backdrop => "Backdrop",
            Self::Logo => "Logo",
            Self::Thumb => "Thumb",
            Self::Banner => "Banner",
            Self::Art => "Art",
            Self::Disc => "Disc",
        }
    }

    /// Its name in Shoko's routes, which is Jellyfin's but for an episode's.
    pub(crate) fn shoko_kind(self) -> &'static str {
        if self == Self::Still { "Backdrop" } else { self.kind() }
    }

    /// Whether Shokofin supplies it, so Shoko's preferred image is what Jellyfin gets. The others Sonoko keeps itself.
    pub fn shared(self) -> bool {
        matches!(self, Self::Primary | Self::Backdrop | Self::Logo | Self::Still)
    }

    /// Whether a type of Jellyfin item has such a picture.
    pub(crate) fn is_of(self, item_type: &str) -> bool {
        match self {
            Self::Still => item_type == "Episode",
            Self::Art => matches!(item_type, "Series" | "Movie" | "BoxSet"),
            Self::Disc => matches!(item_type, "Movie" | "BoxSet"),
            _ => item_type != "Episode",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Backdrop => "backdrop",
            Self::Logo => "logo",
            Self::Thumb => "thumb",
            Self::Banner => "banner",
            Self::Art => "art",
            Self::Disc => "disc",
            Self::Still => "still",
        }
    }

    /// Its name for people.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Primary => "poster",
            Self::Art => "clear art",
            Self::Still => "episode picture",
            slot => slot.name(),
        }
    }

    pub(crate) fn of(self, images: ShokoImages) -> Vec<ShokoImage> {
        match self {
            Self::Primary => images.posters,
            // A thumb is a backdrop, mostly with the title on it.
            Self::Backdrop | Self::Still | Self::Thumb => images.backdrops,
            Self::Logo => images.logos,
            Self::Banner => images.banners,
            Self::Disc => images.discs,
            Self::Art => vec![],
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|slot| slot.name() == name)
    }
}

/// Every item on a page.
pub(crate) fn rows(page: &Value) -> impl Iterator<Item = &Value> {
    let list = |name: &str| page[name].as_array().into_iter().flatten();
    list("shows")
        .flat_map(|show| {
            let seasons = show["seasons"].as_array().into_iter().flatten();
            std::iter::once(show)
                .chain(seasons.flat_map(|season| std::iter::once(season).chain(season["stills"].as_array().into_iter().flatten())))
        })
        .chain(list("movies"))
        .chain(list("collections"))
}

/// An entry as the page writes it, in Shoko's terms.
pub(crate) fn entity(kind: &str, id: &str) -> Option<ImageEntity> {
    let (source, kind) = match kind {
        "shokoSeries" => ("Shoko", "Series"),
        "shokoEpisode" => ("Shoko", "Episode"),
        "tmdbShow" => ("TMDB", "Series"),
        "tmdbSeason" => ("TMDB", "Season"),
        "tmdbEpisode" => ("TMDB", "Episode"),
        "tmdbMovie" => ("TMDB", "Movie"),
        "tmdbCollection" => ("TMDB", "Collection"),
        _ => return None,
    };
    Some(ImageEntity { source, kind, id: id.to_string() })
}

/// What a choice for an item is about: the entry, and every item that has its pictures from it and not one of its own.
pub(crate) struct Subject {
    pub(crate) kind: String,
    pub(crate) id: String,
    pub(crate) entity: ImageEntity,
    pub(crate) items: Vec<Value>,
    /// The item itself, and everything on the page that keeps this kind of picture.
    pub(crate) row: Value,
    pub(crate) places: Vec<Value>,
}

/// `slot`: what the choice is for, as an item only gets the kinds its library keeps.
pub(crate) fn subject(page: &Value, item_id: &str, slot: Slot) -> Result<Subject, ApiError> {
    let row = rows(page).find(|row| row["id"] == item_id).ok_or_else(ApiError::not_found)?;
    let entry = &row["entry"];
    let id = entry["id"].as_str().map(str::to_string).or_else(|| entry["id"].as_i64().map(|id| id.to_string()));
    let (Some(kind), Some(id)) = (entry["kind"].as_str(), id) else {
        return Err(ApiError::bad_request("Sonoko can't tell where this item's pictures come from, so it can't change them"));
    };
    let entity = entity(kind, &id).ok_or_else(|| ApiError::internal("unknown kind of entry"))?;
    let has_slot = |row: &Value| row["slots"].as_array().is_some_and(|slots| slots.iter().any(|name| name == slot.name()));
    if !has_slot(row) {
        return Err(ApiError::bad_request("This Jellyfin library is set not to keep pictures of this kind for this item"));
    }
    let places: Vec<Value> = rows(page).filter(|row| has_slot(row)).cloned().collect();
    let items = places.iter().filter(|row| &row["entry"] == entry && row["own"][slot.name()].is_null()).cloned().collect();
    Ok(Subject { kind: kind.to_string(), id, entity, items, row: row.clone(), places })
}

/// The entry's name that survives a new Shoko (migration 0024).
async fn target(shoko: &ShokoClient, subject: &Subject) -> Result<String, ApiError> {
    let gone = || ApiError::bad_request("Shoko no longer has this entry. Check again");
    let number = || subject.id.parse::<i64>().map_err(|_| gone());
    Ok(match subject.kind.as_str() {
        "shokoSeries" => format!("anidb:{}", shoko.series(number()?).await.map_err(shoko_problem)?.ok_or_else(gone)?.ids.anidb),
        "shokoEpisode" => format!("anidb-ep:{}", shoko.episode_anidb_id(number()?).await.map_err(shoko_problem)?.ok_or_else(gone)?),
        _ => format!("tmdb:{}:{}", subject.entity.kind.to_ascii_lowercase(), subject.id),
    })
}

pub(crate) fn shoko_problem(error: ShokoError) -> ApiError {
    match error {
        ShokoError::Unauthorized { status: 403 } | ShokoError::Status { status: 401 | 403, .. } => ApiError::bad_request(NOT_ADMIN),
        error => ApiError::bad_request(format!("Shoko: {error}")),
    }
}

pub(crate) fn shoko(state: &AppState) -> Result<Arc<ShokoClient>, ApiError> {
    state.shoko.client().ok_or_else(|| ApiError::bad_request("Connect Shoko in Settings > Shoko first"))
}

pub(crate) async fn jellyfin(state: &AppState) -> Result<JellyfinClient, ApiError> {
    crate::jellyfin::stored_client(state)
        .await
        .map_err(ApiError::bad_request)?
        .ok_or_else(|| ApiError::bad_request("Add Jellyfin in Settings > Connect first"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub(crate) item_id: String,
    pub(crate) slot: Slot,
    /// For this item alone, rather than for all that share its entry.
    #[serde(default)]
    pub(crate) own: bool,
}

impl Place {
    fn alone(&self) -> bool {
        self.own || !self.slot.shared()
    }
}

/// An item with a picture of its own keeps it when the shared one changes, so changing that through it would do nothing
/// to be seen.
fn may_share(subject: &Subject, slot: Slot) -> Result<(), ApiError> {
    match subject.row["own"][slot.name()].is_null() {
        true => Ok(()),
        false => Err(ApiError::bad_request("This item has a picture of its own. Go back to the shared picture first")),
    }
}

/// `GET /api/v3/series/{id}/artwork/candidates?itemId=&slot=`: the images Shoko has for an item's slot, the preferred
/// one first.
pub async fn candidates(
    State(state): State<AppState>,
    Path(franchise_id): Path<i64>,
    Query(place): Query<Place>,
) -> Result<Json<Value>, ApiError> {
    let subject = subject(&page(&state, franchise_id).await?, &place.item_id, place.slot)?;
    let shoko = shoko(&state)?;
    let images = shoko.entity_images(&subject.entity).await.map_err(shoko_problem)?.unwrap_or_default();
    let preferred = match place.slot.shared() {
        true => shoko.image_links(&subject.entity, place.slot.shoko_kind()).await.map_err(shoko_problem)?,
        false => vec![],
    };
    let preferred = preferred.into_iter().find(|link| link.is_preferred).map(|link| link.image_id);
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<Value> = place
        .slot
        .of(images)
        .into_iter()
        .filter(|image| seen.insert(image.uid.clone()))
        .map(|image| {
            json!({
                "uid": image.uid,
                "source": image.source_name(),
                "language": image.language_code,
                "width": image.width,
                "height": image.height,
                "available": image.available,
                "preferred": preferred.as_deref() == Some(image.uid.as_str()),
                "url": format!("/MediaCover/shoko/{}", image.uid),
            })
        })
        .collect();
    found.sort_by_key(|image| image["preferred"] != true);
    Ok(Json(json!(found)))
}

/// `GET /MediaCover/shoko/{uid}`: an image Shoko holds, through Sonoko.
pub async fn shoko_image(State(state): State<AppState>, Path(uid): Path<String>, request: Request) -> Response {
    if !crate::ui::may_load_images(&state, request.uri().query(), request.headers(), crate::auth::peer(&request)).await {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(shoko) = state.shoko.client().filter(|_| is_uid(&uid)) else { return StatusCode::NOT_FOUND.into_response() };
    match shoko.image(&format!("api/v3/Image/{uid}")).await {
        Ok(Some((bytes, kind))) if kind.starts_with("image/") => artwork::picture_response(kind, Body::from(bytes)),
        Ok(_) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            tracing::warn!(%error, "could not fetch a picture from Shoko");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

/// Shoko's image IDs are GUIDs.
fn is_uid(text: &str) -> bool {
    text.len() == 36 && text.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// The picture's type by its first bytes, for the ones Shoko and Jellyfin both take.
pub(crate) fn sniff(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Some("image/png"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

/// A chosen picture.
pub(crate) struct Picture {
    pub(crate) uid: String,
    pub(crate) source: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) content_type: String,
    uploaded: bool,
    /// The set it is applied with.
    pub(crate) set: Option<InSet>,
}

/// A picture's place in a set that is applied.
#[derive(Debug, Clone)]
pub(crate) struct InSet {
    pub(crate) batch: i64,
    pub(crate) remote_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    #[serde(flatten)]
    place: Place,
    /// An image Shoko has.
    #[serde(default)]
    uid: String,
    /// Or one from another site.
    #[serde(default)]
    remote: Option<artwork_sources::Remote>,
}

/// `PUT /api/v3/series/{id}/artwork/choice`: makes an image Shoko has (`uid`), or one of another site (`remote`), the one
/// for an item's slot.
pub async fn choose(
    State(state): State<AppState>,
    Path(franchise_id): Path<i64>,
    Json(choice): Json<Choice>,
) -> Result<Json<Value>, ApiError> {
    if let Some(remote) = &choice.remote {
        let subject = subject(&page(&state, franchise_id).await?, &choice.place.item_id, choice.place.slot)?;
        if !choice.place.alone() {
            may_share(&subject, choice.place.slot)?;
        }
        let (bytes, source) = artwork_sources::take(&state, &subject, choice.place.slot, remote).await?;
        return bring(&state, franchise_id, subject, &choice.place, bytes, source, None).await;
    }
    if !is_uid(&choice.uid) {
        return Err(ApiError::bad_request("That isn't an image's ID"));
    }
    let shoko = shoko(&state)?;
    let subject = subject(&page(&state, franchise_id).await?, &choice.place.item_id, choice.place.slot)?;
    if !choice.place.alone() {
        may_share(&subject, choice.place.slot)?;
    }
    // Only an image the entry is offered: what the page showed.
    let images = shoko.entity_images(&subject.entity).await.map_err(shoko_problem)?.unwrap_or_default();
    let offered = choice.place.slot.of(images).into_iter().find(|image| image.uid == choice.uid);
    let offered = offered.ok_or_else(|| ApiError::bad_request("Shoko no longer offers that image. Open the list again"))?;
    let bytes = held(&shoko, &choice.uid).await.map_err(shoko_problem)?;
    let bytes = bytes.ok_or_else(|| ApiError::bad_request("Shoko could not download that image"))?;
    let content_type = sniff(&bytes).map(str::to_string).unwrap_or_else(|| offered.content_type.clone());
    let picture = Picture { uid: choice.uid, source: offered.source_name(), bytes, content_type, uploaded: false, set: None };
    if choice.place.alone() {
        return artwork_keep::apply(&state, franchise_id, subject, choice.place.slot, picture).await;
    }
    apply(&state, &shoko, franchise_id, subject, choice.place.slot, picture).await
}

/// An image's bytes, which Shoko downloads first if it hasn't.
pub(crate) async fn held(shoko: &ShokoClient, uid: &str) -> Result<Option<Vec<u8>>, ShokoError> {
    if let Some(bytes) = shoko.image_bytes(uid).await? {
        return Ok(Some(bytes));
    }
    shoko.download_image(uid).await?;
    shoko.image_bytes(uid).await
}

/// `POST /api/v3/series/{id}/artwork/upload?itemId=&slot=`: uploads a picture (multipart `file`) and chooses it.
pub async fn upload(
    State(state): State<AppState>,
    Path(franchise_id): Path<i64>,
    Query(place): Query<Place>,
    mut form: Multipart,
) -> Result<Json<Value>, ApiError> {
    let mut bytes = None;
    while let Some(part) = form.next_field().await.map_err(|error| ApiError::bad_request(error.to_string()))? {
        if part.name() == Some("file") {
            bytes = Some(part.bytes().await.map_err(|_| ApiError::bad_request("The picture could not be read, or is over 20 MB"))?);
        }
    }
    let bytes = bytes.filter(|bytes| !bytes.is_empty()).ok_or_else(|| ApiError::bad_request("Choose a picture to upload"))?.to_vec();
    if bytes.len() > MAX_UPLOAD {
        return Err(ApiError::bad_request("The picture is over 20 MB"));
    }
    let subject = subject(&page(&state, franchise_id).await?, &place.item_id, place.slot)?;
    bring(&state, franchise_id, subject, &place, bytes, "User".into(), None).await
}

/// Chooses a picture Shoko doesn't have, which it is given first.
pub(crate) async fn bring(
    state: &AppState,
    franchise_id: i64,
    subject: Subject,
    place: &Place,
    bytes: Vec<u8>,
    source: String,
    set: Option<InSet>,
) -> Result<Json<Value>, ApiError> {
    let content_type = sniff(&bytes).ok_or_else(|| ApiError::bad_request("Only JPEG, PNG and WebP pictures can be used"))?;
    if place.alone() {
        // Kept here alone: Shoko has no use for it.
        let picture = Picture { uid: String::new(), source, bytes, content_type: content_type.into(), uploaded: true, set };
        return artwork_keep::apply(state, franchise_id, subject, place.slot, picture).await;
    }
    may_share(&subject, place.slot)?;
    let shoko = shoko(state)?;
    // Asked first: it needs an administrator too, so a refused key leaves no stray image in Shoko.
    shoko.image_links(&subject.entity, place.slot.shoko_kind()).await.map_err(shoko_problem)?;
    let stored = shoko.upload_image(bytes.clone(), content_type).await.map_err(shoko_problem)?;
    let picture = Picture { uid: stored.uid, source, bytes, content_type: content_type.into(), uploaded: true, set };
    apply(state, &shoko, franchise_id, subject, place.slot, picture).await
}

/// An item a change went to, and the picture it had.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Went {
    pub(crate) id: String,
    pub(crate) name: Option<String>,
    pub(crate) kind: String,
    pub(crate) before: Option<Kept>,
}

pub(crate) fn went(change: &ArtworkChange) -> Vec<Went> {
    serde_json::from_str(&change.items_json).unwrap_or_default()
}

/// A picture kept in the config folder's `artwork/`, by the hash of its bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Kept {
    pub(crate) hash: String,
    pub(crate) content_type: String,
}

pub(crate) fn folder(state: &AppState) -> PathBuf {
    PathBuf::from(&state.info.app_data).join("artwork")
}

async fn keep_picture(state: &AppState, bytes: &[u8], content_type: String) -> std::io::Result<Kept> {
    let hash: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    let folder = folder(state);
    tokio::fs::create_dir_all(&folder).await?;
    let file = folder.join(&hash);
    if !tokio::fs::try_exists(&file).await? {
        // Whole or not at all: a file cut short would be put back by undo.
        let part = folder.join(format!("{hash}.part"));
        tokio::fs::write(&part, bytes).await?;
        tokio::fs::rename(&part, &file).await?;
    }
    Ok(Kept { hash, content_type })
}

/// Sets an item's picture, in place of the one it had. A backdrop takes the first one's place and leaves the others.
pub(crate) async fn put(client: &JellyfinClient, id: &str, slot: Slot, bytes: &[u8], content_type: &str) -> Result<(), JellyfinError> {
    let kind = slot.kind();
    let count = if slot == Slot::Backdrop { backdrops(client, id).await? } else { 0 };
    client.set_image(id, kind, bytes, content_type).await?;
    if count > 0 {
        // Jellyfin adds it last. Swapped with the first, the old first is last, and goes.
        client.swap_images(id, kind, count, 0).await?;
        client.delete_image(id, kind, count).await?;
    }
    Ok(())
}

async fn backdrops(client: &JellyfinClient, id: &str) -> Result<usize, JellyfinError> {
    let found = client.items_by_id(&[id.to_string()]).await?;
    let tags = found.first().and_then(|item| field(item, "BackdropImageTags")).and_then(Value::as_array);
    Ok(tags.map_or(0, Vec::len))
}

/// The items a change is about to go to, with the pictures they have now, for undo.
pub(crate) async fn remember(state: &AppState, client: &JellyfinClient, items: &[Value], slot: Slot) -> Result<Vec<Went>, ApiError> {
    let mut went = Vec::new();
    for row in items {
        let id = row["id"].as_str().unwrap_or_default().to_string();
        let before = match client.image(&id, slot.kind(), 0, None).await.map_err(jellyfin_problem)? {
            Some(image) => Some(
                keep_picture(state, &image.bytes, image.content_type)
                    .await
                    .map_err(|error| ApiError::internal(format!("Could not keep the current picture: {error}")))?,
            ),
            None => None,
        };
        let name = row["name"].as_str().map(str::to_string);
        went.push(Went { id, name, kind: row["kind"].as_str().unwrap_or_default().to_string(), before });
    }
    Ok(went)
}

/// Makes an image Shoko holds an entry's preferred one of a slot. `ours`: the entry's own link to it, if it has one.
async fn prefer(shoko: &ShokoClient, entity: &ImageEntity, slot: Slot, uid: &str, ours: Option<&ImageLink>) -> Result<(), ShokoError> {
    match ours {
        Some(link) => shoko.set_link_preferred(link.id, true).await,
        None => shoko.link_preferred_image(entity, slot.shoko_kind(), uid).await,
    }
}

async fn apply(
    state: &AppState,
    shoko: &ShokoClient,
    franchise_id: i64,
    subject: Subject,
    slot: Slot,
    picture: Picture,
) -> Result<Json<Value>, ApiError> {
    let _one = state.artwork.changing.lock().await;
    let client = jellyfin(state).await?;
    let target = target(shoko, &subject).await?;
    let links = shoko.image_links(&subject.entity, slot.shoko_kind()).await.map_err(shoko_problem)?;
    let previous = links.iter().find(|link| link.is_preferred);
    let ours = links.iter().find(|link| link.image_id == picture.uid);

    // Everything undo needs, before anything changes.
    let went = remember(state, &client, &subject.items, slot).await?;
    let change = ArtworkChange {
        franchise_id,
        aid: subject.row["about"].as_i64(),
        target,
        slot: slot.name().into(),
        entry_kind: subject.kind.clone(),
        entry_id: subject.id.clone(),
        uid: picture.uid.clone(),
        source: picture.source.clone(),
        content_type: picture.content_type.clone(),
        // Shoko holds a set's; the many would fill the database.
        data: (picture.uploaded && picture.set.is_none()).then(|| picture.bytes.clone()),
        previous_uid: previous.map(|link| link.image_id.clone()),
        previous_link_json: ours.map(|link| json!({ "enabled": link.is_enabled, "desired": link.is_desired }).to_string()),
        items_json: serde_json::to_string(&went).expect("items serialize"),
        batch: picture.set.as_ref().map(|set| set.batch),
        remote_id: picture.set.map(|set| set.remote_id),
        ..Default::default()
    };
    let id = state.store.add_artwork_change(&change).await?;
    if let Err(error) = prefer(shoko, &subject.entity, slot, &picture.uid, ours).await {
        state.store.delete_artwork_change(id).await?;
        return Err(shoko_problem(error));
    }
    let mut failed = Vec::new();
    for item in &went {
        if let Err(error) = put(&client, &item.id, slot, &picture.bytes, &picture.content_type).await {
            tracing::warn!(%error, item = item.id, "could not set a picture in Jellyfin");
            failed.push(json!({ "id": item.id, "name": item.name, "error": error.to_string() }));
        }
    }
    state.store.set_artwork_change_state(id, "applied").await?;
    record(state, "artworkChanged", id, &change, &went, &failed).await?;
    answer(state, &client, franchise_id, &went, failed).await
}

/// `POST /api/v3/artwork/changes/{id}/undo`: puts back what a change replaced. Only the change standing for its slot, and only
/// while its image is still the preferred one in Shoko, so nothing newer is lost.
pub async fn undo(State(state): State<AppState>, Path(id): Path<i64>) -> Result<Json<Value>, ApiError> {
    let _one = state.artwork.changing.lock().await;
    let change = state.store.artwork_change(id).await?.ok_or_else(ApiError::not_found)?;
    let conflict = |message: &str| Err(ApiError::new(StatusCode::CONFLICT, message));
    if change.state == "undone" {
        return conflict("This was already undone");
    }
    if state.store.standing_artwork_change(&change.target, &change.slot).await? != Some(id) {
        return conflict("A newer picture was chosen since. Undo that one first");
    }
    let slot = Slot::parse(&change.slot).ok_or_else(|| ApiError::internal("unknown slot"))?;
    if change.own {
        return artwork_keep::end(&state, &change, false).await;
    }
    let entity = entity(&change.entry_kind, &change.entry_id).ok_or_else(|| ApiError::internal("unknown kind of entry"))?;
    let shoko = shoko(&state)?;
    let client = jellyfin(&state).await?;
    let links = shoko.image_links(&entity, slot.shoko_kind()).await.map_err(shoko_problem)?;
    let preferred = links.iter().find(|link| link.is_preferred).map(|link| link.image_id.as_str());
    let ours = links.iter().find(|link| link.image_id == change.uid);
    // A change cut off half-way, or an undo that was, may already have Shoko as it was.
    let shoko_done = change.state == "pending" || ours.is_none();
    if preferred != Some(change.uid.as_str()) && !(shoko_done && preferred == change.previous_uid.as_deref()) {
        return conflict("Another image was made the preferred one in Shoko since, so this was left alone");
    }

    if let Some(ours) = ours.filter(|link| link.is_preferred) {
        match change.previous_uid.as_deref() {
            // The same image chosen again: there is nothing to put back in Shoko.
            Some(previous) if previous == change.uid => {}
            Some(previous) => {
                let link = links.iter().find(|link| link.image_id == previous);
                prefer(&shoko, &entity, slot, previous, link).await.map_err(shoko_problem)?;
            }
            None => shoko.set_link_preferred(ours.id, false).await.map_err(shoko_problem)?,
        }
        let before: Option<Value> = change.previous_link_json.as_deref().and_then(|text| serde_json::from_str(text).ok());
        match before {
            // Shokofin would go on offering it, and with nothing preferred it could come first.
            None => shoko.remove_link(ours.id).await.map_err(shoko_problem)?,
            Some(flags) if change.previous_uid.as_deref() != Some(change.uid.as_str()) => {
                let flag = |name: &str| flags[name].as_bool().unwrap_or(true);
                shoko.set_link_flags(ours.id, flag("enabled"), flag("desired")).await.map_err(shoko_problem)?;
            }
            Some(_) => {}
        }
    }

    // One given a picture of its own since keeps it.
    let own: Vec<i64> = state.store.own_artwork().await?.iter().filter(|own| own.slot == change.slot).map(|own| own.id).collect();
    let puts = state.store.artwork_puts().await?;
    let has_own = |item: &Went| puts.iter().any(|put| put.jellyfin_id == item.id && own.contains(&put.change_id));
    let went: Vec<Went> = went(&change).into_iter().filter(|item| !has_own(item)).collect();
    let mut failed = Vec::new();
    for item in &went {
        if let Err(error) = put_back(&state, &client, item, slot).await {
            failed.push(json!({ "id": item.id, "name": item.name, "error": error }));
        }
    }
    state.store.set_artwork_change_state(id, "undone").await?;
    record(&state, "artworkUndone", id, &change, &went, &failed).await?;
    answer(&state, &client, change.franchise_id, &went, failed).await
}

async fn put_back(state: &AppState, client: &JellyfinClient, item: &Went, slot: Slot) -> Result<(), String> {
    let result = match &item.before {
        Some(kept) => {
            let bytes = tokio::fs::read(folder(state).join(&kept.hash)).await.map_err(|_| "The previous picture is no longer kept")?;
            put(client, &item.id, slot, &bytes, &kept.content_type).await
        }
        None => client.delete_image(&item.id, slot.kind(), 0).await,
    };
    match result {
        // A regrouping since then made new items, which get theirs from Shoko.
        Err(JellyfinError::Status { status: 404, .. }) => Ok(()),
        result => result.map_err(|error| error.to_string()),
    }
}

pub(crate) async fn record(
    state: &AppState,
    event: &str,
    id: i64,
    change: &ArtworkChange,
    went: &[Went],
    failed: &[Value],
) -> Result<(), ApiError> {
    // A set is one event, which its job writes.
    if change.batch.is_some() {
        return Ok(());
    }
    let names: Vec<&str> = went.iter().filter_map(|item| item.name.as_deref()).collect();
    let mut title = names.first().copied().unwrap_or(change.target.as_str()).to_string();
    title = format!("{title}: {}", Slot::parse(&change.slot).map_or("picture", Slot::label));
    let data = json!({ "releaseTitle": title, "changeId": id, "slot": change.slot, "items": names.join(", "), "source": change.source,
                       "failed": failed.len() });
    Ok(state.store.record_history(event, Some(change.franchise_id).filter(|id| *id > 0), None, &data.to_string()).await?)
}

/// The changed items' pictures as Jellyfin now has them, also put on the kept page.
pub(crate) async fn answer(
    state: &AppState,
    client: &JellyfinClient,
    franchise_id: i64,
    went: &[Went],
    failed: Vec<Value>,
) -> Result<Json<Value>, ApiError> {
    let ids: Vec<String> = went.iter().map(|item| item.id.clone()).collect();
    let mut images = HashMap::new();
    // The change is made: not being able to show it is no failure of it.
    for item in client.items_by_id(&ids).await.unwrap_or_default() {
        if let Some(id) = field(&item, "Id").and_then(Value::as_str) {
            images.insert(id.to_string(), artwork::images(&item));
        }
    }
    // Which pictures are items' own now, for the whole page.
    let mut own: HashMap<String, Value> = HashMap::new();
    if let Some(mut page) = state.artwork.kept(franchise_id) {
        update(&mut page, "images", &images);
        state.artwork.keep(franchise_id, &page);
        artwork_keep::mark(state, &mut page).await?;
        own.extend(rows(&page).filter_map(|row| Some((row["id"].as_str()?.to_string(), row["own"].clone()))));
    }
    Ok(Json(json!({ "images": images, "own": own, "failed": failed, "changes": changes(state, franchise_id).await? })))
}

/// Writes a field of the page's items, by their IDs.
pub(crate) fn update(value: &mut Value, name: &str, new: &HashMap<String, Value>) {
    match value {
        Value::Array(list) => list.iter_mut().for_each(|value| update(value, name, new)),
        Value::Object(fields) => {
            if let Some(new) = fields.get("id").and_then(Value::as_str).and_then(|id| new.get(id)) {
                fields.insert(name.into(), new.clone());
            }
            for list in ["shows", "seasons", "stills", "movies", "collections"] {
                if let Some(list) = fields.get_mut(list) {
                    update(list, name, new);
                }
            }
        }
        _ => {}
    }
}

/// A franchise's latest changes, for its page.
pub async fn changes(state: &AppState, franchise_id: i64) -> Result<Value, ApiError> {
    let changes = state.store.artwork_changes(franchise_id, CHANGES_SHOWN).await?;
    let mut all: Vec<Value> = changes
        .into_iter()
        .map(|(change, standing)| {
            let items = went(&change);
            let id = change.entry_id.parse::<i64>().ok().filter(|_| change.entry_kind != "tmdbSeason");
            json!({
                "id": change.id,
                "at": change.at,
                "slot": change.slot,
                "entry": { "kind": change.entry_kind, "id": id.map_or_else(|| json!(change.entry_id), |id| json!(id)) },
                "source": change.source,
                "items": items.iter().map(|item| json!({ "id": item.id, "name": item.name, "kind": item.kind })).collect::<Vec<_>>(),
                "state": change.state,
                "canUndo": standing,
                "own": change.own,
            })
        })
        .collect();
    all.extend(state.store.artwork_batches(franchise_id, CHANGES_SHOWN).await?.into_iter().map(|batch| {
        let count: i64 = batch.slots.iter().map(|(_, count)| count).sum();
        json!({
            "batch": batch.id,
            "at": batch.at,
            "label": batch.label,
            "slots": batch.slots.iter().map(|(slot, count)| json!({ "slot": slot, "count": count })).collect::<Vec<_>>(),
            "state": if batch.undone == count { "undone" } else { "applied" },
            "canUndo": batch.standing > 0,
            "follow": batch.follow,
            "fill": batch.fill,
        })
    }));
    all.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    Ok(json!(all))
}

/// Forgets changes older than `before` that no longer stand, and the pictures only they kept. Answers how many changes.
pub async fn prune(state: &AppState, before: &str) -> Result<u64, sonoko_store::StoreError> {
    let _one = state.artwork.changing.lock().await;
    let (removed, lists) = state.store.prune_artwork_changes(before).await?;
    if removed > 0 {
        let kept: std::collections::HashSet<String> = lists
            .iter()
            .flat_map(|list| serde_json::from_str::<Vec<Went>>(list).unwrap_or_default())
            .filter_map(|item| item.before.map(|kept| kept.hash))
            .collect();
        if let Ok(mut files) = tokio::fs::read_dir(folder(state)).await {
            while let Ok(Some(file)) = files.next_entry().await {
                if file.file_name().to_str().is_some_and(|name| !kept.contains(name)) {
                    let _ = tokio::fs::remove_file(file.path()).await;
                }
            }
        }
    }
    Ok(removed)
}
