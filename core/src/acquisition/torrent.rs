//! Resolving a BitTorrent info hash to a `.torrent` and reading its manifest.
//!
//! This module is the metadata half of the torrent route described in ADR
//! 0010: a 40-character hash (or a magnet link someone pastes) becomes a
//! `.torrent` fetched from the public hash cache, and the file list, sizes and
//! trackers are read from its bencode. The piece-transfer engine is a separate
//! seam (`crate::download::torrent`); it never uploads.
//!
//! Nothing here generates a magnet link. A magnet is accepted when a person
//! hands one over, exactly as the decision records.

use std::collections::BTreeMap;
use std::time::Duration;

use url::Url;

use crate::error::{Error, Result};

/// The public cache that serves a `.torrent` by hash with no account.
pub const TORRENT_BASE: &str = "https://itorrents.net";
/// A `.torrent` is a few KB. Anything near this ceiling is not one.
const MAX_TORRENT_BYTES: usize = 8 * 1024 * 1024;
/// A malformed torrent must not make the parser allocate without bound.
const MAX_FILES: usize = 8_000;

/// One file inside a torrent, after path validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentFile {
    /// `/`-joined path inside the torrent. Never absolute and never `..`.
    pub path: String,
    pub length: u64,
}

/// What a `.torrent` says, without touching the swarm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TorrentMeta {
    pub info_hash: String,
    pub name: String,
    pub files: Vec<TorrentFile>,
    pub trackers: Vec<String>,
    pub total_bytes: u64,
}

impl TorrentMeta {
    /// The audio files in the torrent, in name order. The downloader lands only
    /// these; a stray EPUB or cover in a mixed torrent is ignored for now.
    pub fn audio_files(&self) -> Vec<&TorrentFile> {
        let mut files: Vec<_> = self
            .files
            .iter()
            .filter(|file| is_audio_path(&file.path))
            .collect();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        files
    }

    /// Whether the torrent has no audio at all.
    pub fn is_audio(&self) -> bool {
        self.files.iter().any(|file| is_audio_path(&file.path))
    }
}

/// Whether a `/`-joined torrent path names an audio file this app can land.
///
/// One rule for every caller: the `.torrent`'s audio check, the engine's
/// `only_files` selection, and the queue's fallback when a transfer reports no
/// list. Case-insensitive, so `.M4B` is not silently skipped.
pub fn is_audio_path(path: &str) -> bool {
    matches!(
        path.rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .as_deref(),
        Some("m4b" | "m4a" | "mp3")
    )
}

/// Fetch and validate a `.torrent` by hash.
pub struct TorrentProvider {
    client: wreq::Client,
    base: String,
}

impl TorrentProvider {
    pub fn new() -> Result<Self> {
        Self::with_base(TORRENT_BASE)
    }

    pub fn with_base(base: impl Into<String>) -> Result<Self> {
        let base = base.into().trim_end_matches('/').to_owned();
        Url::parse(&base).map_err(|_| Error::TorrentUnavailable {
            message: "the torrent cache base URL is invalid".to_owned(),
        })?;
        let client = wreq::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .redirect(wreq::redirect::Policy::limited(5))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (torrent_client): {error}");
                Error::Offline
            })?;
        Ok(Self { client, base })
    }

    /// The public cache URL for a hash.
    pub fn cache_url(&self, hash: &str) -> String {
        format!("{}/torrent/{hash}.torrent", self.base)
    }

    /// Fetch the `.torrent` and verify it describes the hash that was asked for.
    pub async fn fetch(&self, hash: &str) -> Result<TorrentMeta> {
        let url = self.cache_url(hash);
        let response =
            self.client
                .get(&url)
                .send()
                .await
                .map_err(|error| Error::TorrentUnavailable {
                    message: error.to_string(),
                })?;
        if !response.status().is_success() {
            return Err(Error::TorrentUnavailable {
                message: format!("the cache answered HTTP {}", response.status().as_u16()),
            });
        }
        if response
            .content_length()
            .is_some_and(|length| length as usize > MAX_TORRENT_BYTES)
        {
            return Err(Error::TorrentFormatChanged {
                message: "the response is too large to be a .torrent".to_owned(),
            });
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| Error::TorrentUnavailable {
                message: error.to_string(),
            })?;
        if bytes.len() > MAX_TORRENT_BYTES {
            return Err(Error::TorrentFormatChanged {
                message: "the response is too large to be a .torrent".to_owned(),
            });
        }
        let meta = parse_torrent(&bytes)?;
        if meta.info_hash != hash {
            return Err(Error::TorrentFormatChanged {
                message: "the .torrent describes a different info hash".to_owned(),
            });
        }
        Ok(meta)
    }
}

