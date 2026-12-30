//! Filling in missing posters, backdrops, logos, thumbs and banners (`docs/artwork.md`, phase 5). Episodes' pictures are
//! `artwork_missing.rs`'s.
//!
//! Only empty places are filled. What Shoko has comes first, then what the sites that are on offer, by the rules of
//! `sonoko_decision::artwork_pick`; nothing is taken for an anime whose TMDB season is uncertain. What is brought in for
//! a franchise in one run is a batch, like a set: one line under Changes, and one undo.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use serde_json::{Value, json};
use sonoko_artwork::{ArtworkClient, Source, SourceError, Title};
use sonoko_decision::artwork_pick::{Candidate, Shape, best};
use sonoko_jobs::{FirstRun, JobContext, JobError, JobResult, Lane, TaskDef};
use sonoko_shoko::ShokoClient;
use sonoko_store::{now, parse_time};

use crate::artwork;
use crate::artwork_change::{self as change, InSet, Place, Slot, shoko_problem};
use crate::artwork_missing::{self, Franchises, lacking_items};
use crate::{ApiError, AppState, artwork_keep, artwork_sources};

pub const TASK: &str = "FillArtwork";
/// When each place was last looked for in vain.
const TRIED: &str = "artworkFillTried";
/// How long the daily run leaves such a place alone.
const AGAIN: time::Duration = time::Duration::days(30);

/// The kinds that are filled, and the setting that has the daily run do so.
const KINDS: [(Slot, &str, Shape); 5] = [
    (Slot::Primary, "fillPosters", Shape::Poster),
    (Slot::Backdrop, "fillBackdrops", Shape::Backdrop),
    (Slot::Logo, "fillLogos", Shape::Logo),
    (Slot::Thumb, "fillThumbs", Shape::Thumb),
    (Slot::Banner, "fillBanners", Shape::Banner),
];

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
        title: "Fill Missing Artwork".into(),
        interval: Duration::from_secs(24 * 60 * 60),
        first_run: FirstRun::After(Duration::from_secs(60 * 60)),
        enabled: true,
    }
}

