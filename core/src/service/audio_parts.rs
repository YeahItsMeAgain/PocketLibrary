//! Loose audio parts that name a number are one narration.
//!
//! The scan groups the files a source found into Books. A folder of MP3s is
//! the long-standing case and lives in [`super::mp3_set`]; this module holds
//! the loose one, where `…Part 1.mp3` and `…Part 2.mp3` sit in the library
//! root or beside unrelated files and still belong together. It also keeps the
//! one-file hashing both paths share.

use std::collections::HashMap;

use super::mp3_set::{
    AudioSet, HashedFile, QuickFile, build_mp3_set, is_mp3_file, loose_set_scanned, set_members,
};
use crate::identity;
use crate::models::{ScanIssue, ScanIssueReason};
use crate::source::{FileSource, ScannedBook};

/// Hash one standing file: an unchanged quick key reuses its identity, and a
/// loose MP3 is read only when its bytes are not already known.
pub(super) fn hash_one(
    source: &dyn FileSource,
    file: ScannedBook,
    quick_key: String,
    known_quick_keys: &HashMap<String, String>,
    hashed: &mut Vec<HashedFile>,
    skipped: &mut Vec<ScanIssue>,
) {
    if let Some(content_hash) = known_quick_keys.get(&quick_key) {
        hashed.push(HashedFile {
            quick_key,
            content_hash: content_hash.clone(),
            scanned: file,
            set: None,
        });
        return;
    }
    match source.read_file(&file.handle) {
        Ok(bytes) => {
            let set = is_mp3_file(&file.name)
                .then(|| super::mp3_set::single_mp3_set(&bytes, &file))
                .flatten();
            if is_mp3_file(&file.name) && set.is_none() {
                skipped.push(ScanIssue {
                    name: file.name,
                    reason: ScanIssueReason::InvalidAudio,
                });
                return;
            }
            hashed.push(HashedFile {
                quick_key,
                content_hash: identity::content_hash(&bytes),
                scanned: file,
                set,
            });
        }
        Err(_) => skipped.push(ScanIssue {
            name: file.name,
            reason: ScanIssueReason::Unreadable,
        }),
    }
}

/// Turn the loose name-numbered files into sets, and hand a lone part back to
/// the ordinary one-file path.
pub(super) fn loose_part_sets(
    source: &dyn FileSource,
    known_quick_keys: &HashMap<String, String>,
    mut groups: HashMap<String, (String, Vec<(u32, QuickFile)>)>,
    hashed: &mut Vec<HashedFile>,
    skipped: &mut Vec<ScanIssue>,
) {
    let mut bases: Vec<String> = groups.keys().cloned().collect();
    bases.sort();
    for base in bases {
        let Some((display, mut members)) = groups.remove(&base) else {
            continue;
        };
        members.sort_by_key(|(part, _)| *part);
        // Two files claiming the same part are a duplicate, not a chapter pair.
        members.dedup_by_key(|(part, _)| *part);
        let files: Vec<QuickFile> = members.into_iter().map(|(_, file)| file).collect();
        if files.len() < 2 {
            if let Some(file) = files.into_iter().next() {
                let quick_key = file.quick_key.clone();
                hash_one(
                    source,
                    file.scanned,
                    quick_key,
                    known_quick_keys,
                    hashed,
                    skipped,
                );
            }
            continue;
        }

        let quick_pairs: Vec<(String, u64)> = files
            .iter()
            .map(|file| (file.quick_key.clone(), file.quick.length))
            .collect();
        let set_quick_key = identity::set_quick_key(&quick_pairs);
        let scanned = loose_set_scanned(&display, &files);

        if let Some(content_hash) = known_quick_keys.get(&set_quick_key) {
            hashed.push(HashedFile {
                quick_key: set_quick_key,
                content_hash: content_hash.clone(),
                scanned,
                set: Some(AudioSet {
                    folder: None,
                    duration_ms: None,
                    chapters: None,
                    members: set_members(&files),
                }),
            });
            continue;
        }

        if let Some(file) = build_mp3_set(source, &files, None, &display, &set_quick_key, skipped) {
            hashed.push(file);
        }
    }
}
