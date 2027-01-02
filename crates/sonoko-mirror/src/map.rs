//! Shoko's names and shapes turned into the mirror's.

use sonoko_shoko::models::{AnidbAnime, AnidbEpisode, File, ManagedFolder, SeriesRelation, Title};
use sonoko_store::{AnimeRow, EpisodeRow, FileEpisodeRow, FileRow, FolderRow, GroupRow, LocationRow, RelationRow, TitleRow};

/// Shoko's AnimeType name as the mirror's `anidb_anime.type`.
pub fn anime_kind(shoko: &str) -> &'static str {
    match shoko {
        "Movie" => "movie",
        "OVA" => "ova",
        // AnimeType has both names for one value; Newtonsoft may write either.
        "TV" | "TVSeries" => "tv_series",
        "TVSpecial" => "tv_special",
        "Web" => "web",
        "MusicVideo" => "music_video",
        _ => "other",
    }
}

/// Shoko's RelationType name as the mirror's `anidb_relation.type` (the companion plugin's names).
pub fn relation_kind(shoko: &str) -> &'static str {
    match shoko {
        "Sequel" => "sequel",
        "Prequel" => "prequel",
        "SideStory" => "side_story",
        "MainStory" => "parent_story",
        "Summary" => "summary",
        "FullStory" => "full_story",
        "AlternativeVersion" => "alternative_version",
        "AlternativeSetting" => "alternative_setting",
        "SameSetting" => "same_setting",
        "SharedCharacters" => "character",
        _ => "other",
    }
}

/// Shoko's EpisodeType name as AniDB's episode type code: 1 regular, 2 special, 3 credit, 4 trailer, 5 parody, 6 other.
pub fn episode_type(shoko: &str) -> i64 {
    match shoko {
        "Episode" | "Normal" => 1,
        "Special" => 2,
        "Credits" | "ThemeSong" => 3,
        "Trailer" => 4,
        "Parody" => 5,
        _ => 6,
    }
}

/// Shoko's TitleType name in snake case: `TitleCard` → `title_card`.
pub fn title_kind(shoko: &str) -> String {
    let mut out = String::with_capacity(shoko.len() + 2);
    for (index, c) in shoko.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if index > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn title_rows(titles: Option<&Vec<Title>>) -> Vec<TitleRow> {
    let mut rows: Vec<TitleRow> = titles
        .into_iter()
        .flatten()
        .map(|title| TitleRow { kind: title_kind(&title.kind), lang: title.language.clone(), title: title.name.clone() })
        .collect();
    rows.sort();
    rows.dedup();
    rows
}

fn title_in<'a>(titles: Option<&'a Vec<Title>>, language: &str) -> Option<&'a str> {
    let titles: Vec<&Title> = titles.into_iter().flatten().filter(|title| title.language == language).collect();
    titles.iter().find(|title| title.default).or(titles.first()).map(|title| title.name.as_str())
}

pub fn anime_row(anime: &AnidbAnime) -> AnimeRow {
    AnimeRow {
        aid: anime.id,
        kind: anime_kind(&anime.kind).to_string(),
        main_title: anime.title.clone(),
        eps_regular: anime.episode_count,
        start_date: anime.air_date.clone(),
        end_date: anime.end_date.clone(),
        restricted: anime.restricted,
        description: anime.description.clone().filter(|text| !text.is_empty()),
        poster_url: anime.poster.as_ref().map(|poster| poster.route()),
        shoko_series_id: anime.shoko_id,
        titles: title_rows(anime.titles.as_ref()),
    }
}

/// A relation row, or `None` when Shoko left out either AniDB ID.
pub fn relation_row(relation: &SeriesRelation) -> Option<RelationRow> {
    Some(RelationRow {
        aid: relation.ids.anidb?,
        related_aid: relation.related_ids.anidb?,
        kind: relation_kind(&relation.kind).to_string(),
    })
}

pub fn episode_row(episode: &AnidbEpisode) -> EpisodeRow {
    let titles = episode.titles.as_ref();
    EpisodeRow {
        eid: episode.id,
        aid: episode.anime_id,
        ep_type: episode_type(&episode.kind),
        ep_number: episode.episode_number,
        title_en: title_in(titles, "en").map(str::to_string).or_else(|| episode.title.clone()),
        title_romaji: title_in(titles, "x-jat").map(str::to_string),
        air_date: episode.air_date.clone(),
    }
}

pub fn file_row(file: &File) -> FileRow {
    let release = file.release.as_ref();
    let group = release.and_then(|release| release.group.as_ref());
    let episodes = file
        .series_ids
        .iter()
        .flatten()
        .flat_map(|series| {
            series.episode_ids.iter().map(move |episode| FileEpisodeRow {
                eid: episode.anidb,
                aid: series.series_id.anidb,
                // A share of 0 means Shoko recorded none: the file holds the whole episode.
                percent: if episode.percentage.size > 0 { episode.percentage.size.min(100) } else { 100 },
                shoko_episode_id: episode.id,
            })
        })
        .collect();
    FileRow {
        shoko_file_id: file.id,
        size: file.size,
        release_group: group.and_then(|group| group.short_name.clone().or_else(|| group.name.clone())),
        group: group.and_then(|group| {
            let gid = group.id.as_deref()?.parse().ok()?;
            Some(GroupRow { gid, name: group.name.clone(), short_name: group.short_name.clone() })
        }),
        crc32: file.hash("CRC32").map(str::to_string),
        ed2k: file.hash("ED2K").map(str::to_uppercase),
        original_filename: release.and_then(|release| release.original_filename.clone()),
        version: release.and_then(|release| release.version),
        locations: file
            .locations
            .iter()
            .map(|location| LocationRow {
                location_id: location.id,
                managed_folder_id: location.managed_folder_id,
                relative_path: location.relative_path.clone(),
                path: location.absolute_path.clone().unwrap_or_else(|| location.relative_path.clone()),
            })
            .collect(),
        episodes,
    }
}

pub fn folder_row(folder: &ManagedFolder) -> FolderRow {
    FolderRow {
        id: folder.id,
        name: folder.name.clone(),
        path: folder.path.clone(),
        drop_source: folder.is_drop_source(),
        drop_destination: folder.is_drop_destination(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(anime_kind("TV"), "tv_series");
        assert_eq!(anime_kind("TVSeries"), "tv_series");
        assert_eq!(anime_kind("Unknown"), "other");
        assert_eq!(relation_kind("MainStory"), "parent_story");
        assert_eq!(relation_kind("SharedCharacters"), "character");
        assert_eq!(episode_type("Special"), 2);
        assert_eq!(episode_type("Credits"), 3);
        assert_eq!(title_kind("TitleCard"), "title_card");
        assert_eq!(title_kind("KanjiReading"), "kanji_reading");
        assert_eq!(title_kind("None"), "none");
    }
}
