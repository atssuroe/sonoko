//! The decision engine (bible, "Decision specifications"): every release is parsed, mapped and checked against ten
//! specifications in a fixed order, cheapest first. Each failure is a human-readable reason, shown in interactive
//! search. Among accepted releases, [`sort_best`] picks the best.
//!
//! Pure: the caller gathers a [`Context`] from the store.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use fancy_regex::Regex;
use serde::Serialize;
use serde_json::Value;
use sonoko_parser::anime::{AnimeRelease, parse_release};
use sonoko_parser::quality::QualityModel;

use crate::custom_format::{CustomFormat, Specification};
use crate::map::{Catalog, Mapping, Resolved, map_release};
use crate::profile::{DelayProfile, QualityItem, QualityProfile, ReleaseProfile};
use crate::quality::Source;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Protocol {
    Usenet,
    Torrent,
}

impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Protocol::Usenet => "usenet",
            Protocol::Torrent => "torrent",
        }
    }
}

/// A release as an indexer offers it (bible `ReleaseCandidate`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub guid: String,
    pub title: String,
    /// Bytes; 0 when the indexer did not say.
    pub size: i64,
    pub protocol: Protocol,
    pub indexer_id: i64,
    pub indexer: String,
    /// Prowlarr's priority: lower is preferred.
    pub indexer_priority: i64,
    /// Minutes since it was published.
    pub age_minutes: f64,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    pub download_url: Option<String>,
    pub magnet_url: Option<String>,
    pub info_hash: Option<String>,
    pub info_url: Option<String>,
    pub publish_date: Option<String>,
    pub categories: Vec<i64>,
    pub indexer_flags: i64,
    /// AniDB anime the indexer tagged it with (Anime Tosho), placing it by ID before its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anidb_aid: Option<i64>,
    /// AniDB episode the indexer tagged it with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anidb_eid: Option<i64>,
    /// The languages of its audio tracks, when known from the files themselves (Anime Tosho's MediaInfo): lower case,
    /// `unknown` for a track with none. `None` when not known, and the release name is the only evidence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_languages: Option<Vec<String>>,
}

/// A size range in MB per minute of runtime.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizeRange {
    pub min: f64,
    pub max: Option<f64>,
    pub preferred: f64,
}

/// A file Sonoko already has for an episode.
#[derive(Debug, Clone, PartialEq)]
pub struct ExistingFile {
    pub quality_id: i64,
    pub format_score: i64,
    pub group: Option<String>,
    pub version: u32,
}

/// Something already grabbed or downloading.
#[derive(Debug, Clone, PartialEq)]
pub struct QueuedGrab {
    pub eids: Vec<i64>,
    pub quality_id: i64,
    pub format_score: i64,
}

/// A blocklisted release.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Blocked {
    pub franchise_id: Option<i64>,
    pub guid: Option<String>,
    pub info_hash: Option<String>,
    pub title: Option<String>,
}

/// A release Sonoko already downloaded and Shoko already has (or could not identify).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Downloaded {
    pub eids: Vec<i64>,
    pub guid: Option<String>,
    pub info_hash: Option<String>,
    pub title: String,
}

/// One franchise's rules and state, for deciding on its releases.
#[derive(Debug, Clone)]
pub struct Rules {
    pub franchise_id: i64,
    pub profile: QualityProfile,
    pub release_profiles: Vec<ReleaseProfile>,
    pub delay: DelayProfile,
    pub monitored: HashSet<i64>,
    /// Monitored episodes with no file, by entry (`aid`).
    pub missing_by_entry: HashMap<i64, Vec<i64>>,
    pub existing: HashMap<i64, ExistingFile>,
    /// Runtime in minutes, by episode; missing ones use 24.
    pub runtime: HashMap<i64, f64>,
    /// The franchise's audio-language rule (its own, else the library's).
    pub audio: crate::language::AudioRule,
    /// Release groups whose files in this franchise have English audio (learned from Shoko's media info): English
    /// evidence for this franchise, as the library's dub groups are for all.
    pub english_groups: Vec<String>,
}

