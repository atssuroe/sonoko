//! Torrent RSS feeds: an RSS 2.0 channel whose items are releases, such as Nyaa's, SubsPlease's or Anime Tosho's
//! feeds, or a private tracker's (whose feed address carries a passkey). Each item becomes a [`FeedItem`]: its title,
//! where to get the torrent (a `.torrent` link or a magnet link), and what the feed says about it (size, seeders, info
//! hash, date).
//!
//! Feeds differ only in where they put things:
//! - the `.torrent` is an `<enclosure type="application/x-bittorrent">`, or the `<link>` (Nyaa: `/download/1.torrent`;
//!   SubsPlease's torrent feed: a Nyaa page ending `/torrent`);
//! - a magnet link is the `<link>` (SubsPlease) or an enclosure;
//! - the size is a namespaced `size` element (`1.3 GiB`) or the enclosure's `length`;
//! - seeders, leechers and the info hash are namespaced elements (`nyaa:seeders`, `nyaa:infoHash`), else the info hash
//!   is in the magnet link or is the `<guid>` itself (SubsPlease).
//!
//! Elements are matched by their local name, whatever their namespace. Documents with a DTD are refused.

use std::time::Duration;

use thiserror::Error;
use url::Url;

/// The largest feed read (a feed of a few hundred items is well under 1 MB).
const MAX_FEED_BYTES: usize = 8 * 1024 * 1024;
/// The largest `.torrent` fetched (a season pack of many files is a few hundred KB).
const MAX_TORRENT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum RssError {
    #[error("not a valid feed address: {0}")]
    Url(#[from] url::ParseError),
    #[error("only http and https feeds can be read")]
    Scheme,
    #[error("could not reach the feed: {}", transport_detail(.0))]
    Transport(reqwest::Error),
    #[error("the feed answered HTTP {0}")]
    Status(u16),
    #[error("the answer is too large ({0} bytes at least)")]
    TooLarge(usize),
    #[error("not an RSS feed: {0}")]
    Parse(String),
}

impl From<reqwest::Error> for RssError {
    fn from(error: reqwest::Error) -> Self {
        // The address may hold a passkey: never put it in an error.
        RssError::Transport(error.without_url())
    }
}

fn transport_detail(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(inner) = source {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        source = inner.source();
    }
    text
}

/// One release in a feed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FeedItem {
    pub title: String,
    /// The item's `<guid>`, else its link: unique within the feed.
    pub guid: String,
    /// Where the `.torrent` is.
    pub torrent_url: Option<String>,
    pub magnet_url: Option<String>,
    /// The info hash as the feed gives it: hex (40) or base32 (32), from a namespaced element, the magnet link or the
    /// guid.
    pub info_hash: Option<String>,
    /// Bytes; 0 when the feed does not say.
    pub size: i64,
    pub seeders: Option<i64>,
    pub leechers: Option<i64>,
    /// When it was published, RFC 3339 in UTC.
    pub published: Option<String>,
    /// The release's page, when the feed has one that is not the download itself.
    pub info_url: Option<String>,
}

/// Bytes in a size the way feeds write it: `1.3 GiB`, `906.23 MiB`, `700 MB`, `1,024 KiB`, or a bare number of bytes.
pub fn parse_size(text: &str) -> Option<i64> {
    let text = text.trim().replace(',', "");
    let split = text.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(text.len());
    let number: f64 = text[..split].trim().parse().ok()?;
    let unit = text[split..].trim().to_ascii_lowercase();
    let factor: f64 = match unit.as_str() {
        "" | "b" | "bytes" => 1.0,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "tib" => 1024.0_f64.powi(4),
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        _ => return None,
    };
    Some((number * factor).round() as i64)
}

/// An info hash in a magnet link: the `btih` part of `xt`, as written (hex or base32).
fn magnet_hash(magnet: &str) -> Option<String> {
    let query = magnet.split_once('?')?.1;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(key, _)| *key == "xt")
        .find_map(|(_, value)| value.strip_prefix("urn:btih:").or_else(|| value.strip_prefix("urn%3Abtih%3A")).map(str::to_string))
}

fn looks_like_hash(text: &str) -> bool {
    (text.len() == 40 && text.chars().all(|c| c.is_ascii_hexdigit()))
        || (text.len() == 32 && text.chars().all(|c| c.is_ascii_uppercase() || ('2'..='7').contains(&c)))
}

/// Whether a link is the `.torrent` itself rather than a page.
fn torrent_link(link: &str) -> bool {
    let path = link.split(['?', '#']).next().unwrap_or(link).to_ascii_lowercase();
    path.ends_with(".torrent") || path.ends_with("/torrent") || path.contains("/download/")
}