/// Whether a link is a magnet this app may hand to the swarm.
///
/// Only a magnet starts with `magnet:?`; a URL never does, which is what keeps
/// `AddTorrent::from_url` away from anything the engine would fetch itself.
pub fn is_magnet(link: &str) -> bool {
    link.trim_start().starts_with("magnet:?")
}

/// The trackers a magnet declares, in the order it lists them.
///
/// A magnet built from a page carries the page's trackers; the engine reads
/// them from the link itself, so this is only for the announce line and the
/// plan's record.
pub fn magnet_trackers(link: &str) -> Vec<String> {
    let Some(rest) = link.trim_start().strip_prefix("magnet:?") else {
        return Vec::new();
    };
    let mut trackers = Vec::new();
    for pair in rest.split('&') {
        let Some((key, raw)) = pair.split_once('=') else {
            continue;
        };
        if key != "tr" {
            continue;
        }
        let tracker = percent_decode(raw).trim().to_owned();
        if !tracker.is_empty() && !trackers.contains(&tracker) {
            trackers.push(tracker);
        }
    }
    trackers
}

/// The display name a magnet carries in its `dn`, if it has one.
pub fn magnet_title(link: &str) -> Option<String> {
    let rest = link.trim_start().strip_prefix("magnet:?")?;
    for pair in rest.split('&') {
        let Some((key, raw)) = pair.split_once('=') else {
            continue;
        };
        if key != "dn" {
            continue;
        }
        // The page builder writes a space as `+` in `dn`, so undo both forms.
        let title = percent_decode(raw).replace('+', " ");
        let title = title.trim();
        if !title.is_empty() {
            return Some(title.to_owned());
        }
    }
    None
}

