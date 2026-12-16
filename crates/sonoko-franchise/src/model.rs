//! The engine's vocabulary: anime kinds, relations, partial dates, policy and overrides.

use std::fmt;

use serde::{Deserialize, Serialize};

/// An AniDB anime type, named as in the mirror (`anidb_anime.type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimeKind {
    TvSeries,
    Web,
    Ova,
    TvSpecial,
    Movie,
    MusicVideo,
    Other,
}

impl AnimeKind {
    pub fn parse(name: &str) -> AnimeKind {
        match name {
            "tv_series" => AnimeKind::TvSeries,
            "web" => AnimeKind::Web,
            "ova" => AnimeKind::Ova,
            "tv_special" => AnimeKind::TvSpecial,
            "movie" => AnimeKind::Movie,
            "music_video" => AnimeKind::MusicVideo,
            _ => AnimeKind::Other,
        }
    }

    /// The default same-day tie-break rank: TV Series 0 … Other 6.
    pub fn default_rank(self) -> u8 {
        self as u8
    }

    /// The entry kind badge (`franchise_entry.kind`).
    pub fn entry_kind(self) -> &'static str {
        match self {
            AnimeKind::TvSeries => "tv",
            AnimeKind::Web => "web",
            AnimeKind::Ova => "ova",
            AnimeKind::TvSpecial => "tv_special",
            AnimeKind::Movie => "movie",
            AnimeKind::MusicVideo => "music_video",
            AnimeKind::Other => "other",
        }
    }
}

/// An AniDB relation, read from the first anime's side: `(a, b, SideStory)` means b is a side story of a.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Sequel,
    Prequel,
    SideStory,
    ParentStory,
    Summary,
    FullStory,
    AlternativeVersion,
    AlternativeSetting,
    SameSetting,
    Character,
    Other,
}

impl Relation {
    /// Parses the mirror's snake-case name; anything unknown is `Other`.
    pub fn parse(name: &str) -> Relation {
        match name {
            "sequel" => Relation::Sequel,
            "prequel" => Relation::Prequel,
            "side_story" => Relation::SideStory,
            "parent_story" => Relation::ParentStory,
            "summary" => Relation::Summary,
            "full_story" => Relation::FullStory,
            "alternative_version" => Relation::AlternativeVersion,
            "alternative_setting" => Relation::AlternativeSetting,
            "same_setting" => Relation::SameSetting,
            "character" => Relation::Character,
            _ => Relation::Other,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Relation::Sequel => "sequel",
            Relation::Prequel => "prequel",
            Relation::SideStory => "side_story",
            Relation::ParentStory => "parent_story",
            Relation::Summary => "summary",
            Relation::FullStory => "full_story",
            Relation::AlternativeVersion => "alternative_version",
            Relation::AlternativeSetting => "alternative_setting",
            Relation::SameSetting => "same_setting",
            Relation::Character => "character",
            Relation::Other => "other",
        }
    }

    /// The same relation read from the other anime's side.
    pub fn reverse(self) -> Relation {
        match self {
            Relation::Sequel => Relation::Prequel,
            Relation::Prequel => Relation::Sequel,
            Relation::SideStory => Relation::ParentStory,
            Relation::ParentStory => Relation::SideStory,
            Relation::Summary => Relation::FullStory,
            Relation::FullStory => Relation::Summary,
            other => other,
        }
    }
}

impl fmt::Display for Relation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A date AniDB may know only partly: `2026`, `2026-10` or `2026-10-05` (`2026-10-??` is read too).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PartialDate {
    pub year: u16,
    pub month: Option<u8>,
    pub day: Option<u8>,
}

