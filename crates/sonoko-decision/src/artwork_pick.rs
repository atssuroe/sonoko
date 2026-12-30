//! Which of several pictures to take when nobody chooses (`docs/artwork.md`, phase 5). Pure, and the same every time.

/// What a picture is wanted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Poster,
    Backdrop,
    Logo,
    Thumb,
    Banner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate<'a> {
    /// ISO 639-1; none for a picture without words, or when nobody says.
    pub language: Option<&'a str>,
    pub size: Option<(i64, i64)>,
}

/// The language besides the wanted one that anime artwork comes in.
fn second(wanted: &str) -> &'static str {
    if wanted == "ja" { "en" } else { "ja" }
}

/// How good a picture's language is: 0 is best, and none is not to be used. A backdrop is best without words. The others
/// carry the title, or for a poster may.
pub fn language_rank(shape: Shape, language: Option<&str>, wanted: &str) -> Option<u8> {
    let named = language.map(|language| match language {
        language if language == wanted => Some(0),
        language if language == second(wanted) => Some(1),
        _ => None,
    });
    match (shape, named) {
        (_, Some(None)) => None,
        (Shape::Backdrop, None) => Some(0),
        (Shape::Backdrop, Some(rank)) => rank.map(|rank| rank + 1),
        (Shape::Poster, None) => Some(1),
        (Shape::Poster, Some(rank)) => rank.map(|rank| rank * 2),
        (_, None) => Some(2),
        (_, Some(rank)) => rank,
    }
}

/// Whether a picture has the shape and size for it. One of unknown size is given the benefit of the doubt.
fn fits(shape: Shape, size: Option<(i64, i64)>) -> bool {
    let Some((width, height)) = size.filter(|(width, height)| *width > 0 && *height > 0) else { return true };
    let (ratio, least) = match shape {
        Shape::Poster => (Some(2.0 / 3.0), 500),
        Shape::Backdrop => (Some(16.0 / 9.0), 1280),
        Shape::Logo => (None, 300),
        Shape::Thumb => (Some(16.0 / 9.0), 500),
        Shape::Banner => (Some(1000.0 / 185.0), 700),
    };
    width >= least && ratio.is_none_or(|ratio| (width as f64 / height as f64 / ratio - 1.0).abs() <= 0.1)
}

/// The best of a site's pictures, and how good its language is. The first among equals: sites list the best liked first.
pub fn best(shape: Shape, wanted: &str, candidates: &[Candidate]) -> Option<(usize, u8)> {
    let ranked = candidates.iter().enumerate().filter(|(_, candidate)| fits(shape, candidate.size));
    ranked.filter_map(|(at, candidate)| Some((at, language_rank(shape, candidate.language, wanted)?))).min_by_key(|(at, rank)| (*rank, *at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(language: Option<&str>, width: i64, height: i64) -> Candidate<'_> {
        Candidate { language, size: Some((width, height)) }
    }

    #[test]
    fn language_comes_first_then_the_sites_order() {
        let posters = [
            of(Some("de"), 1000, 1500),
            of(Some("ja"), 1000, 1500),
            of(None, 1000, 1500),
            of(Some("en"), 1000, 1500),
            of(Some("en"), 2000, 3000),
        ];
        assert_eq!(best(Shape::Poster, "en", &posters), Some((3, 0)));
        assert_eq!(best(Shape::Poster, "ja", &posters), Some((1, 0)));
        assert_eq!(best(Shape::Poster, "en", &posters[..3]), Some((2, 1)), "no words rather than Japanese ones");
        assert_eq!(best(Shape::Poster, "en", &posters[..1]), None, "a language nobody asked for");
    }

    #[test]
    fn a_backdrop_is_best_without_words_and_a_logo_with() {
        let both = [of(Some("en"), 1920, 1080), of(None, 1920, 1080)];
        assert_eq!(best(Shape::Backdrop, "en", &both), Some((1, 0)));
        assert_eq!(best(Shape::Logo, "en", &both), Some((0, 0)));
        assert_eq!(best(Shape::Thumb, "en", &both), Some((0, 0)));
    }

    #[test]
    fn the_wrong_shape_or_a_small_one_is_not_used() {
        assert_eq!(best(Shape::Poster, "en", &[of(Some("en"), 1920, 1080), of(Some("en"), 300, 450)]), None);
        assert_eq!(best(Shape::Banner, "en", &[of(Some("en"), 1000, 185)]), Some((0, 0)));
        assert_eq!(best(Shape::Banner, "en", &[Candidate { language: Some("en"), size: None }]), Some((0, 0)));
    }
}
