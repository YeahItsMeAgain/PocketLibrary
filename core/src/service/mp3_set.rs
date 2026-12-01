//! Grouping a folder of chapter MP3s into one narration.
//!
//! A set's identity is an ordered hash of each file's content hash and size, so
//! renaming the folder or the files does not change the Book. The scan keeps
//! the bookkeeping here; [`super::scan`] owns reconciliation with the catalog.

use rusqlite::{Connection, OptionalExtension};

use crate::error::Result;
use crate::identity;
use crate::metadata;
use crate::models::{
    BookFormat, NarrationShape, ScanIssue, ScanIssueReason, StoredNarrationChapter,
};
use crate::source::{FileSource, QuickBytes, ScannedBook};

/// An MP3 file that has been identified but not yet read whole.
pub(super) struct QuickFile {
    pub(super) scanned: ScannedBook,
    pub(super) quick: QuickBytes,
    pub(super) quick_key: String,
}

/// The extra identity and chapter list a narration set carries.
pub(super) struct AudioSet {
    /// `Some` for a folder set; `None` for a loose MP3 at the library root.
    pub(super) folder: Option<String>,
    /// `None` when an unchanged set was recognised by its quick key and the
    /// stored values can be kept.
    pub(super) duration_ms: Option<i64>,
    pub(super) chapters: Option<String>,
    /// File names and paths in listening order, so a renamed file can update
    /// its chapter title without reading the bytes again.
    pub(super) members: Vec<SetMember>,
}

pub(super) struct SetMember {
    pub(super) title: String,
    pub(super) path: String,
}

/// One audio file or one folder set, after identity has been decided.
pub(super) struct HashedFile {
    pub(super) scanned: ScannedBook,
    pub(super) content_hash: String,
    pub(super) quick_key: String,
    pub(super) set: Option<AudioSet>,
}

impl HashedFile {
    pub(super) fn shape(&self) -> &'static str {
        if self.set.is_some() {
            NarrationShape::Mp3Set.as_str()
        } else {
            single_shape(&self.scanned.name).as_str()
        }
    }

    pub(super) fn narration_path(&self) -> &str {
        if let Some(folder) = self.set.as_ref().and_then(|set| set.folder.as_deref()) {
            folder
        } else {
            &self.scanned.path
        }
    }

    pub(super) fn set_folder(&self) -> Option<&str> {
        self.set.as_ref().and_then(|set| set.folder.as_deref())
    }
}

/// A loose MP3's shared base and its part number, when its name carries one.
///
/// Two files that differ only by "Part 1" and "Part 2" are one narration, not
/// two Books with a title each. The marker is the last `part`/`pt`/`disc`/`cd`
/// that is followed by a number ("Part1", "Part 2", "CD03", "…ReadyPlayerOne
/// Part1_ep6"); the base is everything the marker does not own, so siblings
/// only join when their names agree around the number. A name with no marker,
/// or a part with no sibling, stays a Book of its own.
pub(super) fn part_marker(name: &str) -> Option<(String, u32)> {
    let stem = name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name);
    let lower = stem.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut best: Option<(usize, usize, u32)> = None;
    for marker in ["part", "pt", "disc", "cd"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(marker) {
            let start = from + at;
            // A two-letter marker must start a word: "script1" is not a part.
            let letter_before = start > 0 && bytes[start - 1].is_ascii_alphabetic();
            let mut cursor = start + marker.len();
            if marker.len() == 2 && letter_before {
                from = start + marker.len();
                continue;
            }
            while matches!(bytes.get(cursor), Some(b' ' | b'_' | b'-' | b'.' | b':')) {
                cursor += 1;
            }
            let digits_at = cursor;
            while matches!(bytes.get(cursor), Some(byte) if byte.is_ascii_digit()) {
                cursor += 1;
            }
            if cursor > digits_at {
                if let Ok(number) = lower[digits_at..cursor].parse::<u32>() {
                    if best.is_none_or(|(earliest, _, _)| start >= earliest) {
                        best = Some((start, cursor, number));
                    }
                }
            }
            from = start + marker.len();
        }
    }
    let (start, end, number) = best?;
    let mut base = String::with_capacity(stem.len());
    base.push_str(&stem[..start]);
    base.push_str(&stem[end..]);
    let display = base
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some((display, number))
}