/// Accept a 40-character hex hash, a `urn:btih:` value, a 32-character base32
/// hash, or a magnet link carrying any of those.
pub fn parse_infohash(input: &str) -> Result<String> {
    let value = input.trim();
    if value.is_empty() {
        return Err(Error::TorrentInvalidHash {
            message: "the hash is empty".to_owned(),
        });
    }
    let candidate = if let Some(rest) = value.strip_prefix("magnet:?") {
        let mut found = None;
        for pair in rest.split('&') {
            let Some((key, raw)) = pair.split_once('=') else {
                continue;
            };
            if key != "xt" {
                continue;
            }
            let decoded = percent_decode(raw);
            if let Some(hash) = decoded.strip_prefix("urn:btih:") {
                found = Some(hash.to_owned());
                break;
            }
        }
        found.ok_or_else(|| Error::TorrentInvalidHash {
            message: "the magnet link has no urn:btih hash".to_owned(),
        })?
    } else {
        value.strip_prefix("urn:btih:").unwrap_or(value).to_owned()
    };

    let candidate = candidate.trim();
    if candidate.len() == 40 && candidate.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Ok(candidate.to_ascii_lowercase());
    }
    if candidate.len() == 32
        && let Some(bytes) = base32_decode(candidate)
    {
        return Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect());
    }
    Err(Error::TorrentInvalidHash {
        message: format!(
            "{candidate:?} is {} characters; a v1 hash is 40 hex characters",
            candidate.chars().count()
        ),
    })
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
            if let Some(byte) = hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn base32_decode(value: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut count = 0u32;
    let mut out = Vec::with_capacity(20);
    for character in value.chars() {
        let digit = match character.to_ascii_uppercase() {
            'A'..='Z' => character.to_ascii_uppercase() as u32 - 'A' as u32,
            '2'..='7' => character as u32 - '2' as u32 + 26,
            _ => return None,
        };
        bits = (bits << 5) | digit;
        count += 5;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    (out.len() == 20).then_some(out)
}

/// Read the manifest of a `.torrent`. The info hash is recomputed from the
/// bencoded `info` dictionary rather than trusted from the filename.
pub fn parse_torrent(bytes: &[u8]) -> Result<TorrentMeta> {
    let mut parser = Parser::new(bytes);
    let (root, _, _) = parser
        .value()
        .map_err(|message| Error::TorrentFormatChanged { message })?;
    let BValue::Dict(root) = root else {
        return Err(Error::TorrentFormatChanged {
            message: "the .torrent root is not a dictionary".to_owned(),
        });
    };

    let info = root
        .get(b"info".as_slice())
        .ok_or_else(|| Error::TorrentFormatChanged {
            message: "the .torrent has no info dictionary".to_owned(),
        })?;
    let BValue::Dict(info) = info else {
        return Err(Error::TorrentFormatChanged {
            message: "the .torrent info is not a dictionary".to_owned(),
        });
    };

    let info_hash = parser
        .info_span()
        .map(|(start, end)| sha1_hex(&bytes[start..end]))
        .ok_or_else(|| Error::TorrentFormatChanged {
            message: "the .torrent info span is missing".to_owned(),
        })?;

    let name = text(info.get(b"name".as_slice()))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "Untitled torrent".to_owned());

    let mut files = Vec::new();
    if let Some(BValue::List(list)) = info.get(b"files".as_slice()) {
        if list.len() > MAX_FILES {
            return Err(Error::TorrentFormatChanged {
                message: "the torrent lists too many files".to_owned(),
            });
        }
        for entry in list {
            let BValue::Dict(entry) = entry else {
                continue;
            };
            let Some(length) = number(entry.get(b"length".as_slice())) else {
                continue;
            };
            let Some(BValue::List(parts)) = entry.get(b"path".as_slice()) else {
                continue;
            };
            let mut components = Vec::with_capacity(parts.len());
            let mut valid = true;
            for part in parts {
                let Some(component) = text(Some(part)) else {
                    valid = false;
                    break;
                };
                if component.is_empty() || component == "." || component == ".." {
                    valid = false;
                    break;
                }
                if component.contains('/') || component.contains('\\') {
                    valid = false;
                    break;
                }
                components.push(component);
            }
            if !valid || components.is_empty() {
                continue;
            }
            files.push(TorrentFile {
                path: components.join("/"),
                length: u64::try_from(length).unwrap_or(0),
            });
        }
    } else if let Some(length) = number(info.get(b"length".as_slice())) {
        files.push(TorrentFile {
            path: name.clone(),
            length: u64::try_from(length).unwrap_or(0),
        });
    }
    if files.is_empty() {
        return Err(Error::TorrentFormatChanged {
            message: "the torrent has no files".to_owned(),
        });
    }

    let total_bytes = files
        .iter()
        .fold(0u64, |sum, file| sum.saturating_add(file.length));

    let mut trackers = Vec::new();
    if let Some(announce) = text(root.get(b"announce".as_slice())) {
        push_tracker(&mut trackers, &announce);
    }
    if let Some(BValue::List(tiers)) = root.get(b"announce-list".as_slice()) {
        for tier in tiers {
            let BValue::List(tier) = tier else {
                continue;
            };
            for tracker in tier {
                if let Some(tracker) = text(Some(tracker)) {
                    push_tracker(&mut trackers, &tracker);
                }
            }
        }
    }

    Ok(TorrentMeta {
        info_hash,
        name,
        files,
        trackers,
        total_bytes,
    })
}

fn push_tracker(trackers: &mut Vec<String>, value: &str) {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if (lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("udp://"))
        && !trackers.iter().any(|tracker| tracker == value)
    {
        trackers.push(value.to_owned());
    }
}