impl PartialDate {
    pub fn parse(text: &str) -> Option<PartialDate> {
        let mut parts = text.trim().split('-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next().and_then(|part| part.parse().ok()).filter(|month| (1..=12).contains(month));
        let day = if month.is_some() { parts.next().and_then(|part| part.parse().ok()).filter(|day| (1..=31).contains(day)) } else { None };
        Some(PartialDate { year, month, day })
    }

    /// Whether the day is unknown.
    pub fn is_approx(self) -> bool {
        self.day.is_none()
    }

    /// The first day it could be, as (year, month, day).
    pub fn earliest(self) -> (u16, u8, u8) {
        (self.year, self.month.unwrap_or(1), self.day.unwrap_or(1))
    }

    /// The last day it could be (months are taken as 31 days; only used to compare).
    pub fn latest(self) -> (u16, u8, u8) {
        (self.year, self.month.unwrap_or(12), self.day.unwrap_or(31))
    }
}

/// What the engine needs to know about one cached anime.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimeFacts {
    pub aid: i64,
    pub kind: AnimeKind,
    pub title: String,
    pub start: Option<PartialDate>,
    pub end: Option<PartialDate>,
    /// Regular-episode count, when known.
    pub eps_regular: Option<i64>,
    /// The start date as stored, for display.
    pub start_text: Option<String>,
}

/// A relation row: `(aid, related_aid, relation)` from aid's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationEdge {
    pub aid: i64,
    pub related_aid: i64,
    pub relation: Relation,
}

/// An AniDB episode: type 1 regular, 2 special, 3 credit, 4 trailer, 5 parody, 6 other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EpisodeFacts {
    pub eid: i64,
    pub aid: i64,
    pub ep_type: i64,
    pub number: i64,
}

/// `FranchisePolicy`: global settings, overridable per franchise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Policy {
    pub join_alt_version: bool,
    /// Anime types that can join the main line (OVAs also need `ova_min_eps`).
    pub main_line_types: Vec<AnimeKind>,
    pub ova_min_eps: i64,
    /// Same-day tie-break order, first ranks first.
    pub kind_rank: Vec<AnimeKind>,
    pub side_story_depth: u32,
    pub max_entries: usize,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            join_alt_version: false,
            main_line_types: vec![AnimeKind::TvSeries, AnimeKind::Web, AnimeKind::Ova],
            ova_min_eps: 6,
            kind_rank: vec![
                AnimeKind::TvSeries,
                AnimeKind::Web,
                AnimeKind::Ova,
                AnimeKind::TvSpecial,
                AnimeKind::Movie,
                AnimeKind::MusicVideo,
                AnimeKind::Other,
            ],
            side_story_depth: 1,
            max_entries: 80,
        }
    }
}

impl Policy {
    pub fn rank(&self, kind: AnimeKind) -> usize {
        self.kind_rank.iter().position(|ranked| *ranked == kind).unwrap_or(self.kind_rank.len() + kind.default_rank() as usize)
    }
}

/// A user decision layered on the computed franchise, stored per aid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub id: i64,
    #[serde(default)]
    pub aid: Option<i64>,
    pub action: OverrideAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrideAction {
    /// Place `aid` right after `after_aid`.
    Order { after_aid: i64 },
    /// Put `aid` on the main line, or take it off.
    MainLine { on: bool },
    /// Show `aid` inside `into_aid`'s block.
    MergeDisplay { into_aid: i64 },
    /// Hide `aid` from view and monitoring.
    Hide {},
    /// Keep `aid` in this franchise even when no joining relation reaches it.
    Pin {},
    /// Give `aid` its own franchise. `cuts` are the edges cut when the override was made; they apply to every franchise.
    Detach { cuts: Vec<(i64, i64)> },
    /// Ignore the relation between `aid` and `related_aid`, both ways. Applies to every franchise.
    CutEdge { related_aid: i64 },
    /// Rename the franchise.
    Title { text: String },
}

impl OverrideAction {
    pub fn name(&self) -> &'static str {
        match self {
            OverrideAction::Order { .. } => "order",
            OverrideAction::MainLine { .. } => "main_line",
            OverrideAction::MergeDisplay { .. } => "merge_display",
            OverrideAction::Hide {} => "hide",
            OverrideAction::Pin {} => "pin",
            OverrideAction::Detach { .. } => "detach",
            OverrideAction::CutEdge { .. } => "cut_edge",
            OverrideAction::Title { .. } => "title",
        }
    }

    /// Edges this override removes from every franchise's graph.
    pub fn global_cuts(&self, aid: Option<i64>) -> Vec<(i64, i64)> {
        match (self, aid) {
            (OverrideAction::Detach { cuts }, _) => cuts.clone(),
            (OverrideAction::CutEdge { related_aid }, Some(aid)) => vec![(aid, *related_aid)],
            _ => Vec::new(),
        }
    }
}