/// The places looked for in vain (`{item}/{slot}`), and when.
pub(crate) async fn tried(state: &AppState) -> Result<HashMap<String, String>, sonoko_store::StoreError> {
    Ok(state.store.setting(TRIED).await?.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
}

async fn run(state: &AppState, context: &JobContext) -> JobResult {
    let store = |error: sonoko_store::StoreError| JobError::Fail(error.to_string());
    let fail = |error: ApiError| JobError::Fail(error.message());
    let later = |error: ApiError| JobError::Retry(error.message());
    let settings = crate::app::stored_section(state, "artwork").await.map_err(fail)?;
    let asked: Option<Vec<Slot>> = context.payload["slots"].as_array().map(|slots| {
        slots.iter().filter_map(Value::as_str).filter_map(Slot::parse).filter(|slot| KINDS.iter().any(|(kind, ..)| kind == slot)).collect()
    });
    let daily = asked.is_none();
    let slots =
        asked.unwrap_or_else(|| KINDS.iter().filter(|(_, setting, _)| settings[*setting] == true).map(|(slot, ..)| *slot).collect());
    if slots.is_empty() {
        return Ok("No kind of artwork is set to be filled in. Choose them in Settings > General > Artwork".into());
    }
    let jellyfin = change::jellyfin(state).await.map_err(fail)?;
    if jellyfin.last_scan().await.map_err(|error| JobError::Retry(format!("Jellyfin: {error}")))?.0 {
        return Err(JobError::Retry("Jellyfin is scanning. Trying again once it is done".into()));
    }
    let only = context.payload["seriesId"].as_i64();
    let mut tried = tried(state).await.map_err(store)?;
    let lately = |at: Option<&String>| at.and_then(|at| parse_time(at)).is_some_and(|at| time::OffsetDateTime::now_utc() - at < AGAIN);

    // What is missing, by franchise.
    let listed = artwork::list(state).await.map_err(later)?;
    let franchises = Franchises::read(state).await.map_err(store)?;
    let mut lacking: BTreeMap<i64, Vec<(String, Slot)>> = BTreeMap::new();
    let mut present: HashSet<String> = HashSet::new();
    for (_, item, _, missing) in lacking_items(&listed) {
        let franchise = franchises.of(&item);
        for slot in missing {
            let key = format!("{}/{}", item.id, slot.name());
            let wanted = slots.contains(&slot) && !(daily && lately(tried.get(&key)));
            present.insert(key);
            if let Some(franchise) = franchise.filter(|id| wanted && only.is_none_or(|only| only == *id)) {
                lacking.entry(franchise).or_default().push((item.id.clone(), slot));
            }
        }
    }
    // Those filled since, or gone.
    tried.retain(|key, _| present.contains(key));

    let mut filler = Filler {
        state,
        shoko: change::shoko(state).map_err(fail)?,
        sites: artwork_sources::client(state).await.map_err(fail)?,
        language: settings["fillLanguage"].as_str().unwrap_or("en").to_string(),
        off: HashMap::new(),
        given: HashSet::new(),
        at_hand: 0,
    };
    let (mut done, mut vain, mut failed) = (0, 0, 0);
    let mut stopped = None;
    'all: for (franchise, places) in lacking {
        let mut page = match artwork::read_from(state, franchise, &listed).await {
            Ok(page) => page,
            Err(error) => {
                stopped = Some(error.message());
                break;
            }
        };
        artwork_keep::mark(state, &mut page).await.map_err(fail)?;
        let (mut batch, mut filled) = (None, 0);
        for (id, slot) in places {
            // Another item with the same entry had it filled.
            if filler.given.contains(&(id.clone(), slot)) {
                continue;
            }
            match filler.fill(franchise, &page, &id, slot, &mut batch).await {
                Ok(true) => filled += 1,
                Ok(false) => {
                    vain += 1;
                    // A site that couldn't be asked may have one.
                    if filler.off.is_empty() {
                        tried.insert(format!("{id}/{}", slot.name()), now());
                    }
                }
                Err(error) => {
                    tracing::warn!(error = error.message(), item = id, slot = slot.name(), "could not fill in a picture");
                    failed += 1;
                    if done + filled == 0 {
                        // Refused at the first: the key or a server, and the rest would go the same way.
                        filler.close(batch, filled).await.map_err(store)?;
                        stopped = Some(error.message());
                        break 'all;
                    }
                }
            }
        }
        filler.close(batch, filled).await.map_err(store)?;
        if filled > 0 {
            let data = json!({ "releaseTitle": pictures(filled), "items": "", "source": "", "failed": 0 });
            state.store.record_history("artworkChanged", Some(franchise), None, &data.to_string()).await.map_err(store)?;
            state.artwork.forget();
        }
        done += filled;
    }
    artwork_missing::found(state, &filler.given).await.map_err(store)?;
    state.store.set_setting(TRIED, &json!(tried).to_string()).await.map_err(store)?;

    let mut said = format!("Filled in {}", pictures(done));
    if filler.at_hand > 0 {
        // These have no line under Changes, as nothing was chosen.
        said = format!("{said}, {} with what Shoko already had", filler.at_hand);
    }
    if vain > 0 {
        said = format!("{said}. Nothing fitting was found for {vain}");
    }
    if failed > 0 {
        said = format!("{said}. {failed} could not be set");
    }
    for problem in filler.off.values() {
        said = format!("{said}. {problem}");
    }
    match stopped {
        Some(stopped) => Err(JobError::Fail(format!("{said}. Stopped: {stopped}"))),
        None => Ok(said),
    }
}

fn pictures(count: usize) -> String {
    format!("{count} missing picture{}", if count == 1 { "" } else { "s" })
}

struct Filler<'a> {
    state: &'a AppState,
    shoko: std::sync::Arc<ShokoClient>,
    sites: ArtworkClient,
    language: String,
    /// The sites that failed, which aren't asked again in this run, and why.
    off: HashMap<&'static str, String>,
    given: HashSet<(String, Slot)>,
    /// How many needed nothing new: Shoko, or an item with the same entry, had one.
    at_hand: usize,
}