fn text(value: Option<&BValue>) -> Option<String> {
    match value {
        Some(BValue::Bytes(bytes)) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    }
}

fn number(value: Option<&BValue>) -> Option<i64> {
    match value {
        Some(BValue::Int(number)) => Some(*number),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BValue {
    Int(i64),
    Bytes(Vec<u8>),
    List(Vec<BValue>),
    Dict(BTreeMap<Vec<u8>, BValue>),
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    info_span: Option<(usize, usize)>,
}

impl<'a> Parser<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            at: 0,
            info_span: None,
        }
    }

    fn info_span(&self) -> Option<(usize, usize)> {
        self.info_span
    }

    /// Parse one value, returning it with its byte span.
    fn value(&mut self) -> std::result::Result<(BValue, usize, usize), String> {
        let start = self.at;
        if self.at >= self.bytes.len() {
            return Err("unexpected end of bencode".to_owned());
        }
        match self.bytes[self.at] {
            b'i' => {
                self.at += 1;
                let end = self
                    .bytes
                    .get(self.at..)
                    .and_then(|rest| rest.self_find(b'e'))
                    .map(|offset| self.at + offset)
                    .ok_or_else(|| "unterminated integer".to_owned())?;
                let text = std::str::from_utf8(&self.bytes[self.at..end])
                    .map_err(|_| "integer is not ASCII".to_owned())?;
                let number: i64 = text.parse().map_err(|_| "bad integer".to_owned())?;
                self.at = end + 1;
                Ok((BValue::Int(number), start, self.at))
            }
            b'l' => {
                self.at += 1;
                let mut items = Vec::new();
                while self.bytes.get(self.at) != Some(&b'e') {
                    let (item, _, _) = self.value()?;
                    items.push(item);
                }
                self.at += 1;
                Ok((BValue::List(items), start, self.at))
            }
            b'd' => {
                self.at += 1;
                let mut dict = BTreeMap::new();
                while self.bytes.get(self.at) != Some(&b'e') {
                    let (key, _, _) = self.value()?;
                    let BValue::Bytes(key) = key else {
                        return Err("a dictionary key is not a string".to_owned());
                    };
                    let value_start = self.at;
                    let (value, _, value_end) = self.value()?;
                    if key == b"info" && self.info_span.is_none() {
                        self.info_span = Some((value_start, value_end));
                    }
                    dict.insert(key, value);
                }
                self.at += 1;
                Ok((BValue::Dict(dict), start, self.at))
            }
            byte if byte.is_ascii_digit() => {
                let colon = self
                    .bytes
                    .get(self.at..)
                    .and_then(|rest| rest.self_find(b':'))
                    .map(|offset| self.at + offset)
                    .ok_or_else(|| "unterminated string length".to_owned())?;
                let text = std::str::from_utf8(&self.bytes[self.at..colon])
                    .map_err(|_| "string length is not ASCII".to_owned())?;
                let length: usize = text.parse().map_err(|_| "bad string length".to_owned())?;
                let from = colon + 1;
                let to = from
                    .checked_add(length)
                    .filter(|to| *to <= self.bytes.len())
                    .ok_or_else(|| "string runs past the end".to_owned())?;
                self.at = to;
                Ok((BValue::Bytes(self.bytes[from..to].to_vec()), start, self.at))
            }
            other => Err(format!("unexpected bencode byte {other}")),
        }
    }
}

trait SelfFind {
    fn self_find(&self, needle: u8) -> Option<usize>;
}

impl SelfFind for [u8] {
    fn self_find(&self, needle: u8) -> Option<usize> {
        self.iter().position(|byte| *byte == needle)
    }
}

