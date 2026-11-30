//! Re-finding a narration whose stored paths no longer point at its files.
//!
//! A scan reconciles a recording by its content identity first. When a reader
//! reorganises the library, the bytes can stay the same while the folder and
//! even the set's identity change. Before the scan calls a paired Book broken,
//! this module tries the cheap and safe matches in order:
//!
//! 1. the narration's content hash, then its set quick key;
//! 2. the exact file names in any subfolder;
//! 3. one unambiguous single container with the same duration.
//!
//! A tie at any step is reported as ambiguous and changes nothing. The repair
//! and the scan's existing reconciliation share one transaction.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};

use super::mp3_set::HashedFile;
use super::scan::ExistingNarration;
use crate::error::Result;
use crate::metadata;
use crate::models::{
    BookFormat, NarrationIssue, NarrationIssueReason, NarrationShape, StoredNarrationChapter,
};
use crate::source::FileSource;

/// What a relink pass changed, for the scan report.
pub(super) struct RelinkResult {
    pub(super) relinked: usize,
    pub(super) issues: Vec<NarrationIssue>,
}

/// A narration row whose files the scan did not see under their stored paths.
struct MissingNarration {
    book_id: i64,
    content_hash: String,
    quick_key: Option<String>,
    shape: NarrationShape,
    path: String,
    duration_ms: Option<i64>,
    chapters: Vec<StoredNarrationChapter>,
    auto_pair: bool,
}

/// One audio file or folder set the scan found, reduced to what relinking uses.
#[derive(Clone)]
struct Candidate {
    path: String,
    name: String,
    handle: String,
    content_hash: String,
    quick_key: String,
    shape: NarrationShape,
    is_set: bool,
    member_names: Vec<String>,
    member_paths: Vec<String>,
    set_duration_ms: Option<i64>,
    set_chapters: Option<String>,
    duration_ms: Option<i64>,
}

