//! Torrent identity, worked out locally (bible, "Grab path"): the info hash of a `.torrent` file (SHA-1 of its
//! bencoded `info` dictionary) and the hash in a magnet link. Knowing it before the add call means a grab's client
//! ID is stored even when qBittorrent adds asynchronously (HTTP 202, from 5.2).

use sha1::{Digest, Sha1};

/// The end of the bencoded value starting at `at`.
fn value_end(bytes: &[u8], at: usize) -> Option<usize> {
    match *bytes.get(at)? {
        b'i' => Some(at + bytes[at..].iter().position(|byte| *byte == b'e')? + 1),
        b'l' | b'd' => {
            let mut position = at + 1;
            while *bytes.get(position)? != b'e' {
                position = value_end(bytes, position)?;
            }
            Some(position + 1)
        }
        b'0'..=b'9' => {
            let colon = at + bytes[at..].iter().position(|byte| *byte == b':')?;
            let length: usize = std::str::from_utf8(&bytes[at..colon]).ok()?.parse().ok()?;
            let end = colon + 1 + length;
            (end <= bytes.len()).then_some(end)
        }
        _ => None,
    }
}

/// The info hash (lower-case hex, as qBittorrent shows it) of a `.torrent` file.
pub fn info_hash(torrent: &[u8]) -> Option<String> {
    if torrent.first() != Some(&b'd') {
        return None;
    }
    let mut position = 1;
    while *torrent.get(position)? != b'e' {
        let key_end = value_end(torrent, position)?;
        let key = &torrent[position..key_end];
        let value_start = key_end;
        let value_finish = value_end(torrent, value_start)?;
        if key.ends_with(b":info") && key.starts_with(b"4:") {
            let digest = Sha1::digest(&torrent[value_start..value_finish]);
            return Some(digest.iter().map(|byte| format!("{byte:02x}")).collect());
        }
        position = value_finish;
    }
    None
}

/// The info hash in a magnet link (`xt=urn:btih:` hex or base32), lower-case hex.
pub fn magnet_hash(magnet: &str) -> Option<String> {
    let query = magnet.strip_prefix("magnet:?")?;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=')?;
        if name != "xt" {
            continue;
        }
        let hash = value.strip_prefix("urn:btih:").or_else(|| value.strip_prefix("urn%3Abtih%3A"))?;
        if hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(hash.to_lowercase());
        }
        if hash.len() == 32 {
            return base32_to_hex(hash);
        }
    }
    None
}

fn base32_to_hex(text: &str) -> Option<String> {
    let mut bits: u64 = 0;
    let mut count = 0;
    let mut out = String::new();
    for c in text.chars() {
        let value = match c.to_ascii_uppercase() {
            letter @ 'A'..='Z' => letter as u64 - 'A' as u64,
            digit @ '2'..='7' => digit as u64 - '2' as u64 + 26,
            _ => return None,
        };
        bits = (bits << 5) | value;
        count += 5;
        if count >= 8 {
            count -= 8;
            out.push_str(&format!("{:02x}", (bits >> count) & 0xff));
        }
    }
    (out.len() == 40).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_the_info_dictionary() {
        let torrent = b"d8:announce3:url4:infod4:name4:test12:piece lengthi16384eee";
        let expected = {
            let digest = Sha1::digest(b"d4:name4:test12:piece lengthi16384ee");
            digest.iter().map(|byte| format!("{byte:02x}")).collect::<String>()
        };
        assert_eq!(info_hash(torrent), Some(expected));
        assert_eq!(info_hash(b"not a torrent"), None);
    }

    #[test]
    fn reads_magnet_hashes() {
        let hex = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(magnet_hash(&format!("magnet:?xt=urn:btih:{}&dn=x", hex.to_uppercase())).as_deref(), Some(hex));
        // The same hash in base32.
        assert_eq!(magnet_hash("magnet:?dn=x&xt=urn:btih:AERUKZ4JVPG66AJDIVTYTK6N54ASGRLH").as_deref(), Some(hex));
        assert_eq!(magnet_hash("https://example.com"), None);
    }
}