/// Minimal SHA-1, used only to verify the v1 info hash.
fn sha1_hex(bytes: &[u8]) -> String {
    let digest = sha1(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (bytes.len() as u64).saturating_mul(8);
    let mut message = bytes.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for block in message.chunks(64) {
        let mut words = [0u32; 80];
        for (index, word) in block.chunks(4).enumerate() {
            words[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) =
            (state[0], state[1], state[2], state[3], state[4]);
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }

    let mut digest = [0u8; 20];
    for (index, word) in state.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_matches_the_standard_vector() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn a_hex_hash_is_lowercased_and_accepted() {
        let hash = "7DB06ECAF8ABF2F6090E77E84A0581E83916FF50";
        assert_eq!(
            parse_infohash(hash).expect("hash"),
            "7db06ecaf8abf2f6090e77e84a0581e83916ff50"
        );
    }

    #[test]
    fn a_magnet_gives_up_its_hash() {
        let magnet =
            "magnet:?xt=urn:btih:fb282158d46a03cbca83e3fe655f1f3159928f2e&dn=The+Whisper+Man";
        assert_eq!(
            parse_infohash(magnet).expect("magnet"),
            "fb282158d46a03cbca83e3fe655f1f3159928f2e"
        );
    }

    #[test]
    fn a_magnet_yields_its_title_and_trackers_and_a_url_is_not_one() {
        let magnet = "magnet:?xt=urn:btih:FB282158D46A03CBCA83E3FE655F1F3159928F2E\
                      &dn=The+Whisper+Man%3A+Book+One\
                      &tr=udp%3A%2F%2Ftracker.example%3A1337%2Fannounce\
                      &tr=http%3A%2F%2Ftracker.example%2Fannounce";
        assert!(is_magnet(magnet));
        assert_eq!(
            magnet_title(magnet).as_deref(),
            Some("The Whisper Man: Book One")
        );
        assert_eq!(
            magnet_trackers(magnet),
            vec![
                "udp://tracker.example:1337/announce",
                "http://tracker.example/announce"
            ]
        );
        assert_eq!(magnet_title("magnet:?xt=urn:btih:abc"), None);
        assert!(!is_magnet("https://itorrents.net/torrent/abc.torrent"));
        assert!(magnet_trackers("https://itorrents.net/torrent/abc.torrent").is_empty());
    }

    #[test]
    fn junk_is_refused_with_a_readable_reason() {
        let error = parse_infohash("not-a-hash").expect_err("junk");
        assert_eq!(error.code(), "torrent_invalid_hash");
    }

    #[test]
    fn a_torrent_manifest_is_read_and_hashed() {
        let bytes = build_torrent("Test Book", &[("01.mp3", 10), ("02.mp3", 20)]);
        let meta = parse_torrent(&bytes).expect("torrent");
        assert_eq!(meta.name, "Test Book");
        assert_eq!(meta.total_bytes, 30);
        assert_eq!(meta.files.len(), 2);
        assert_eq!(meta.info_hash.len(), 40);
        assert_eq!(meta.trackers, vec!["http://tracker.example/announce"]);
    }

    #[test]
    fn a_dot_dot_path_is_refused() {
        let bytes = build_torrent_with_path("../escape.mp3");
        let error = parse_torrent(&bytes).expect_err("no safe files remain");
        assert_eq!(error.code(), "torrent_format_changed");
    }

    fn build_torrent(name: &str, files: &[(&str, i64)]) -> Vec<u8> {
        build_torrent_with_files(name, files)
    }

    fn build_torrent_with_path(path: &str) -> Vec<u8> {
        build_torrent_with_files("Test", &[(path, 10)])
    }

    fn build_torrent_with_files(name: &str, files: &[(&str, i64)]) -> Vec<u8> {
        let mut list = String::from("l");
        for (path, length) in files {
            list.push_str(&format!(
                "d6:lengthi{length}e4:pathl{}:{path}ee",
                path.len()
            ));
        }
        list.push('e');
        let info = format!(
            "d5:files{list}4:name{}:{name}12:piece lengthi16384e6:pieces20:01234567890123456789e",
            name.len()
        );
        wrap(info)
    }

    fn wrap(info: String) -> Vec<u8> {
        let announce = "http://tracker.example/announce";
        format!(
            "d8:announce{}:{announce}13:announce-listll{}:{announce}ee4:info{info}e",
            announce.len(),
            announce.len()
        )
        .into_bytes()
    }
}