impl Candidate {
    fn from_file(file: &HashedFile) -> Self {
        let set = file.set.as_ref();
        let member_names = set
            .map(|set| {
                set.members
                    .iter()
                    .map(|member| basename(&member.path).to_owned())
                    .collect()
            })
            .unwrap_or_default();
        let member_paths = set
            .map(|set| {
                set.members
                    .iter()
                    .map(|member| member.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            path: file.narration_path().to_owned(),
            name: file.scanned.name.clone(),
            handle: file.scanned.handle.clone(),
            content_hash: file.content_hash.clone(),
            quick_key: file.quick_key.clone(),
            shape: NarrationShape::from_code(file.shape()).unwrap_or(NarrationShape::M4b),
            is_set: set.is_some(),
            member_names,
            member_paths,
            set_duration_ms: set.and_then(|set| set.duration_ms),
            set_chapters: set.and_then(|set| set.chapters.clone()),
            duration_ms: set.and_then(|set| set.duration_ms),
        }
    }
}

/// Try to re-link every narration whose stored identity is not in this scan.
///
/// `narrations` is the scan's content-hash index. A repaired recording is added
/// under its new identity so the rest of the scan updates it instead of
/// shelving a second copy of the same Book. `touched` stops the final sweep
/// from marking a repaired row missing.
pub(super) fn relink_missing(
    conn: &Connection,
    source: &dyn FileSource,
    groups: &HashMap<String, Vec<HashedFile>>,
    narrations: &mut HashMap<String, ExistingNarration>,
    touched: &mut HashSet<i64>,
) -> Result<RelinkResult> {
    let candidates = candidates_from(groups);
    let stored = stored_narrations(conn)?;
    let mut used = HashSet::new();
    let mut issues = Vec::new();
    let mut relinked = 0;

    for narration in stored {
        if touched.contains(&narration.book_id) || groups.contains_key(&narration.content_hash) {
            continue;
        }

        let expected = expected_file_names(narration.shape, &narration.path, &narration.chapters);
        match find_match(source, &narration, &candidates, &used)? {
            Match::One(candidate) => {
                apply(conn, &narration, &candidate)?;
                used.insert(candidate.path.clone());
                narrations.remove(&narration.content_hash);
                narrations.insert(
                    candidate.content_hash.clone(),
                    ExistingNarration {
                        book_id: narration.book_id,
                        auto_pair: narration.auto_pair,
                    },
                );
                touched.insert(narration.book_id);
                relinked += 1;
            }
            Match::Ambiguous => issues.push(NarrationIssue {
                book_id: narration.book_id,
                files: expected,
                reason: NarrationIssueReason::Ambiguous,
            }),
            Match::None => issues.push(NarrationIssue {
                book_id: narration.book_id,
                files: expected,
                reason: NarrationIssueReason::Missing,
            }),
        }
    }

    Ok(RelinkResult { relinked, issues })
}

enum Match {
    One(Box<Candidate>),
    Ambiguous,
    None,
}

fn find_match(
    source: &dyn FileSource,
    narration: &MissingNarration,
    candidates: &[Candidate],
    used: &HashSet<String>,
) -> Result<Match> {
    let candidates: Vec<&Candidate> = candidates
        .iter()
        .filter(|candidate| !used.contains(&candidate.path))
        .collect();
    // 1. The same bytes, or the same cheap set fingerprint.
    let identity: Vec<&Candidate> = candidates
        .iter()
        .copied()
        .filter(|candidate| {
            candidate.content_hash == narration.content_hash
                || narration
                    .quick_key
                    .as_deref()
                    .is_some_and(|key| key == candidate.quick_key)
        })
        .collect();
    if !identity.is_empty() {
        return Ok(pick(identity));
    }

    // 2. The exact file names, anywhere in the tree.
    let expected = expected_file_names(narration.shape, &narration.path, &narration.chapters);
    let names: Vec<&Candidate> = candidates
        .iter()
        .copied()
        .filter(|candidate| {
            if narration.shape == NarrationShape::Mp3Set {
                candidate.is_set && candidate.member_names == expected
            } else {
                !candidate.is_set && expected.first().is_some_and(|name| candidate.name == *name)
            }
        })
        .collect();
    if !names.is_empty() {
        return Ok(pick(names));
    }

    // 3. A lone container with the same declared duration.
    let Some(duration_ms) = narration.duration_ms.filter(|duration| *duration > 0) else {
        return Ok(Match::None);
    };
    let mut durations: HashMap<String, Option<i64>> = HashMap::new();
    let mut same_duration = Vec::new();
    for candidate in candidates
        .iter()
        .copied()
        .filter(|candidate| !candidate.is_set)
    {
        if candidate_duration(source, candidate, &mut durations) == Some(duration_ms) {
            same_duration.push(candidate);
        }
    }
    Ok(if same_duration.is_empty() {
        Match::None
    } else {
        pick(same_duration)
    })
}

fn pick(candidates: Vec<&Candidate>) -> Match {
    match candidates.as_slice() {
        [only] => Match::One(Box::new((*only).clone())),
        _ => Match::Ambiguous,
    }
}

fn candidate_duration(
    source: &dyn FileSource,
    candidate: &Candidate,
    cache: &mut HashMap<String, Option<i64>>,
) -> Option<i64> {
    if let Some(duration) = candidate.duration_ms {
        return Some(duration);
    }
    if let Some(cached) = cache.get(&candidate.path) {
        return *cached;
    }
    let duration = source.read_file(&candidate.handle).ok().and_then(|bytes| {
        metadata::extract(BookFormat::Audio, &bytes, &candidate.name)
            .ok()
            .and_then(|parsed| parsed.duration_ms)
    });
    cache.insert(candidate.path.clone(), duration);
    duration
}

/// Write the repaired identity and paths on the narration row.
fn apply(conn: &Connection, narration: &MissingNarration, candidate: &Candidate) -> Result<()> {
    let chapters = if candidate.is_set {
        candidate
            .set_chapters
            .clone()
            .or_else(|| relabel_set_chapters(narration, candidate))
    } else {
        Some(relabel_container_chapters(narration, &candidate.path))
    };
    let duration_ms = candidate
        .set_duration_ms
        .or(candidate.duration_ms)
        .or(narration.duration_ms);
    conn.execute(
        "UPDATE narrations
         SET path = ?1, content_hash = ?2, quick_key = ?3, shape = ?4,
             duration_ms = ?5, chapters = COALESCE(?6, chapters), missing = 0
         WHERE book_id = ?7",
        params![
            candidate.path,
            candidate.content_hash,
            candidate.quick_key,
            candidate.shape.as_str(),
            duration_ms,
            chapters,
            narration.book_id,
        ],
    )?;
    Ok(())
}

/// A set found through its quick key keeps its stored durations and gains the
/// new file paths.
fn relabel_set_chapters(narration: &MissingNarration, candidate: &Candidate) -> Option<String> {
    if candidate.member_paths.len() != narration.chapters.len() {
        return None;
    }
    let mut chapters = Vec::with_capacity(narration.chapters.len());
    let mut started = 0i64;
    for (stored, path) in narration.chapters.iter().zip(&candidate.member_paths) {
        chapters.push(StoredNarrationChapter {
            title: stored.title.clone(),
            path: path.clone(),
            start_ms: started,
            duration_ms: stored.duration_ms,
        });
        started += stored.duration_ms;
    }
    serde_json::to_string(&chapters).ok()
}

/// A moved container keeps its own chapter marks but points them at the new
/// file.
fn relabel_container_chapters(narration: &MissingNarration, path: &str) -> String {
    let chapters: Vec<StoredNarrationChapter> = narration
        .chapters
        .iter()
        .map(|stored| StoredNarrationChapter {
            title: stored.title.clone(),
            path: path.to_owned(),
            start_ms: stored.start_ms,
            duration_ms: stored.duration_ms,
        })
        .collect();
    serde_json::to_string(&chapters).unwrap_or_else(|_| "[]".to_owned())
}

fn candidates_from(groups: &HashMap<String, Vec<HashedFile>>) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for file in groups.values().flatten() {
        if file.scanned.format != BookFormat::Audio {
            continue;
        }
        let candidate = Candidate::from_file(file);
        if seen.insert(candidate.path.clone()) {
            candidates.push(candidate);
        }
    }
    candidates
}

fn stored_narrations(conn: &Connection) -> Result<Vec<MissingNarration>> {
    let mut statement = conn.prepare(
        "SELECT book_id, content_hash, quick_key, shape, path, duration_ms, chapters, auto_pair
         FROM narrations",
    )?;
    let rows = statement.query_map([], |row| {
        let shape: String = row.get(3)?;
        let chapters_json: String = row.get(6)?;
        Ok(MissingNarration {
            book_id: row.get(0)?,
            content_hash: row.get(1)?,
            quick_key: row.get(2)?,
            shape: NarrationShape::from_code(&shape).unwrap_or(NarrationShape::M4b),
            path: row.get(4)?,
            duration_ms: row.get(5)?,
            chapters: serde_json::from_str(&chapters_json).unwrap_or_default(),
            auto_pair: row.get::<_, i64>(7)? != 0,
        })
    })?;
    Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// The file names a missing narration expected, in listening order.
pub(super) fn expected_file_names(
    shape: NarrationShape,
    path: &str,
    chapters: &[StoredNarrationChapter],
) -> Vec<String> {
    if shape == NarrationShape::Mp3Set && !chapters.is_empty() {
        return chapters
            .iter()
            .map(|chapter| basename(&chapter.path).to_owned())
            .collect();
    }
    vec![basename(path).to_owned()]
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(path: &str) -> StoredNarrationChapter {
        StoredNarrationChapter {
            title: String::new(),
            path: path.to_owned(),
            start_ms: 0,
            duration_ms: 1,
        }
    }

    #[test]
    fn expected_names_keep_listening_order_and_never_a_full_path() {
        let chapters = [chapter("Old/02.mp3"), chapter("Old/01.mp3")];
        assert_eq!(
            expected_file_names(NarrationShape::Mp3Set, "Old", &chapters),
            vec!["02.mp3", "01.mp3"]
        );
        assert_eq!(
            expected_file_names(NarrationShape::M4b, "Deep/Voice.m4b", &[]),
            vec!["Voice.m4b"]
        );
    }
}