pub(super) fn is_mp3_file(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| extension.eq_ignore_ascii_case("mp3"))
}

/// The synthetic representative of a folder set: the folder is its path and
/// its own name is the title hint. The first chapter supplies the bytes for
/// parsing, but never the title.
pub(super) fn set_scanned(folder: &str, files: &[QuickFile]) -> ScannedBook {
    let first = &files[0];
    ScannedBook {
        name: folder_name(folder),
        path: folder.to_owned(),
        handle: first.scanned.handle.clone(),
        format: BookFormat::Audio,
    }
}

/// The representative of a set whose members are loose siblings rather than a
/// folder: the first part names the path, and any member's tags may name it.
pub(super) fn loose_set_scanned(title: &str, files: &[QuickFile]) -> ScannedBook {
    let first = &files[0];
    ScannedBook {
        name: title.to_owned(),
        path: first.scanned.path.clone(),
        handle: first.scanned.handle.clone(),
        format: BookFormat::Audio,
    }
}

/// Read every chapter, sum its declared duration and write the chapter list.
///
/// One unreadable or unplayable member refuses the whole set: a narration with
/// a hole would otherwise play as if the missing chapter had never existed.
pub(super) fn build_mp3_set(
    source: &dyn FileSource,
    files: &[QuickFile],
    folder: Option<&str>,
    title: &str,
    quick_key: &str,
    skipped: &mut Vec<ScanIssue>,
) -> Option<HashedFile> {
    let mut fingerprints = Vec::with_capacity(files.len());
    let mut chapters = Vec::with_capacity(files.len());
    let mut started = 0i64;
    let mut failed = false;
    // A loose set has no folder to name it, so the Book's metadata comes from
    // whichever part carries tags ("Ready Player One"), never from the raw
    // file name of the first part.
    let mut tagged_handle: Option<String> = None;

    for file in files {
        let bytes = match source.read_file(&file.scanned.handle) {
            Ok(bytes) => bytes,
            Err(_) => {
                skipped.push(ScanIssue {
                    name: file.scanned.name.clone(),
                    reason: ScanIssueReason::Unreadable,
                });
                failed = true;
                break;
            }
        };
        let parsed = match metadata::extract(BookFormat::Audio, &bytes, &file.scanned.name) {
            Ok(parsed) => parsed,
            Err(reason) => {
                skipped.push(ScanIssue {
                    name: file.scanned.name.clone(),
                    reason,
                });
                failed = true;
                break;
            }
        };
        if folder.is_none()
            && tagged_handle.is_none()
            && parsed
                .title
                .as_deref()
                .is_some_and(|title| !title.trim().is_empty())
        {
            tagged_handle = Some(file.scanned.handle.clone());
        }
        let duration_ms = parsed.duration_ms.unwrap_or(0);
        fingerprints.push((identity::content_hash(&bytes), bytes.len() as u64));
        chapters.push(StoredNarrationChapter {
            title: chapter_title(&file.scanned.name),
            path: file.scanned.path.clone(),
            start_ms: started,
            duration_ms,
        });
        started += duration_ms;
    }

    if failed {
        return None;
    }
    let chapters = serde_json::to_string(&chapters).ok()?;
    let mut scanned = match folder {
        Some(folder) => set_scanned(folder, files),
        None => loose_set_scanned(title, files),
    };
    if let Some(handle) = tagged_handle {
        scanned.handle = handle;
    }

    Some(HashedFile {
        scanned,
        content_hash: identity::set_content_hash(&fingerprints),
        quick_key: quick_key.to_owned(),
        set: Some(AudioSet {
            folder: folder.map(str::to_owned),
            duration_ms: Some(started),
            chapters: Some(chapters),
            members: set_members(files),
        }),
    })
}

pub(super) fn set_members(files: &[QuickFile]) -> Vec<SetMember> {
    files
        .iter()
        .map(|file| SetMember {
            title: chapter_title(&file.scanned.name),
            path: file.scanned.path.clone(),
        })
        .collect()
}

