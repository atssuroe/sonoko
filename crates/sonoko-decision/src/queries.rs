//! Anime search queries (bible, "Building anime queries"): indexers rarely search by ID, so one search becomes a few
//! text queries built from the entry's titles and AniDB numbers, capped at `max_queries_per_search`.

/// What is being searched for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SearchTarget {
    /// The franchise's title (its override when set).
    pub franchise_title: String,
    /// The entry's titles, best first: main romaji, official English, then short titles and synonyms.
    pub entry_titles: Vec<String>,
    /// Search aliases, learned ones first.
    pub aliases: Vec<String>,
    /// `tv`, `web`, `ova`, `tv_special`, `movie`, ...
    pub entry_kind: String,
    /// The entry's main-line season, when it is one.
    pub season_number: Option<i32>,
    /// Regular episodes in the entry, for zero-padding.
    pub entry_episode_count: usize,
    /// Wanted episodes: (number in the entry, absolute number).
    pub episodes: Vec<(i32, Option<i32>)>,
    /// Whether these are specials (AniDB type 2).
    pub specials: bool,
    /// Several episodes, or the entry has finished airing: look for batches too.
    pub want_batch: bool,
    /// The franchise policy says groups tag later seasons (`Title S2 05`).
    pub season_tags: bool,
}

/// The default cap (bible: `max_queries_per_search`).
pub const MAX_QUERIES: usize = 6;

fn pad(number: i32, count: usize) -> String {
    if count >= 100 { format!("{number:03}") } else { format!("{number:02}") }
}

