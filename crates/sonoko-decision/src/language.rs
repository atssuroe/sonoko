//! The audio-language rule (a franchise's, else the library's): whether a release must have English audio, Japanese
//! audio, or either. Release names are the evidence, so English audio needs a positive sign: a dub or dual-audio term
//! in the name, a dual- or multi-audio tag the parser read, or a group on the dub list. A name with no sign is not
//! taken for a dub, since many subbed releases say nothing about their audio either.

use serde::Serialize;
use sonoko_parser::anime::AnimeRelease;

/// What a franchise (or the library) wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioRule {
    #[default]
    Any,
    /// English audio required: dubs and dual-audio releases.
    English,
    /// Japanese audio: anything but an English-only dub.
    Japanese,
}

impl AudioRule {
    /// `english`, `japanese`, else any.
    pub fn parse(text: &str) -> Self {
        match text.trim().to_ascii_lowercase().as_str() {
            "english" => AudioRule::English,
            "japanese" => AudioRule::Japanese,
            _ => AudioRule::Any,
        }
    }
}

/// The library's default terms. A term is a word or phrase (case ignored), or `/regex/i`.
pub const DEFAULT_DUB_TERMS: [&str; 5] =
    [r"/\bdual[ ._-]?audio\b/i", r"/\bmulti[ ._-]?audio\b/i", r"/\b(eng(lish)?[ ._-]?)?dub(bed|s)?\b/i", "english audio", "eng audio"];

/// What known audio tracks say about a rule: `Some(true)` when the wanted language is among them, `Some(false)` when
/// it is not and every track's language is known, `None` when it cannot be told (no tracks, a track of unknown
/// language, or no rule).
pub fn tracks_verdict(rule: AudioRule, tracks: &[String]) -> Option<bool> {
    let wanted = match rule {
        AudioRule::Any => return None,
        AudioRule::English => "english",
        AudioRule::Japanese => "japanese",
    };
    let tracks: Vec<String> = tracks.iter().map(|track| track_language(track)).collect();
    if tracks.iter().any(|track| track == wanted) {
        return Some(true);
    }
    (!tracks.is_empty() && !tracks.iter().any(|track| track == "unknown")).then_some(false)
}

/// One audio track's language as the rule compares it: `english`, `japanese`, `unknown`, or the name or code given,
/// lower case. Codes come as MediaInfo writes them: `en`, `eng`, `en-US`, `ja-JP`, and so on; a language name
/// (`English`) is read too. Tracks stored before the region was understood (`en-us`) are read again the same way.
pub fn track_language(track: &str) -> String {
    let text = track.trim().to_ascii_lowercase();
    let base = text.split(['-', '_']).next().unwrap_or("");
    match base {
        "en" | "eng" | "english" => "english".into(),
        "ja" | "jpn" | "jp" | "japanese" => "japanese".into(),
        "" | "unk" | "und" | "mis" | "zxx" | "unknown" | "none" => "unknown".into(),
        _ => text,
    }
}

/// Whether the name says it carries Japanese audio as well (dual or multi audio).
pub fn dual_audio(parsed: &AnimeRelease, title: &str) -> bool {
    parsed.audio.iter().any(|audio| audio == "Dual Audio" || audio == "Multi Audio")
        || crate::decide::term_matches(r"/\b(dual|multi)[ ._-]?audio\b/i", title)
}

/// The first sign of English audio in a release, for the rejection or the record: a dub term, a dual-audio tag, or a
/// group on the dub list.
pub fn english_evidence(terms: &[String], groups: &[String], parsed: &AnimeRelease, title: &str) -> Option<String> {
    if let Some(term) = terms.iter().find(|term| crate::decide::term_matches(term, title)) {
        return Some(format!("the term {term}"));
    }
    if dual_audio(parsed, title) {
        return Some("a dual-audio tag".into());
    }
    let group = parsed.group.as_deref()?;
    groups.iter().find(|known| known.eq_ignore_ascii_case(group)).map(|known| format!("the dub group {known}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sonoko_parser::parse_release;

    fn evidence(title: &str) -> Option<String> {
        let terms: Vec<String> = DEFAULT_DUB_TERMS.iter().map(|term| (*term).to_string()).collect();
        english_evidence(&terms, &["DubGroup".to_string()], &parse_release(title).expect("parses"), title)
    }

    #[test]
    fn dub_signs_in_release_names() {
        for title in [
            "[Judas] Kaiju Gakuen - 05 (1080p) [Dual-Audio]",
            "Kaiju.Gakuen.S01E05.1080p.WEB.H264.DUAL.AUDIO-VARYG",
            "[Group] Kaiju Gakuen - 05 [English Dub] [1080p]",
            "Kaiju Gakuen S01E05 1080p Eng Dubbed WEB-DL",
            "[Group] Kaiju Gakuen - 05 (1080p) [Multi-Audio]",
            "[DubGroup] Kaiju Gakuen - 05 (1080p)",
        ] {
            assert!(evidence(title).is_some(), "{title}");
        }
        for title in ["[SubsPlease] Kaiju Gakuen - 05 (1080p) [8E3A3B2C]", "Kaiju.Gakuen.S01E05.1080p.WEB.H264-Dubbie"] {
            assert!(evidence(title).is_none(), "{title}: {:?}", evidence(title));
        }
    }

    #[test]
    fn dual_audio_is_not_dub_only() {
        let dual = "[Judas] Kaiju Gakuen - 05 (1080p) [Dual-Audio]";
        assert!(dual_audio(&parse_release(dual).unwrap(), dual));
        let dub = "[Group] Kaiju Gakuen - 05 [English Dub] [1080p]";
        assert!(!dual_audio(&parse_release(dub).unwrap(), dub));
        assert_eq!(AudioRule::parse("English"), AudioRule::English);
        assert_eq!(AudioRule::parse(""), AudioRule::Any);
    }

    #[test]
    fn track_languages_with_regions_count() {
        for (track, language) in [
            ("en-US", "english"),
            ("en-us", "english"),
            ("eng", "english"),
            ("ja-JP", "japanese"),
            ("jpn", "japanese"),
            ("und", "unknown"),
            ("fr-FR", "fr-fr"),
            ("German", "german"),
        ] {
            assert_eq!(track_language(track), language, "{track}");
        }
        let stored = ["en-us".to_string(), "ja-jp".to_string()];
        assert_eq!(tracks_verdict(AudioRule::English, &stored), Some(true));
        assert_eq!(tracks_verdict(AudioRule::Japanese, &stored), Some(true));
        assert_eq!(tracks_verdict(AudioRule::English, &["ja-jp".to_string()]), Some(false));
    }
}