impl Filler<'_> {
    /// Drops a batch nothing was put in.
    async fn close(&self, batch: Option<i64>, filled: usize) -> Result<(), sonoko_store::StoreError> {
        match batch.filter(|_| filled == 0) {
            Some(batch) => self.state.store.delete_artwork_batch(batch).await,
            None => Ok(()),
        }
    }

    /// Fills one place. False when nothing fits it.
    async fn fill(&mut self, franchise: i64, page: &Value, id: &str, slot: Slot, batch: &mut Option<i64>) -> Result<bool, ApiError> {
        let Some(row) = change::rows(page).find(|row| row["id"] == id) else { return Ok(false) };
        // One of its own that was lost is put back by its own check; one with no known entry can't be told apart.
        if !row["own"][slot.name()].is_null() || row["entry"].is_null() || !slot.shared() && row["place"]["main"].is_null() {
            return Ok(false);
        }
        let Some((.., shape)) = KINDS.into_iter().find(|(kind, ..)| *kind == slot) else { return Ok(false) };
        let subject = change::subject(page, id, slot)?;

        // What Shoko has.
        let images = self.shoko.entity_images(&subject.entity).await.map_err(shoko_problem)?.unwrap_or_default();
        let mut held = slot.of(images);
        // A backdrop is only a thumb with the title on it.
        held.retain(|image| slot != Slot::Thumb || image.language_code.is_some());
        let candidates: Vec<Candidate> =
            held.iter().map(|image| Candidate { language: image.language_code.as_deref(), size: image.width.zip(image.height) }).collect();
        // The preferred one is somebody's choice, whatever its language.
        let preferred = held.iter().position(|image| image.preferred && slot.shared()).map(|at| (at, 0));
        let from_shoko = preferred.or_else(|| best(shape, &self.language, &candidates));

        if slot.shared() {
            // Only Jellyfin lacks these: Shoko's is what Shokofin would give at the next refresh, and another item with the
            // same entry shows the same. Anything new would change that one too.
            let mut bytes = match from_shoko {
                Some((at, _)) => change::held(&self.shoko, &held[at].uid).await.map_err(shoko_problem)?,
                None => None,
            };
            let client = change::jellyfin(self.state).await?;
            for twin in &subject.items {
                if bytes.is_some() {
                    break;
                }
                let twin = twin["id"].as_str().unwrap_or_default();
                bytes = client.image(twin, slot.kind(), 0, None).await.map_err(artwork::jellyfin_problem)?.map(|image| image.bytes);
            }
            if let Some(bytes) = bytes {
                let _one = self.state.artwork.changing.lock().await;
                let kind = change::sniff(&bytes).unwrap_or("image/jpeg");
                change::put(&client, id, slot, &bytes, kind).await.map_err(artwork::jellyfin_problem)?;
                self.given.insert((id.into(), slot));
                self.at_hand += 1;
                return Ok(true);
            }
        }

        // Real thumbs come before backdrops that would do for one.
        let ours = from_shoko.filter(|_| !slot.shared()).map(|(at, rank)| (rank, Found::Shoko(held[at].uid.clone())));
        let chosen = match ours {
            Some((0, ours)) if slot != Slot::Thumb => Some((0, ours)),
            ours => {
                let theirs = self.offered(&subject, slot, shape).await?;
                let (first, second) = if slot == Slot::Thumb { (theirs, ours) } else { (ours, theirs) };
                [first, second].into_iter().flatten().min_by_key(|(rank, _)| *rank)
            }
        };

        let (bytes, source, remote_id) = match chosen {
            None => return Ok(false),
            Some((_, Found::Shoko(uid))) => {
                let Some(bytes) = change::held(&self.shoko, &uid).await.map_err(shoko_problem)? else { return Ok(false) };
                (bytes, "Shoko".to_string(), uid)
            }
            Some((_, Found::Site { bytes, source, id })) => (bytes, source, id),
        };
        if change::sniff(&bytes).is_none() {
            return Ok(false);
        }
        let batch = match *batch {
            Some(batch) => batch,
            None => *batch.insert(self.state.store.add_artwork_batch("Missing artwork", "Sonoko", "fill", 0).await?),
        };
        let place = Place { item_id: id.into(), slot, own: !slot.shared() };
        let in_set = InSet { batch, remote_id };
        let answer = change::bring(self.state, franchise, subject, &place, bytes, source, Some(in_set)).await?;
        let failed: HashSet<&str> = answer["failed"].as_array().into_iter().flatten().filter_map(|item| item["id"].as_str()).collect();
        let went = answer["images"].as_object().into_iter().flatten().map(|(id, _)| id).filter(|id| !failed.contains(id.as_str()));
        self.given.extend(went.map(|id| (id.clone(), slot)));
        self.given.insert((id.into(), slot));
        Ok(true)
    }

    /// The best the sites have, fetched. The first site with one in the wanted language ends the search.
    async fn offered(&mut self, subject: &change::Subject, slot: Slot, shape: Shape) -> Result<Option<(u8, Found)>, ApiError> {
        let order = match slot {
            // fanart.tv is made of these.
            Slot::Thumb | Slot::Banner | Slot::Logo => [Source::Fanart, Source::Mediux, Source::Tvdb, Source::Tmdb],
            _ => [Source::Tmdb, Source::Fanart, Source::Mediux, Source::Tvdb],
        };
        let open: Vec<Source> =
            order.into_iter().filter(|site| self.sites.access().has(*site) && !self.off.contains_key(site.key())).collect();
        if open.is_empty() {
            return Ok(None);
        }
        let wanted = artwork_sources::wanted(self.state, &self.shoko, subject, slot).await?;
        let films = wanted.titles.iter().filter(|title| matches!(title, Title::Movie(_))).count();
        let season = wanted.season.as_ref();
        let certain = season.is_none_or(|season| season["certain"] == true);
        // Which of several films it is, or which season, is for someone to say.
        if films > 1 || slot == Slot::Primary && !certain {
            return Ok(None);
        }
        // The show's poster is its first season's look, not a later one's.
        let own_season = slot == Slot::Primary && season.and_then(|season| season["number"].as_i64()).is_some_and(|number| number != 1);
        let mut found: Option<(u8, Source, sonoko_artwork::Image)> = None;
        for site in open {
            let images = match artwork_sources::offered(self.state, &self.sites, site, &wanted.titles, slot).await {
                Ok(images) => images,
                Err(error) => {
                    self.problem(site, &error);
                    continue;
                }
            };
            let images: Vec<_> =
                images.into_iter().filter(|image| (!own_season || image.season.is_some()) && (certain || image.season.is_none())).collect();
            let candidates: Vec<Candidate> =
                images.iter().map(|image| Candidate { language: image.language.as_deref(), size: image.width.zip(image.height) }).collect();
            if let Some((at, rank)) = best(shape, &self.language, &candidates)
                && found.as_ref().is_none_or(|(known, ..)| rank < *known)
            {
                found = Some((rank, site, images[at].clone()));
                if rank == 0 {
                    break;
                }
            }
        }
        let Some((rank, site, image)) = found else { return Ok(None) };
        match self.sites.fetch(site, &image.url).await {
            Ok((bytes, _)) => {
                let source = match &image.creator {
                    Some(creator) => format!("{} ({creator})", site.name()),
                    None => site.name().to_string(),
                };
                Ok(Some((rank, Found::Site { bytes, source, id: format!("{}/{}", site.key(), image.id) })))
            }
            Err(error) => {
                self.problem(site, &error);
                Ok(None)
            }
        }
    }

    fn problem(&mut self, site: Source, error: &SourceError) {
        tracing::warn!(%error, "could not get artwork");
        // One missing title or picture isn't the site's end.
        if !matches!(error, SourceError::Status { status: 400..=499, .. } | SourceError::TooLarge { .. } | SourceError::Decode { .. }) {
            self.off.insert(site.key(), error.to_string());
        }
    }
}

enum Found {
    Shoko(String),
    Site { bytes: Vec<u8>, source: String, id: String },
}