/// What every decision shares.
#[derive(Debug, Clone)]
pub struct Context {
    pub catalog: Catalog,
    pub rules: HashMap<i64, Rules>,
    pub formats: Vec<CustomFormat>,
    pub sizes: HashMap<i64, SizeRange>,
    pub blocklist: Vec<Blocked>,
    pub queue: Vec<QueuedGrab>,
    /// Releases that were downloaded before: none is taken a second time for the same episodes, whatever the other
    /// rules make of it. Without this, any disagreement about what the file is worth downloads it at every RSS sync.
    pub downloaded: Vec<Downloaded>,
    /// AniDB group names (and short names), lower-cased → gid.
    pub anidb_groups: HashMap<String, i64>,
    /// `(group, crc32)` of files Shoko has identified, lower-cased.
    pub known_files: HashSet<(String, String)>,
    pub min_seeders: i64,
    /// Usenet retention in days; 0 for none.
    pub retention_days: i64,
    /// Usenet releases younger than this (minutes) wait; 0 for none.
    pub minimum_age_minutes: i64,
    /// Larger releases are rejected (MB); 0 for no limit.
    pub maximum_size_mb: i64,
    pub auto_grab_confidence: f64,
    pub batch_min_coverage: f64,
    /// Automatic searches reject low-confidence mappings; interactive ones only mark them.
    pub automatic: bool,
    /// Terms that mark English audio in a release name (word, phrase or `/regex/i`).
    pub dub_terms: Vec<String>,
    /// Release groups known for English dubs.
    pub dub_groups: Vec<String>,
}

impl Context {
    pub fn new(catalog: Catalog) -> Self {
        Self {
            catalog,
            rules: HashMap::new(),
            formats: Vec::new(),
            sizes: HashMap::new(),
            blocklist: Vec::new(),
            queue: Vec::new(),
            downloaded: Vec::new(),
            anidb_groups: HashMap::new(),
            known_files: HashSet::new(),
            min_seeders: 1,
            retention_days: 0,
            minimum_age_minutes: 0,
            maximum_size_mb: 0,
            auto_grab_confidence: 0.85,
            batch_min_coverage: 0.5,
            automatic: false,
            dub_terms: crate::language::DEFAULT_DUB_TERMS.iter().map(|term| (*term).to_string()).collect(),
            dub_groups: Vec::new(),
        }
    }
}

/// Sonarr's rejection types: a temporary one (a delay) clears by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RejectionType {
    Permanent,
    Temporary,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rejection {
    /// A stable code (Sonarr's `reason`): the UI filters on it.
    pub code: &'static str,
    /// What to tell the user.
    pub reason: String,
    #[serde(rename = "type")]
    pub kind: RejectionType,
}

fn permanent(code: &'static str, reason: impl Into<String>) -> Rejection {
    Rejection { code, reason: reason.into(), kind: RejectionType::Permanent }
}

/// A custom format that matched.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedFormat {
    pub id: i64,
    pub name: String,
}

/// The verdict on one release.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub release: ReleaseInfo,
    pub parsed: Option<AnimeRelease>,
    pub mapping: Option<Mapping>,
    pub quality: QualityModel,
    pub custom_formats: Vec<MatchedFormat>,
    pub custom_format_score: i64,
    pub rejections: Vec<Rejection>,
    /// Mapped below the automatic-grab confidence.
    pub uncertain: bool,
    /// The quality's position in the franchise profile, higher is better (-1: not in it).
    pub quality_rank: i64,
}

impl Decision {
    pub fn approved(&self) -> bool {
        self.rejections.is_empty()
    }

    pub fn temporarily_rejected(&self) -> bool {
        !self.rejections.is_empty() && self.rejections.iter().all(|rejection| rejection.kind == RejectionType::Temporary)
    }
}

/// Decides on one release.
pub fn decide(context: &Context, release: ReleaseInfo) -> Decision {
    let parsed = parse_release(&release.title);
    let quality = parsed.as_ref().map_or_else(|| sonoko_parser::parse_quality(&release.title), |parsed| parsed.quality);
    let mut decision = Decision {
        release,
        parsed,
        mapping: None,
        quality,
        custom_formats: Vec::new(),
        custom_format_score: 0,
        rejections: Vec::new(),
        uncertain: false,
        quality_rank: -1,
    };
    let Some(parsed) = decision.parsed.clone() else {
        decision.rejections.push(permanent("unableToParse", "Unable to parse release"));
        return decision;
    };

    // Mapping first: the franchise decides which rules apply. Prefer a franchise Sonoko has rules for.
    let mut mappings = map_release(&context.catalog, &parsed);
    // Tagged with AniDB IDs: placed by them, unless the title points firmly at another entry.
    if let Some(aid) = decision.release.anidb_aid
        && let Some(mut by_id) = crate::map::map_by_ids(&context.catalog, &parsed, aid, decision.release.anidb_eid)
    {
        if let Some(other) = mappings.first().filter(|other| other.aid != aid && other.confidence >= 0.9) {
            by_id.confidence = by_id.confidence.min(0.6);
            by_id.note = Some(format!("tagged as AniDB anime {aid}, but the title reads as AniDB anime {}", other.aid));
        }
        mappings.retain(|mapping| mapping.aid != aid);
        mappings.insert(0, by_id);
    }
    let mapping = mappings.iter().find(|mapping| context.rules.contains_key(&mapping.franchise_id)).or(mappings.first()).cloned();
    decision.mapping = mapping.clone();
    let Some(mapping) = mapping else {
        decision.rejections.push(permanent("unknownSeries", format!("Unknown series: no franchise matches '{}'", parsed.title_raw)));
        return decision;
    };
    let Some(rules) = context.rules.get(&mapping.franchise_id) else {
        decision.rejections.push(permanent("noQualityProfile", "The franchise has no quality profile"));
        return decision;
    };
    decision.quality_rank = profile_rank(&rules.profile, quality.quality.id().into()).map_or(-1, |rank| rank as i64);
    let (formats, score) = score_formats(context, rules, &decision, &parsed);
    decision.custom_formats = formats;
    decision.custom_format_score = score;

    let checks: [&Check; 12] = [
        &blocklisted,
        &already_downloaded,
        &mapped_to_monitored,
        &already_queued,
        &protocol_and_delay,
        &quality_and_size,
        &release_profiles,
        &seeders_and_retention,
        &minimum_format_score,
        &upgrade_rule,
        &batch_rule,
        &audio_language,
    ];
    for check in checks {
        if let Some(rejection) = check(context, rules, &decision, &parsed, &mapping) {
            decision.rejections.push(rejection);
        }
    }
    decision.uncertain = mapping.confidence < context.auto_grab_confidence;
    decision
}