/// Re-label an unchanged set's chapters from its current file names.
///
/// The quick key proves the bytes and their order did not change, so the stored
/// durations stay valid even when the folder or the files were renamed. Returns
/// `None` when there is nothing new to write.
pub(super) fn refreshed_set_chapters(
    conn: &Connection,
    book_id: i64,
    set: &AudioSet,
) -> Result<Option<String>> {
    if set.chapters.is_some() || set.members.is_empty() {
        return Ok(None);
    }
    let stored: Option<String> = conn
        .query_row(
            "SELECT chapters FROM narrations WHERE book_id = ?1",
            [book_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(stored) = stored else {
        return Ok(None);
    };
    let old = serde_json::from_str::<Vec<StoredNarrationChapter>>(&stored).unwrap_or_default();
    if old.len() != set.members.len() {
        return Ok(None);
    }

    let mut started = 0i64;
    let chapters: Vec<StoredNarrationChapter> = set
        .members
        .iter()
        .zip(old)
        .map(|(member, previous)| {
            let chapter = StoredNarrationChapter {
                title: member.title.clone(),
                path: member.path.clone(),
                start_ms: started,
                duration_ms: previous.duration_ms,
            };
            started += previous.duration_ms;
            chapter
        })
        .collect();
    Ok(serde_json::to_string(&chapters).ok())
}

/// A loose MP3 at the library root is a narration of one chapter.
pub(super) fn single_mp3_set(bytes: &[u8], scanned: &ScannedBook) -> Option<AudioSet> {
    let parsed = metadata::extract(BookFormat::Audio, bytes, &scanned.name).ok()?;
    let duration_ms = parsed.duration_ms.unwrap_or(0);
    let chapters = serde_json::to_string(&[StoredNarrationChapter {
        title: chapter_title(&scanned.name),
        path: scanned.path.clone(),
        start_ms: 0,
        duration_ms,
    }])
    .ok()?;
    Some(AudioSet {
        folder: None,
        duration_ms: Some(duration_ms),
        chapters: Some(chapters),
        members: vec![SetMember {
            title: chapter_title(&scanned.name),
            path: scanned.path.clone(),
        }],
    })
}

pub(super) fn folder_name(path: &str) -> String {
    path.rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn chapter_title(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(stem, _)| stem)
        .filter(|stem| !stem.is_empty())
        .unwrap_or(name)
        .to_owned()
}

/// "1.mp3" before "2.mp3" before "10.mp3", never lexicographically.
pub(super) fn natural_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;

    let left = left.to_ascii_lowercase();
    let right = right.to_ascii_lowercase();
    let (mut a, mut b) = (0usize, 0usize);

    while a < left.len() && b < right.len() {
        let left_byte = left.as_bytes()[a];
        let right_byte = right.as_bytes()[b];
        if left_byte.is_ascii_digit() && right_byte.is_ascii_digit() {
            let left_start = a;
            let right_start = b;
            while a < left.len() && left.as_bytes()[a].is_ascii_digit() {
                a += 1;
            }
            while b < right.len() && right.as_bytes()[b].is_ascii_digit() {
                b += 1;
            }
            let left_digits = left[left_start..a].trim_start_matches('0');
            let right_digits = right[right_start..b].trim_start_matches('0');
            let order = left_digits
                .len()
                .cmp(&right_digits.len())
                .then_with(|| left_digits.cmp(right_digits));
            if order != Ordering::Equal {
                return order;
            }
            continue;
        }

        let order = left_byte.cmp(&right_byte);
        if order != Ordering::Equal {
            return order;
        }
        a += 1;
        b += 1;
    }

    left.len().cmp(&right.len()).then_with(|| left.cmp(&right))
}

/// Which audio shape one file is, from its extension.
///
/// A lone `.mp3` keeps the set shape, so it behaves as a one-chapter set like
/// every other MP3 the scan stores; a container is a narration in itself.
/// The landing path asks this too, so both agree on a single file.
pub(super) fn single_shape(name: &str) -> NarrationShape {
    match name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("m4a") => NarrationShape::M4a,
        Some("mp3") => NarrationShape::Mp3Set,
        _ => NarrationShape::M4b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_reads_numbers_as_numbers() {
        let mut names = vec!["10.mp3", "2.mp3", "1.mp3", "Chapter 3.mp3"];
        names.sort_by(|left, right| natural_cmp(left, right));
        assert_eq!(names, vec!["1.mp3", "2.mp3", "10.mp3", "Chapter 3.mp3"]);
    }
}