fn rfc3339(date: &str) -> Option<String> {
    let parsed = jiff::fmt::rfc2822::DateTimeParser::new().parse_timestamp(date.trim()).ok()?;
    Some(parsed.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
}

/// The items of an RSS document.
pub fn parse(xml: &str) -> Result<Vec<FeedItem>, RssError> {
    let document = roxmltree::Document::parse(xml).map_err(|error| RssError::Parse(error.to_string()))?;
    let root = document.root_element();
    if !matches!(root.tag_name().name(), "rss" | "RDF") {
        return Err(RssError::Parse(format!("the document is <{}>, not <rss>", root.tag_name().name())));
    }
    let mut items = Vec::new();
    for item in root.descendants().filter(|node| node.is_element() && node.tag_name().name() == "item") {
        let text = |name: &str| -> Option<String> {
            item.children()
                .find(|child| child.is_element() && child.tag_name().name().eq_ignore_ascii_case(name))
                .and_then(|child| child.text())
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty())
        };
        let Some(title) = text("title") else { continue };
        let link = text("link");
        let guid = text("guid");
        let mut out = FeedItem { title, ..FeedItem::default() };
        for enclosure in item.children().filter(|child| child.is_element() && child.tag_name().name() == "enclosure") {
            let url = enclosure.attribute("url").unwrap_or_default().trim();
            let kind = enclosure.attribute("type").unwrap_or_default();
            let length = enclosure.attribute("length").and_then(|length| length.trim().parse::<i64>().ok()).unwrap_or(0);
            if url.starts_with("magnet:") {
                out.magnet_url.get_or_insert_with(|| url.to_string());
            } else if kind == "application/x-bittorrent" || (kind.is_empty() && torrent_link(url)) {
                out.torrent_url.get_or_insert_with(|| url.to_string());
            } else {
                continue;
            }
            if out.size == 0 && length > 0 {
                out.size = length;
            }
        }
        match link.as_deref() {
            Some(link) if link.starts_with("magnet:") => {
                out.magnet_url.get_or_insert_with(|| link.to_string());
            }
            Some(link) if torrent_link(link) && out.torrent_url.is_none() => out.torrent_url = Some(link.to_string()),
            Some(link) if out.torrent_url.as_deref() != Some(link) => out.info_url = Some(link.to_string()),
            _ => {}
        }
        if out.info_url.is_none()
            && let Some(guid) = guid.as_deref().filter(|guid| guid.starts_with("http") && out.torrent_url.as_deref() != Some(*guid))
        {
            out.info_url = Some(guid.to_string());
        }
        if let Some(size) = text("size").and_then(|size| parse_size(&size)) {
            out.size = size;
        }
        out.seeders = text("seeders").and_then(|count| count.parse().ok());
        out.leechers = text("leechers").and_then(|count| count.parse().ok());
        out.info_hash = text("infoHash")
            .filter(|hash| looks_like_hash(hash))
            .or_else(|| out.magnet_url.as_deref().and_then(magnet_hash))
            .or_else(|| guid.clone().filter(|guid| looks_like_hash(guid)));
        out.published = text("pubDate").and_then(|date| rfc3339(&date));
        out.guid =
            guid.or(link).or_else(|| out.torrent_url.clone()).or_else(|| out.magnet_url.clone()).unwrap_or_else(|| out.title.clone());
        if out.torrent_url.is_some() || out.magnet_url.is_some() {
            items.push(out);
        }
    }
    Ok(items)
}

pub struct RssClient {
    http: reqwest::Client,
}

impl Default for RssClient {
    fn default() -> Self {
        Self::new()
    }
}

impl RssClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .user_agent(concat!("Sonoko/", env!("CARGO_PKG_VERSION")))
            .build()
            .expect("a default HTTP client builds");
        Self { http }
    }

    async fn get(&self, address: &str, limit: usize) -> Result<Vec<u8>, RssError> {
        let url = Url::parse(address.trim())?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(RssError::Scheme);
        }
        let mut response = self.http.get(url).send().await?;
        let status = response.status();
        if !status.is_success() {
            return Err(RssError::Status(status.as_u16()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            body.extend_from_slice(&chunk);
            if body.len() > limit {
                return Err(RssError::TooLarge(body.len()));
            }
        }
        Ok(body)
    }

    /// Reads a feed's items.
    pub async fn fetch(&self, address: &str) -> Result<Vec<FeedItem>, RssError> {
        let body = self.get(address, MAX_FEED_BYTES).await?;
        parse(&String::from_utf8_lossy(&body))
    }

    /// Fetches a `.torrent` from a feed item's link.
    pub async fn download(&self, address: &str) -> Result<Vec<u8>, RssError> {
        let body = self.get(address, MAX_TORRENT_BYTES).await?;
        if body.is_empty() {
            return Err(RssError::Status(204));
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_as_feeds_write_them() {
        assert_eq!(parse_size("1.3 GiB"), Some(1_395_864_371));
        assert_eq!(parse_size("906.23 MiB"), Some(950_251_028));
        assert_eq!(parse_size("700 MB"), Some(700_000_000));
        assert_eq!(parse_size("1,024 KiB"), Some(1_048_576));
        assert_eq!(parse_size("12345"), Some(12345));
        assert_eq!(parse_size("big"), None);
    }

    #[test]
    fn a_dtd_is_refused() {
        let xml = r#"<?xml version="1.0"?><!DOCTYPE rss [<!ENTITY x "y">]><rss><channel><item><title>&x;</title></item></channel></rss>"#;
        assert!(parse(xml).is_err());
        assert!(matches!(parse("<html><body/></html>"), Err(RssError::Parse(_))));
    }
}