/// A title as indexers search it: punctuation becomes a space (`Dragon Ball Super: Beerus` → `Dragon Ball Super
/// Beerus`, `Re:Zero` → `Re Zero`), apostrophes and degree signs go (`Gintama'` → `Gintama`), and dashes inside words
/// and `&` stay. Indexers match words, and `Super:` is not the word `Super`.
pub fn search_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in title.chars() {
        if c.is_alphanumeric() || c == '&' || c == '-' {
            out.push(c);
        } else if matches!(c, '\'' | '’' | '`' | '°') {
            continue;
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().map(|word| word.trim_matches('-')).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Whether an entry's title is the franchise's title plus a season marker (`Kaiju Gakuen Ni`, `Title 2nd Season`,
/// `Title Season 3 Part 2`). Only then do groups number it on from the franchise (absolute numbers, `S2` tags): an
/// entry with a name of its own (`Dragon Ball Super: Beerus` in `Dragon Ball`) is numbered on its own.
fn continues_franchise(franchise: &str, entry_titles: &[String]) -> bool {
    let franchise = search_title(franchise).to_lowercase();
    if franchise.is_empty() {
        return false;
    }
    let marker = |word: &str| {
        const WORDS: [&str; 12] = ["season", "part", "cour", "final", "the", "second", "third", "fourth", "fifth", "sixth", "ni", "san"];
        const ROMAN: [&str; 9] = ["ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x"];
        let ordinal = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        WORDS.contains(&word)
            || ROMAN.contains(&word)
            || word.chars().all(|c| c.is_ascii_digit())
            || (!ordinal.is_empty()
                && ordinal.chars().all(|c| c.is_ascii_digit())
                && ["st", "nd", "rd", "th"].contains(&&word[ordinal.len()..]))
            || (word.starts_with('s') && word.len() > 1 && word[1..].chars().all(|c| c.is_ascii_digit()))
    };
    entry_titles.iter().take(4).any(|title| {
        let title = search_title(title).to_lowercase();
        title
            .strip_prefix(&franchise)
            .filter(|rest| rest.is_empty() || rest.starts_with(' '))
            .is_some_and(|rest| rest.split_whitespace().all(marker))
    })
}

/// The queries for a target, most useful first, at most `max`.
pub fn build_queries(target: &SearchTarget, max: usize) -> Vec<String> {
    let cleaned: Vec<String> = target
        .aliases
        .iter()
        .take(1)
        .chain(target.entry_titles.iter().take(4))
        .chain(target.aliases.iter().skip(1))
        .map(|title| search_title(title))
        .collect();
    let mut titles: Vec<&str> = Vec::new();
    for title in &cleaned {
        if !title.is_empty() && !titles.iter().any(|have| have.eq_ignore_ascii_case(title)) {
            titles.push(title);
        }
    }
    let franchise_clean = search_title(&target.franchise_title);
    let franchise = franchise_clean.as_str();
    if titles.is_empty() && !franchise.is_empty() {
        titles.push(franchise);
    }
    // Franchise-wide numbering (absolute numbers, season tags, the franchise's specials) only for entries that are a
    // season of the franchise's own show, or with no titles of their own.
    let continues = target.entry_titles.is_empty() || continues_franchise(&target.franchise_title, &target.entry_titles);
    let mut out: Vec<String> = Vec::new();
    let mut push = |query: String| {
        let query = query.split_whitespace().collect::<Vec<_>>().join(" ");
        if !query.is_empty() && !out.iter().any(|have| have.eq_ignore_ascii_case(&query)) {
            out.push(query);
        }
    };

    let special_entry = matches!(target.entry_kind.as_str(), "movie" | "ova" | "tv_special" | "music_video");
    if target.specials || special_entry {
        let word = match target.entry_kind.as_str() {
            "movie" => "movie",
            "ova" => "OVA",
            _ => "special",
        };
        for title in titles.iter().take(2) {
            if special_entry {
                push((*title).to_string());
            }
            push(format!("{title} {word}"));
        }
        if !special_entry && continues && !franchise.eq_ignore_ascii_case(titles.first().copied().unwrap_or("")) {
            push(format!("{franchise} {word}"));
        }
    } else if target.episodes.len() == 1 && !target.want_batch {
        let (number, absolute) = target.episodes[0];
        for title in titles.iter().take(3) {
            push(format!("{title} {}", pad(number, target.entry_episode_count)));
        }
        if let Some(season) = target.season_number.filter(|season| *season > 1 && continues) {
            if let Some(absolute) = absolute.filter(|absolute| *absolute != number) {
                push(format!("{franchise} {}", pad(absolute, target.entry_episode_count.max(usize::try_from(absolute).unwrap_or(0)))));
            }
            if target.season_tags {
                push(format!("{franchise} S{season} {}", pad(number, target.entry_episode_count)));
            }
        }
    } else {
        let first = target.episodes.iter().map(|(number, _)| *number).min().unwrap_or(1);
        let last = target.episodes.iter().map(|(number, _)| *number).max().unwrap_or(target.entry_episode_count.try_into().unwrap_or(1));
        for title in titles.iter().take(2) {
            push(format!("{title} batch"));
            push(format!("{title} {}-{}", pad(first, target.entry_episode_count), pad(last, target.entry_episode_count)));
            push((*title).to_string());
        }
    }
    out.truncate(max);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target() -> SearchTarget {
        SearchTarget {
            franchise_title: "Kaiju Gakuen".into(),
            entry_titles: vec!["Kaiju Gakuen Ni".into(), "Monster School 2".into(), "KG2".into()],
            entry_kind: "tv".into(),
            season_number: Some(2),
            entry_episode_count: 13,
            episodes: vec![(5, Some(17))],
            ..SearchTarget::default()
        }
    }

    #[test]
    fn single_episodes_use_titles_and_the_absolute_number() {
        let queries = build_queries(&target(), MAX_QUERIES);
        assert_eq!(queries, ["Kaiju Gakuen Ni 05", "Monster School 2 05", "KG2 05", "Kaiju Gakuen 17"]);
        let tagged = build_queries(&SearchTarget { season_tags: true, aliases: vec!["Kaiju 2".into()], ..target() }, MAX_QUERIES);
        assert_eq!(tagged, ["Kaiju 2 05", "Kaiju Gakuen Ni 05", "Monster School 2 05", "Kaiju Gakuen 17", "Kaiju Gakuen S2 05"]);
    }

    #[test]
    fn batches_specials_and_the_cap() {
        let batch =
            build_queries(&SearchTarget { episodes: (1..=13).map(|n| (n, None)).collect(), want_batch: true, ..target() }, MAX_QUERIES);
        assert_eq!(
            batch,
            [
                "Kaiju Gakuen Ni batch",
                "Kaiju Gakuen Ni 01-13",
                "Kaiju Gakuen Ni",
                "Monster School 2 batch",
                "Monster School 2 01-13",
                "Monster School 2"
            ]
        );
        let movie = build_queries(
            &SearchTarget { entry_kind: "movie".into(), entry_titles: vec!["Kaiju Gakuen the Movie".into()], ..target() },
            MAX_QUERIES,
        );
        assert_eq!(movie, ["Kaiju Gakuen the Movie", "Kaiju Gakuen the Movie movie"]);
        let special = build_queries(&SearchTarget { specials: true, ..target() }, MAX_QUERIES);
        assert_eq!(special, ["Kaiju Gakuen Ni special", "Monster School 2 special", "Kaiju Gakuen special"]);
        let wide =
            build_queries(&SearchTarget { entry_episode_count: 150, episodes: vec![(105, None)], season_number: Some(1), ..target() }, 2);
        assert_eq!(wide, ["Kaiju Gakuen Ni 105", "Monster School 2 105"]);
    }

    #[test]
    fn titles_lose_their_punctuation() {
        assert_eq!(search_title("Dragon Ball Super: Beerus"), "Dragon Ball Super Beerus");
        assert_eq!(search_title("Re:Zero kara Hajimeru Isekai Seikatsu"), "Re Zero kara Hajimeru Isekai Seikatsu");
        assert_eq!(search_title("Gintama'"), "Gintama");
        assert_eq!(search_title("Kaguya-sama wa Kokurasetai? (2020)"), "Kaguya-sama wa Kokurasetai 2020");
        assert_eq!(search_title("Steins;Gate 0 - "), "Steins Gate 0");
    }

    #[test]
    fn an_entry_with_its_own_name_is_searched_by_it_alone() {
        let beerus = SearchTarget {
            franchise_title: "Dragon Ball".into(),
            entry_titles: vec!["Dragon Ball Super: Beerus".into(), "Dragon Ball Super Beerus".into()],
            entry_kind: "tv".into(),
            season_number: Some(33),
            entry_episode_count: 12,
            episodes: vec![(4, Some(812))],
            season_tags: true,
            ..SearchTarget::default()
        };
        assert_eq!(build_queries(&beerus, MAX_QUERIES), ["Dragon Ball Super Beerus 04"]);
        let whole = build_queries(
            &SearchTarget { episodes: (1..=12).map(|n| (n, None)).collect(), want_batch: true, ..beerus.clone() },
            MAX_QUERIES,
        );
        assert_eq!(whole, ["Dragon Ball Super Beerus batch", "Dragon Ball Super Beerus 01-12", "Dragon Ball Super Beerus"]);
        let specials = build_queries(&SearchTarget { specials: true, ..beerus }, MAX_QUERIES);
        assert_eq!(specials, ["Dragon Ball Super Beerus special"]);
    }

    #[test]
    fn seasons_of_one_show_keep_franchise_numbering() {
        assert!(continues_franchise("Shingeki no Kyojin", &["Shingeki no Kyojin Season 3 Part 2".into()]));
        assert!(continues_franchise("Boku no Hero Academia", &["Boku no Hero Academia 2nd Season".into()]));
        assert!(continues_franchise("Gintama", &["Gintama'".into()]));
        assert!(continues_franchise("Overlord", &["Overlord III".into()]));
        assert!(!continues_franchise("Naruto", &["Naruto: Shippuuden".into()]));
        assert!(!continues_franchise("Dragon Ball", &["Dragon Ball Z".into()]));
    }
}