/// Decides on every release, best first.
pub fn decide_all(context: &Context, releases: Vec<ReleaseInfo>) -> Vec<Decision> {
    let mut decisions: Vec<Decision> = releases.into_iter().map(|release| decide(context, release)).collect();
    sort_best(context, &mut decisions);
    decisions
}

/// One specification: a rejection, or none.
type Check = dyn Fn(&Context, &Rules, &Decision, &AnimeRelease, &Mapping) -> Option<Rejection>;

// ── The ten specifications ──────────────────────────────────────────────────

/// 1. Not on the blocklist (guid, info hash, or exact title within the franchise).
fn blocklisted(context: &Context, _: &Rules, decision: &Decision, _: &AnimeRelease, mapping: &Mapping) -> Option<Rejection> {
    let release = &decision.release;
    let hit = context.blocklist.iter().any(|blocked| {
        blocked.guid.as_deref().is_some_and(|guid| guid == release.guid)
            || blocked.info_hash.as_deref().zip(release.info_hash.as_deref()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            || (blocked.franchise_id.is_none_or(|id| id == mapping.franchise_id)
                && blocked.title.as_deref().is_some_and(|title| title.eq_ignore_ascii_case(&release.title)))
    });
    hit.then(|| permanent("blocklisted", "Release is blocklisted"))
}

/// Never the same release twice for an episode (by guid, info hash or exact title). Picking it by hand still works.
fn already_downloaded(context: &Context, _: &Rules, decision: &Decision, _: &AnimeRelease, mapping: &Mapping) -> Option<Rejection> {
    let release = &decision.release;
    let hit = context.downloaded.iter().filter(|done| done.eids.iter().any(|eid| mapping.eids.contains(eid))).any(|done| {
        done.guid.as_deref().is_some_and(|guid| guid == release.guid)
            || done.info_hash.as_deref().zip(release.info_hash.as_deref()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
            || done.title.eq_ignore_ascii_case(&release.title)
    });
    hit.then(|| permanent("alreadyDownloaded", "Already downloaded for this episode: pick it by hand to download it again"))
}

/// 2. Mapped with enough confidence to at least one monitored episode.
fn mapped_to_monitored(context: &Context, rules: &Rules, _: &Decision, _: &AnimeRelease, mapping: &Mapping) -> Option<Rejection> {
    if mapping.resolved == Resolved::Unplaced {
        return Some(permanent(
            "needsManualMapping",
            format!("Needs manual mapping: {}", mapping.note.as_deref().unwrap_or("its episodes could not be placed")),
        ));
    }
    if mapping.eids.is_empty() {
        return Some(permanent("unknownEpisode", "Could not find the episodes this release contains"));
    }
    if context.automatic && mapping.confidence < context.auto_grab_confidence {
        return Some(permanent(
            "lowMappingConfidence",
            format!(
                "Mapping confidence {:.0}% is below the {:.0}% automatic grabs need",
                mapping.confidence * 100.0,
                context.auto_grab_confidence * 100.0
            ),
        ));
    }
    if !mapping.eids.iter().any(|eid| rules.monitored.contains(eid)) {
        return Some(permanent(
            "episodeNotMonitored",
            if mapping.eids.len() == 1 { "Episode is not monitored" } else { "None of its episodes are monitored" },
        ));
    }
    None
}

/// 3. Not already grabbed or in a client queue for the same episodes at equal or better score.
fn already_queued(context: &Context, rules: &Rules, decision: &Decision, _: &AnimeRelease, mapping: &Mapping) -> Option<Rejection> {
    for queued in &context.queue {
        if !queued.eids.iter().any(|eid| mapping.eids.contains(eid)) {
            continue;
        }
        let queued_rank = profile_rank(&rules.profile, queued.quality_id).map_or(-1, |rank| rank as i64);
        if queued_rank > decision.quality_rank
            || (queued_rank == decision.quality_rank && queued.format_score >= decision.custom_format_score)
        {
            return Some(permanent("alreadyInQueue", "Already in the download queue at equal or better quality"));
        }
    }
    None
}

/// 4. Protocol allowed by the delay profile, and past its delay.
fn protocol_and_delay(context: &Context, rules: &Rules, decision: &Decision, _: &AnimeRelease, _: &Mapping) -> Option<Rejection> {
    let delay = &rules.delay;
    let protocol = decision.release.protocol;
    let (enabled, minutes) = match protocol {
        Protocol::Usenet => (delay.enable_usenet, delay.usenet_delay),
        Protocol::Torrent => (delay.enable_torrent, delay.torrent_delay),
    };
    if !enabled {
        return Some(permanent("protocolDisabled", format!("{} is not enabled in the delay profile", capitalise(protocol.name()))));
    }
    #[allow(clippy::cast_precision_loss)]
    let young = context.minimum_age_minutes as f64 - decision.release.age_minutes;
    if protocol == Protocol::Usenet && context.minimum_age_minutes > 0 && young > 0.0 {
        return Some(Rejection {
            code: "minimumAge",
            reason: format!("Younger than the minimum age of {} min ({young:.0} min left)", context.minimum_age_minutes),
            kind: RejectionType::Temporary,
        });
    }
    if minutes <= 0 {
        return None;
    }
    if delay.bypass_if_highest_quality && highest_allowed(&rules.profile) == Some(decision.quality.quality.id().into()) {
        return None;
    }
    if delay.bypass_if_above_custom_format_score && decision.custom_format_score >= delay.minimum_custom_format_score {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let wait = minutes as f64 - decision.release.age_minutes;
    (wait > 0.0).then(|| Rejection {
        code: "delayed",
        reason: format!(
            "Waiting for a better release: the delay profile holds {} releases for {minutes} min ({wait:.0} min left)",
            protocol.name()
        ),
        kind: RejectionType::Temporary,
    })
}

/// 5. Quality allowed by the profile, and size within the per-minute range for that quality.
fn quality_and_size(context: &Context, rules: &Rules, decision: &Decision, _: &AnimeRelease, mapping: &Mapping) -> Option<Rejection> {
    let id: i64 = decision.quality.quality.id().into();
    if !profile_allows(&rules.profile, id) {
        return Some(permanent(
            "qualityNotWanted",
            format!("{} is not wanted in profile '{}'", decision.quality.quality.name(), rules.profile.name),
        ));
    }
    let size = decision.release.size;
    if size <= 0 {
        return None;
    }
    if context.maximum_size_mb > 0 && size > context.maximum_size_mb * 1_048_576 {
        return Some(permanent(
            "maximumSize",
            format!("{} MB is over the maximum size of {} MB", size / 1_048_576, context.maximum_size_mb),
        ));
    }
    let range = profile_size(&rules.profile, id).or_else(|| context.sizes.get(&id).copied())?;
    let minutes: f64 = mapping.eids.iter().map(|eid| rules.runtime.get(eid).copied().unwrap_or(24.0)).sum::<f64>().max(1.0);
    #[allow(clippy::cast_precision_loss)]
    let megabytes = size as f64 / 1_048_576.0;
    let per_minute = megabytes / minutes;
    if per_minute < range.min {
        return Some(permanent(
            "belowMinimumSize",
            format!(
                "{megabytes:.0} MB is smaller than the minimum of {:.0} MB for {}",
                range.min * minutes,
                decision.quality.quality.name()
            ),
        ));
    }
    if let Some(max) = range.max
        && per_minute > max
    {
        return Some(permanent(
            "aboveMaximumSize",
            format!("{megabytes:.0} MB is larger than the maximum of {:.0} MB for {}", max * minutes, decision.quality.quality.name()),
        ));
    }
    None
}

/// 6. Release profile rules: must contain, must not contain (ignored groups included).
fn release_profiles(_: &Context, rules: &Rules, decision: &Decision, parsed: &AnimeRelease, _: &Mapping) -> Option<Rejection> {
    let title = &decision.release.title;
    for profile in rules.release_profiles.iter().filter(|profile| profile.enabled) {
        if profile.indexer_id != 0 && profile.indexer_id != decision.release.indexer_id {
            continue;
        }
        if !profile.required.is_empty() && !profile.required.iter().any(|term| term_matches(term, title)) {
            return Some(permanent(
                "mustContainMissing",
                format!("Does not contain any of the required terms: {}", profile.required.join(", ")),
            ));
        }
        let group = parsed.group.as_deref().unwrap_or("");
        if let Some(term) =
            profile.ignored.iter().find(|term| term_matches(term, title) || (!group.is_empty() && term.eq_ignore_ascii_case(group)))
        {
            return Some(permanent("mustNotContainPresent", format!("Contains an ignored term: {term}")));
        }
    }
    None
}

/// Check 11, the franchise's audio language: English audio needs a sign of it in the name; Japanese audio refuses
/// an English-only dub.
fn audio_language(context: &Context, rules: &Rules, decision: &Decision, parsed: &AnimeRelease, _: &Mapping) -> Option<Rejection> {
    use crate::language::{AudioRule, dual_audio, english_evidence};
    let title = &decision.release.title;
    let groups: Vec<String> = context.dub_groups.iter().chain(&rules.english_groups).cloned().collect();
    // The audio tracks themselves, when known, outweigh the name. A track of unknown language could be the one
    // wanted, so with one the name decides.
    if let Some(tracks) = decision.release.audio_languages.as_ref() {
        match crate::language::tracks_verdict(rules.audio, tracks) {
            Some(true) => return None,
            Some(false) => {
                let (code, word) = if rules.audio == AudioRule::English {
                    ("audioTracksWithoutEnglish", "English")
                } else {
                    ("audioTracksWithoutJapanese", "Japanese")
                };
                return Some(permanent(
                    code,
                    format!("Its audio tracks are {} (from the files' MediaInfo); this franchise wants {word} audio", tracks.join(", ")),
                ));
            }
            None => {}
        }
    }
    match rules.audio {
        AudioRule::Any => None,
        AudioRule::English => english_evidence(&context.dub_terms, &groups, parsed, title).is_none().then(|| {
            permanent(
                "englishAudioMissing",
                "No sign of English audio: no dub or dual-audio term in the name, and its group is not on the dub list (this franchise wants English audio)",
            )
        }),
        AudioRule::Japanese => {
            let evidence = english_evidence(&context.dub_terms, &groups, parsed, title)?;
            (!dual_audio(parsed, title)).then(|| {
                permanent("englishDubOnly", format!("Looks like an English dub only ({evidence}); this franchise wants Japanese audio"))
            })
        }
    }
}

/// 7. Torrents: enough seeders. Usenet: within retention.
fn seeders_and_retention(context: &Context, _: &Rules, decision: &Decision, _: &AnimeRelease, _: &Mapping) -> Option<Rejection> {
    let release = &decision.release;
    match release.protocol {
        Protocol::Torrent => {
            let seeders = release.seeders.unwrap_or(0);
            (release.seeders.is_some() && seeders < context.min_seeders)
                .then(|| permanent("notEnoughSeeders", format!("Not enough seeders: {seeders}, the minimum is {}", context.min_seeders)))
        }
        Protocol::Usenet => {
            #[allow(clippy::cast_precision_loss)]
            let days = release.age_minutes / 1440.0;
            #[allow(clippy::cast_precision_loss)]
            let limit = context.retention_days as f64;
            (context.retention_days > 0 && days > limit).then(|| {
                permanent("maximumAgeExceeded", format!("Older than the indexer retention: {days:.0} days, retention is {limit} days"))
            })
        }
    }
}

/// 8. Custom format score at or above the profile's minimum.
fn minimum_format_score(_: &Context, rules: &Rules, decision: &Decision, _: &AnimeRelease, _: &Mapping) -> Option<Rejection> {
    let minimum = rules.profile.min_format_score;
    (decision.custom_format_score < minimum).then(|| {
        permanent(
            "belowMinimumCustomFormatScore",
            format!("Custom format score {} is below the profile's minimum of {minimum}", decision.custom_format_score),
        )
    })
}

/// 9. Upgrade rule, for a release of one or a few episodes (batches are judged by rule 10).
fn upgrade_rule(_: &Context, rules: &Rules, decision: &Decision, parsed: &AnimeRelease, mapping: &Mapping) -> Option<Rejection> {
    if is_batch(parsed, mapping) {
        return None;
    }
    let profile = &rules.profile;
    let cutoff = cutoff_rank(profile);
    for eid in &mapping.eids {
        let Some(existing) = rules.existing.get(eid) else { continue };
        let existing_rank = profile_rank(profile, existing.quality_id).map_or(-1, |rank| rank as i64);
        let same_group = existing.group.as_deref().zip(parsed.group.as_deref()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
        let version_bump = same_group && existing_rank == decision.quality_rank && parsed.version > existing.version;
        if version_bump {
            continue;
        }
        if !profile.upgrade_allowed {
            return Some(permanent("diskNotUpgrade", "Existing file is on disk and upgrades are off in the profile"));
        }
        let met_cutoff = existing_rank > cutoff || (existing_rank == cutoff && existing.format_score >= profile.cutoff_format_score);
        if met_cutoff {
            return Some(permanent("diskCutoffMet", "Existing file meets the profile cutoff"));
        }
        let better = decision.quality_rank > existing_rank
            || (decision.quality_rank == existing_rank
                && decision.custom_format_score - existing.format_score >= profile.min_upgrade_format_score.max(1));
        if !better {
            return Some(permanent(
                "diskNotUpgrade",
                "Not an upgrade of the existing file (quality, then custom format score, then version)",
            ));
        }
    }
    None
}

/// 10. Batch rule: covers enough of the entry's monitored missing episodes and replaces no better files.
fn batch_rule(context: &Context, rules: &Rules, decision: &Decision, parsed: &AnimeRelease, mapping: &Mapping) -> Option<Rejection> {
    if !is_batch(parsed, mapping) {
        return None;
    }
    let missing = rules.missing_by_entry.get(&mapping.aid).map_or(&[][..], Vec::as_slice);
    if missing.is_empty() {
        return Some(permanent("batchNothingMissing", "Batch: the entry has no monitored missing episodes"));
    }
    let covered = missing.iter().filter(|eid| mapping.eids.contains(eid)).count();
    #[allow(clippy::cast_precision_loss)]
    let coverage = covered as f64 / missing.len() as f64;
    if coverage < context.batch_min_coverage {
        return Some(permanent(
            "batchLowCoverage",
            format!(
                "Batch covers {covered} of {} missing episodes ({:.0}%), below the {:.0}% needed",
                missing.len(),
                coverage * 100.0,
                context.batch_min_coverage * 100.0
            ),
        ));
    }
    let replaces_better = mapping.eids.iter().filter_map(|eid| rules.existing.get(eid)).any(|existing| {
        let rank = profile_rank(&rules.profile, existing.quality_id).map_or(-1, |rank| rank as i64);
        rank > decision.quality_rank || (rank == decision.quality_rank && existing.format_score > decision.custom_format_score)
    });
    replaces_better.then(|| permanent("batchReplacesBetter", "Batch would replace existing files of better quality"))
}

fn is_batch(parsed: &AnimeRelease, mapping: &Mapping) -> bool {
    parsed.batch || mapping.resolved == Resolved::Batch || mapping.eids.len() > 2
}

// ── Best release ────────────────────────────────────────────────────────────

/// Accepted first, then quality → custom format score → protocol preference → indexer priority → seeders (torrent)
/// or age (usenet, newer first) → size closest to the quality's preferred size.
pub fn sort_best(context: &Context, decisions: &mut [Decision]) {
    let key = |decision: &Decision| {
        let rules = decision.mapping.as_ref().and_then(|mapping| context.rules.get(&mapping.franchise_id));
        let preferred = rules.is_some_and(|rules| rules.delay.preferred_protocol == decision.release.protocol.name());
        let size_distance = rules.and_then(|rules| {
            let id: i64 = decision.quality.quality.id().into();
            let range = profile_size(&rules.profile, id).or_else(|| context.sizes.get(&id).copied())?;
            let minutes: f64 =
                decision.mapping.as_ref()?.eids.iter().map(|eid| rules.runtime.get(eid).copied().unwrap_or(24.0)).sum::<f64>().max(1.0);
            #[allow(clippy::cast_precision_loss)]
            let per_minute = decision.release.size as f64 / 1_048_576.0 / minutes;
            Some((per_minute - range.preferred).abs())
        });
        (
            decision.approved(),
            decision.temporarily_rejected(),
            decision.quality_rank,
            decision.custom_format_score,
            preferred,
            size_distance,
        )
    };
    decisions.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        kb.0.cmp(&ka.0)
            .then(kb.1.cmp(&ka.1))
            .then(kb.2.cmp(&ka.2))
            .then(kb.3.cmp(&ka.3))
            .then(kb.4.cmp(&ka.4))
            .then(a.release.indexer_priority.cmp(&b.release.indexer_priority))
            .then_with(|| match (a.release.protocol, b.release.protocol) {
                (Protocol::Torrent, Protocol::Torrent) => b.release.seeders.unwrap_or(0).cmp(&a.release.seeders.unwrap_or(0)),
                _ => a.release.age_minutes.total_cmp(&b.release.age_minutes),
            })
            .then_with(|| match (ka.5, kb.5) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                _ => Ordering::Equal,
            })
    });
}

// ── Profiles ────────────────────────────────────────────────────────────────

/// The position of the top-level profile item holding a quality (or a group, by its ID). Later is better.
pub fn profile_rank(profile: &QualityProfile, id: i64) -> Option<usize> {
    profile.items.iter().position(|item| item.id == id && item.quality.is_none() || item_holds(item, id))
}

fn item_holds(item: &QualityItem, id: i64) -> bool {
    match &item.quality {
        Some(quality) => quality.id == id,
        None => item.items.iter().any(|inner| inner.quality.as_ref().is_some_and(|quality| quality.id == id)),
    }
}

fn find_item(profile: &QualityProfile, id: i64) -> Option<&QualityItem> {
    profile
        .items
        .iter()
        .flat_map(|item| std::iter::once(item).chain(item.items.iter()))
        .find(|item| item.quality.as_ref().is_some_and(|quality| quality.id == id))
}

pub fn profile_allows(profile: &QualityProfile, id: i64) -> bool {
    profile.items.iter().any(|item| item.allowed && item_holds(item, id))
}

fn highest_allowed(profile: &QualityProfile) -> Option<i64> {
    let item = profile.items.iter().rev().find(|item| item.allowed)?;
    match &item.quality {
        Some(quality) => Some(quality.id),
        None => item.items.iter().rev().find_map(|inner| inner.quality.as_ref().map(|quality| quality.id)),
    }
}

fn cutoff_rank(profile: &QualityProfile) -> i64 {
    profile
        .items
        .iter()
        .position(|item| item.id == profile.cutoff && item.quality.is_none() || item_holds(item, profile.cutoff))
        .map_or(i64::MAX, |rank| rank as i64)
}

/// A size range the profile sets for a quality, when it sets one.
fn profile_size(profile: &QualityProfile, id: i64) -> Option<SizeRange> {
    let item = find_item(profile, id)?;
    let min = item.min_size?;
    Some(SizeRange { min, max: item.max_size, preferred: item.preferred_size.unwrap_or(min) })
}

// ── Custom formats ──────────────────────────────────────────────────────────

/// The formats a release matches, and its score in the franchise's profile.
fn score_formats(context: &Context, rules: &Rules, decision: &Decision, parsed: &AnimeRelease) -> (Vec<MatchedFormat>, i64) {
    let mut matched = Vec::new();
    let mut score = 0;
    for format in &context.formats {
        if format_matches(context, format, decision, parsed) {
            score += rules.profile.format_items.iter().find(|item| item.format == format.id).map_or(0, |item| item.score);
            matched.push(MatchedFormat { id: format.id, name: format.name.clone() });
        }
    }
    (matched, score)
}

/// The custom format score a franchise gives a name: a release taken before, or a file in the library. So that an
/// upgrade is measured against what the file there would score, not against nothing.
pub fn score_of_name(context: &Context, rules: &Rules, name: &str, size: i64) -> i64 {
    let Some(parsed) = parse_release(name) else { return 0 };
    let decision = Decision {
        release: ReleaseInfo {
            guid: String::new(),
            title: name.to_string(),
            size,
            protocol: Protocol::Torrent,
            indexer_id: 0,
            indexer: String::new(),
            indexer_priority: 0,
            age_minutes: 0.0,
            seeders: None,
            leechers: None,
            download_url: None,
            magnet_url: None,
            info_hash: None,
            info_url: None,
            publish_date: None,
            categories: Vec::new(),
            indexer_flags: 0,
            anidb_aid: None,
            anidb_eid: None,
            audio_languages: None,
        },
        quality: parsed.quality,
        parsed: Some(parsed.clone()),
        mapping: None,
        custom_formats: Vec::new(),
        custom_format_score: 0,
        rejections: Vec::new(),
        uncertain: false,
        quality_rank: -1,
    };
    score_formats(context, rules, &decision, &parsed).1
}

/// Sonarr's rule: within each kind of condition, every required one must match, and when any are optional at least
/// one of those must match.
pub fn format_matches(context: &Context, format: &CustomFormat, decision: &Decision, parsed: &AnimeRelease) -> bool {
    if format.specifications.is_empty() {
        return false;
    }
    let mut kinds: Vec<&str> = format.specifications.iter().map(|spec| spec.implementation.as_str()).collect();
    kinds.dedup();
    kinds.sort_unstable();
    kinds.dedup();
    kinds.into_iter().all(|kind| {
        let specs: Vec<&Specification> = format.specifications.iter().filter(|spec| spec.implementation == kind).collect();
        let results: Vec<(bool, bool)> =
            specs.iter().map(|spec| (spec.required, spec_matches(context, spec, decision, parsed) != spec.negate)).collect();
        results.iter().filter(|(required, _)| *required).all(|(_, ok)| *ok)
            && (results.iter().all(|(required, _)| *required) || results.iter().any(|(required, ok)| !*required && *ok))
    })
}

fn field_i64(spec: &Specification, name: &str) -> Option<i64> {
    match spec.fields.get(name)? {
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().map(|value| value as i64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn field_f64(spec: &Specification, name: &str) -> Option<f64> {
    match spec.fields.get(name)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn regex_matches(pattern: &str, text: &str) -> bool {
    Regex::new(&format!("(?i){pattern}")).ok().is_some_and(|regex| regex.is_match(text).unwrap_or(false))
}

fn spec_matches(context: &Context, spec: &Specification, decision: &Decision, parsed: &AnimeRelease) -> bool {
    let value_text = || spec.fields.get("value").and_then(Value::as_str).unwrap_or("");
    match spec.implementation.as_str() {
        "ReleaseTitleSpecification" => regex_matches(value_text(), &decision.release.title),
        "ReleaseGroupSpecification" => parsed.group.as_deref().is_some_and(|group| regex_matches(value_text(), group)),
        "SourceSpecification" => {
            let wanted = field_i64(spec, "value").and_then(|index| Source::ALL.get(usize::try_from(index).ok()?).copied());
            wanted.is_some_and(|wanted| source_index(decision.quality) == Source::ALL.iter().position(|source| *source == wanted))
        }
        "ResolutionSpecification" => {
            field_i64(spec, "value").is_some_and(|wanted| i64::from(decision.quality.quality.resolution()) == wanted)
        }
        "SizeSpecification" => {
            #[allow(clippy::cast_precision_loss)]
            let gigabytes = decision.release.size as f64 / 1_073_741_824.0;
            let min = field_f64(spec, "min").unwrap_or(0.0);
            let max = field_f64(spec, "max").unwrap_or(f64::MAX);
            gigabytes > min && gigabytes <= max
        }
        "ReleaseTypeSpecification" => {
            let kind = match decision.mapping.as_ref().map_or(0, |mapping| mapping.eids.len()) {
                _ if parsed.batch => 3,
                0 => 0,
                1 => 1,
                _ => 2,
            };
            field_i64(spec, "value") == Some(kind)
        }
        "LanguageSpecification" => {
            let wanted = field_i64(spec, "value").unwrap_or(0);
            let languages = languages(parsed, &decision.release.title);
            let except = spec.fields.get("exceptLanguage").and_then(Value::as_bool).unwrap_or(false);
            // -2 is "Original": Japanese for anime.
            let wanted = if wanted == -2 { 8 } else { wanted };
            if except { !languages.contains(&wanted) } else { languages.contains(&wanted) }
        }
        "IndexerFlagSpecification" => field_i64(spec, "value").is_some_and(|flag| decision.release.indexer_flags & flag != 0),
        "AnidbGroupSpecification" => {
            let gid = parsed.group.as_deref().and_then(|group| context.anidb_groups.get(&group.to_lowercase()));
            let wanted: Vec<i64> = match spec.fields.get("value") {
                Some(Value::Array(items)) => {
                    items.iter().filter_map(|item| item.as_i64().or_else(|| item.as_str()?.trim().parse().ok())).collect()
                }
                Some(Value::String(text)) => text.split(',').filter_map(|part| part.trim().parse().ok()).collect(),
                _ => Vec::new(),
            };
            gid.is_some_and(|gid| wanted.contains(gid))
        }
        "GroupCrcKnownSpecification" => parsed
            .group
            .as_deref()
            .zip(parsed.crc32.as_deref())
            .is_some_and(|(group, crc)| context.known_files.contains(&(group.to_lowercase(), crc.to_lowercase()))),
        _ => false,
    }
}

fn source_index(quality: QualityModel) -> Option<usize> {
    use sonoko_parser::quality::QualitySource as Q;
    let source = match quality.quality.source() {
        Q::Unknown => Source::Unknown,
        Q::Television => Source::Television,
        Q::TelevisionRaw => Source::TelevisionRaw,
        Q::Web => Source::Web,
        Q::WebRip => Source::WebRip,
        Q::Dvd => Source::Dvd,
        Q::Bluray => Source::Bluray,
        Q::BlurayRaw => Source::BlurayRaw,
    };
    Source::ALL.iter().position(|known| *known == source)
}

/// Sonarr language IDs a release carries: Japanese audio unless it says it is dubbed; English too when dual audio
/// or a dub.
pub fn languages(parsed: &AnimeRelease, title: &str) -> Vec<i64> {
    let lower = title.to_lowercase();
    let dub = lower.contains("dub") && !lower.contains("dubbed by fans");
    let dual = parsed.audio.iter().any(|audio| audio == "Dual Audio" || audio == "Multi Audio");
    let mut out = Vec::new();
    if !dub || dual {
        out.push(8);
    }
    if dub || dual {
        out.push(1);
    }
    out
}

/// A release-profile term: a word or phrase (case ignored), or `/regex/i`.
pub(crate) fn term_matches(term: &str, title: &str) -> bool {
    if let Some(inner) = term.strip_prefix('/') {
        let (pattern, flags) = inner.rsplit_once('/').unwrap_or((inner, ""));
        let pattern = if flags.contains('i') { format!("(?i){pattern}") } else { pattern.to_string() };
        return Regex::new(&pattern).ok().is_some_and(|regex| regex.is_match(title).unwrap_or(false));
    }
    title.to_lowercase().contains(&term.to_lowercase())
}

fn capitalise(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}
