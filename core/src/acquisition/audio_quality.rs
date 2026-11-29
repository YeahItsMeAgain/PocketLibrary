//! What may count as an audiobook in a search page.
//!
//! `mediatype:audio` on the Internet Archive, and a WordPress post on the
//! ipaudio network, also cover songs, podcasts and short uploads. A search for
//! an audiobook title should not surface a three-minute track that happens to
//! share the title.
//!
//! The rule uses the best evidence each catalogue gives us:
//!
//! - a total duration of at least [`MIN_AUDIO_SECONDS`], or
//! - when no duration is reported, a size of at least [`MIN_AUDIO_BYTES`].
//!
//! A duration is authoritative when present: a 5-minute item is not a book,
//! however large its file is. A size below the floor is rejected when the
//! duration is unknown, because no audiobook is that small. When a provider
//! gives neither number the row is kept and ranked below its verified peers;
//! a missing size is not proof that a real book is a song.
//!
//! The Internet Archive additionally publishes collections and subjects, so
//! its provider excludes items filed as music or shaped like a track before
//! the duration test. The ipaudio network has no such metadata; it relies on
//! the probed part duration and size.

use super::parse::LibgenResult;

/// Twenty minutes. Shorter than a chapter of most unabridged books.
pub const MIN_AUDIO_SECONDS: u64 = 20 * 60;
/// Twenty megabytes. A 20-minute MP3 at 128 kbps is about 19 MB, so a shorter
/// file cannot be a whole narration at a normal bitrate.
pub const MIN_AUDIO_BYTES: u64 = 20_000_000;

/// What the available evidence says about one candidate row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioEvidence {
    /// Long or large enough to be a book; rank normally.
    Verified,
    /// The provider reported neither duration nor size. Keep it, but below
    /// verified rows with the same title match.
    Unknown,
    /// Known to be too short or too small. Never show it, even on an exact
    /// title match.
    Rejected,
}

/// Judge one row from the numbers its provider reported. `duration_seconds`
/// is the whole narration; `size_bytes` is a single file's size, or the item
/// size when the provider lists no parts.
pub fn audio_evidence(duration_seconds: Option<u64>, size_bytes: Option<u64>) -> AudioEvidence {
    match duration_seconds {
        Some(seconds) if seconds < MIN_AUDIO_SECONDS => AudioEvidence::Rejected,
        Some(_) => AudioEvidence::Verified,
        None => match size_bytes {
            Some(bytes) if bytes < MIN_AUDIO_BYTES => AudioEvidence::Rejected,
            Some(_) => AudioEvidence::Verified,
            None => AudioEvidence::Unknown,
        },
    }
}

/// Evidence for a mapped row. A multi-part set's combined size does not prove
/// each part is book-length, so only a single file's size counts; a set with
/// no duration is kept, but unverified.
pub fn row_evidence(row: &LibgenResult) -> AudioEvidence {
    let size = if row.parts.len() <= 1 {
        row.size_bytes
    } else {
        None
    };
    audio_evidence(row.duration_seconds, size)
}

/// True when an Internet Archive item is filed as music or shaped like a
/// single track. `collection` and `subject` are the archive's own labels; a
/// title with a track marker is the last resort for an unlabelled upload.
pub fn archive_looks_like_music(collections: &[String], subjects: &[String], title: &str) -> bool {
    collections
        .iter()
        .chain(subjects.iter())
        .any(|value| value_is_music(value))
        || title_looks_like_a_track(title)
}

fn value_is_music(value: &str) -> bool {
    value
        .to_ascii_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .any(|token| matches!(token, "music" | "etree" | "concert" | "concerts"))
}

fn title_looks_like_a_track(title: &str) -> bool {
    let title = title.to_ascii_lowercase();
    if title.contains("live at") || title.contains("in concert") {
        return true;
    }
    // `Track 07`, `(Track 7)`, `- track 07` and `track07` are all upload
    // markers, while an ordinary title that merely contains the word is not.
    for (index, _) in title.match_indices("track") {
        let rest = &title[index + "track".len()..];
        let rest = rest.trim_start_matches([' ', '-', '_', ':', '.', '#']);
        if rest.chars().take_while(char::is_ascii_digit).count() > 0 {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_duration_rejects_even_a_large_file() {
        assert_eq!(
            audio_evidence(Some(3 * 60), Some(500_000_000)),
            AudioEvidence::Rejected
        );
    }

    #[test]
    fn a_long_duration_verifies_a_row() {
        assert_eq!(
            audio_evidence(Some(MIN_AUDIO_SECONDS), None),
            AudioEvidence::Verified
        );
        assert_eq!(
            audio_evidence(Some(9 * 3600), None),
            AudioEvidence::Verified
        );
    }

    #[test]
    fn without_a_duration_a_large_size_verifies_and_a_small_one_rejects() {
        assert_eq!(
            audio_evidence(None, Some(MIN_AUDIO_BYTES)),
            AudioEvidence::Verified
        );
        assert_eq!(
            audio_evidence(None, Some(3_000_000)),
            AudioEvidence::Rejected
        );
    }

    #[test]
    fn no_evidence_at_all_is_kept_but_unknown() {
        assert_eq!(audio_evidence(None, None), AudioEvidence::Unknown);
    }

    #[test]
    fn a_multi_part_sets_combined_size_does_not_prove_book_length() {
        use crate::acquisition::{AudioPart, LibgenResult};
        let set = LibgenResult {
            parts: vec![
                AudioPart {
                    url: "a.mp3".into(),
                    ..AudioPart::default()
                },
                AudioPart {
                    url: "b.mp3".into(),
                    ..AudioPart::default()
                },
            ],
            size_bytes: Some(40_000_000),
            ..LibgenResult::default()
        };
        assert_eq!(row_evidence(&set), AudioEvidence::Unknown);

        let single = LibgenResult {
            parts: Vec::new(),
            size_bytes: Some(40_000_000),
            ..LibgenResult::default()
        };
        assert_eq!(row_evidence(&single), AudioEvidence::Verified);
    }

    #[test]
    fn archive_music_collections_are_excluded() {
        assert!(archive_looks_like_music(
            &["etree".to_owned()],
            &[],
            "Ready Player One"
        ));
        assert!(archive_looks_like_music(
            &[],
            &["Live Music".to_owned()],
            "Ready Player One"
        ));
        assert!(archive_looks_like_music(
            &[],
            &[],
            "Ready Player One (Track 07)"
        ));
        assert!(!archive_looks_like_music(
            &["librivoxaudio".to_owned()],
            &["audiobook".to_owned()],
            "Ready Player One"
        ));
    }
}
