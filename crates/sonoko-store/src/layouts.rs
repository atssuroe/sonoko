//! Alternative layouts of one work (Shoko's rule, `AnimeSeriesService.EpisodeList`): AniDB lists some movies and OVAs
//! both whole and split, such as "Complete Movie" next to "Part 1 of 2" and "Part 2 of 2". Shoko imports either, and
//! when one layout is there the other's episodes are not missing. Sonoko counts them as had too, so it neither shows
//! them as missing nor searches for them.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bpart\s+(\d+)\s+of\s+(\d+)\b").expect("valid"));
/// A stand-in name for the whole work, optionally with a version label: "Complete Movie (Decide Version)".
static WHOLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:Complete\s+(?:Movie|Film|OVA|OAD|ONA|Web|TV\s+Special|Special|Series)|Movie|OVA|OAD|ONA|TV\s+Special)(?:\s*\([^()]*\S\s+Version\))?$",
    )
    .expect("valid")
});
static SYMBOLS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^A-Za-z0-9 ]").expect("valid"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid"));

/// One regular episode of a movie or OVA, with whether files cover it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutEpisode {
    pub eid: i64,
    pub aid: i64,
    /// AniDB's English title for it.
    pub title: Option<String>,
    pub had: bool,
}

/// What a title groups by: the work it names (empty for a whole-work stand-in), and the number of parts it is one of.
fn key(title: &str) -> (String, Option<i64>) {
    let parts = PART.captures(title).and_then(|found| found[2].parse::<i64>().ok()).filter(|count| (1..=100).contains(count));
    let rest = match parts {
        Some(_) => PART.replace(title, "").into_owned(),
        None => title.to_string(),
    };
    let rest = SPACES.replace_all(rest.trim(), " ");
    let rest = rest.trim().trim_end_matches("()").trim();
    if rest.is_empty() || WHOLE.is_match(rest) {
        return (String::new(), parts);
    }
    (SPACES.replace_all(&SYMBOLS.replace_all(rest, ""), " ").trim().to_lowercase(), parts)
}

/// One work's episodes, each with the number of parts of its split (`None` for a whole one).
type Group<'a> = Vec<(&'a LayoutEpisode, Option<i64>)>;

/// The episodes another layout of the same work covers: every episode of a group with a had complete episode, or with
/// all the parts of one split had.
pub fn covered(episodes: &[LayoutEpisode]) -> HashSet<i64> {
    let mut groups: HashMap<(i64, String), Group> = HashMap::new();
    for episode in episodes {
        let (work, parts) = key(episode.title.as_deref().unwrap_or_default());
        groups.entry((episode.aid, work)).or_default().push((episode, parts));
    }
    let mut covered = HashSet::new();
    for members in groups.values() {
        if members.len() < 2 {
            continue;
        }
        let whole = members.iter().any(|(episode, parts)| parts.is_none() && episode.had);
        let mut had_parts: HashMap<i64, i64> = HashMap::new();
        for (episode, parts) in members {
            if let (Some(count), true) = (parts, episode.had) {
                *had_parts.entry(*count).or_default() += 1;
            }
        }
        let split = had_parts.iter().any(|(count, had)| had >= count);
        if whole || split {
            covered.extend(members.iter().map(|(episode, _)| episode.eid));
        }
    }
    covered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(eid: i64, title: &str, had: bool) -> LayoutEpisode {
        LayoutEpisode { eid, aid: 1, title: Some(title.into()), had }
    }

    #[test]
    fn the_complete_movie_covers_its_parts() {
        let episodes = [ep(1, "Complete Movie", true), ep(2, "Part 1 of 2", false), ep(3, "Part 2 of 2", false)];
        assert_eq!(covered(&episodes), HashSet::from([1, 2, 3]));
    }

    #[test]
    fn all_the_parts_cover_the_complete_movie_and_some_do_not() {
        let all = [ep(1, "Complete Movie", false), ep(2, "Part 1 of 2", true), ep(3, "Part 2 of 2", true)];
        assert_eq!(covered(&all), HashSet::from([1, 2, 3]));
        let one = [ep(1, "Complete Movie", false), ep(2, "Part 1 of 2", true), ep(3, "Part 2 of 2", false)];
        assert!(covered(&one).is_empty());
    }

    #[test]
    fn named_works_group_by_name_and_versions_count_as_whole() {
        let episodes = [
            ep(1, "Vampire Hunter D", false),
            ep(2, "Vampire Hunter D (Part 1 of 2)", true),
            ep(3, "Vampire Hunter D (Part 2 of 2)", true),
            ep(4, "Another Story", false),
        ];
        assert_eq!(covered(&episodes), HashSet::from([1, 2, 3]));
        let versions = [ep(1, "Complete Movie (Decide Version)", true), ep(2, "Part 1 of 2", false)];
        assert_eq!(covered(&versions), HashSet::from([1, 2]));
    }

    #[test]
    fn separate_episodes_stay_separate() {
        // An OVA's own episodes are not layouts of one work.
        let episodes = [ep(1, "The Beginning", true), ep(2, "The End", false)];
        assert!(covered(&episodes).is_empty());
        // Nor are two different anime.
        let mut other = ep(2, "Part 1 of 1", false);
        other.aid = 2;
        assert!(covered(&[ep(1, "Complete Movie", true), other]).is_empty());
    }
}
