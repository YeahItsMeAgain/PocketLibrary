//! Scanning a library folder and reconciling it with the catalogue.

use std::collections::{HashMap, HashSet};
use std::fs;

use rusqlite::params;

use super::mp3_set::{
    AudioSet, HashedFile, QuickFile, build_mp3_set, is_mp3_file, loose_set_scanned, natural_cmp,
    part_marker, refreshed_set_chapters, set_members, set_scanned, single_mp3_set,
};
use super::pairing::{PairCandidate, folder_of, merge_narration, pick_pair_target, source_extras};
use super::placement::{NewBook, allocate_slot, insert_book, load_shelf_slots};
use super::{Service, read_setting, shelf_capacity, unix_timestamp};
use crate::error::Result;
use crate::models::{
    BookFormat, CoverSource, NarrationShape, Placement, ScanIssue, ScanIssueReason, ScanReport,
};
use crate::source::{FileSource, ScannedBook, collect_books};
use crate::{cover, identity, metadata};

const COVER_RENDERER_VERSION: &str = "cover_renderer_version";
/// Bump when cover extraction changes enough that cached covers must be made
/// again. Version 2 skips PDF title pages in favour of a cover-like page.
const COVER_RENDERER_VERSION_CURRENT: &str = "2";

/// Hash one standing file: an unchanged quick key reuses its identity, and a
/// loose MP3 is read only when its bytes are not already known.
fn hash_one(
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
                .then(|| single_mp3_set(&bytes, &file))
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

impl Service {
    /// Walk `source` and reconcile the catalog with it by content hash.
    ///
    /// A renamed or moved file keeps its book id, shelf and reading state.
    /// Identical bytes at two paths produce one book. New hashes are parsed and
    /// placed on the lowest shelf with room. Hashes that vanished are marked
    /// finished and keep their records and spines. Running this twice changes
    /// nothing.
    ///
    /// Text files are reconciled first so a narration can see every reading
    /// file in the same scan, whichever file arrived first. A narration keeps
    /// its identity in `narrations.content_hash`, never in `books`, so a paired
    /// recording is recognised on every later scan instead of becoming a new
    /// audio-only Book.
    pub fn scan(&self, source: &dyn FileSource) -> Result<ScanReport> {
        let collected = collect_books(source)?;
        let found = collected.books;
        let now = unix_timestamp();
        // Files the walker recognised but refuses, such as DRM'd audio.
        let mut skipped = collected.rejected;
        let mut hashed = Vec::with_capacity(found.len());

        // Quick keys already in the catalog let an unchanged rescan skip the
        // full read entirely. The full hash still decides duplicates.
        let known_quick_keys = {
            let conn = self.connection()?;
            let mut known: HashMap<String, String> = HashMap::new();
            let mut statement = conn
                .prepare("SELECT quick_key, content_hash FROM books WHERE quick_key IS NOT NULL")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (quick_key, hash) = row?;
                known.insert(quick_key, hash);
            }
            // A paired narration is not a books row, but its identity must be
            // known here too or every rescan would read the whole recording
            // again and try to create an audio-only Book for it.
            let mut statement = conn.prepare(
                "SELECT quick_key, content_hash FROM narrations WHERE quick_key IS NOT NULL",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (quick_key, hash) = row?;
                known.insert(quick_key, hash);
            }
            known
        };

        // MP3 chapters are grouped by folder before they are hashed: a folder
        // is one narration whose identity is the ordered set, not one Book per
        // file. A loose MP3 at the library root has no set to join.
        let mut mp3_by_folder: HashMap<String, Vec<QuickFile>> = HashMap::new();
        // Loose MP3s at the library root that name a part join their siblings:
        // "…Part1.mp3" and "…Part2.mp3" are one narration, not two Books.
        let mut mp3_by_base: HashMap<String, (String, Vec<(u32, QuickFile)>)> = HashMap::new();

        for file in found {
            let quick = match source.read_quick(&file.handle) {
                Ok(quick) => quick,
                Err(_) => {
                    skipped.push(ScanIssue {
                        name: file.name,
                        reason: ScanIssueReason::Unreadable,
                    });
                    continue;
                }
            };
            let quick_key = identity::quick_key_from_parts(quick.length, &quick.head, &quick.tail);
            let folder = folder_of(&file.path).to_owned();
            if is_mp3_file(&file.name) {
                if !folder.is_empty() {
                    mp3_by_folder.entry(folder).or_default().push(QuickFile {
                        scanned: file,
                        quick,
                        quick_key,
                    });
                    continue;
                }
                if let Some((base, part)) = part_marker(&file.name) {
                    mp3_by_base
                        .entry(base.to_ascii_lowercase())
                        .or_insert_with(|| (base, Vec::new()))
                        .1
                        .push((
                            part,
                            QuickFile {
                                scanned: file,
                                quick,
                                quick_key,
                            },
                        ));
                    continue;
                }
            }

            hash_one(
                source,
                file,
                quick_key,
                &known_quick_keys,
                &mut hashed,
                &mut skipped,
            );
        }

        let mut mp3_folders: Vec<String> = mp3_by_folder.keys().cloned().collect();
        mp3_folders.sort();
        for folder in mp3_folders {
            let mut files = mp3_by_folder.remove(&folder).unwrap_or_default();
            files.sort_by(|left, right| natural_cmp(&left.scanned.name, &right.scanned.name));
            let quick_pairs: Vec<(String, u64)> = files
                .iter()
                .map(|file| (file.quick_key.clone(), file.quick.length))
                .collect();
            let set_quick_key = identity::set_quick_key(&quick_pairs);
            let scanned = set_scanned(&folder, &files);

            if let Some(content_hash) = known_quick_keys.get(&set_quick_key) {
                hashed.push(HashedFile {
                    quick_key: set_quick_key,
                    content_hash: content_hash.clone(),
                    scanned,
                    set: Some(AudioSet {
                        folder: Some(folder),
                        duration_ms: None,
                        chapters: None,
                        members: set_members(&files),
                    }),
                });
                continue;
            }

            if let Some(file) = build_mp3_set(
                source,
                &files,
                Some(&folder),
                &crate::service::mp3_set::folder_name(&folder),
                &set_quick_key,
                &mut skipped,
            ) {
                hashed.push(file);
            }
        }

        let mut mp3_bases: Vec<String> = mp3_by_base.keys().cloned().collect();
        mp3_bases.sort();
        for base in mp3_bases {
            let (display, mut members) = mp3_by_base
                .remove(&base)
                .unwrap_or_else(|| (base.clone(), Vec::new()));
            members.sort_by_key(|(part, _)| *part);
            // Two files claiming the same part are a duplicate, not a chapter
            // pair; the later one keeps its own bookshelf row if its bytes
            // differ, which the content grouping catches below.
            members.dedup_by_key(|(part, _)| *part);
            let files: Vec<QuickFile> = members.into_iter().map(|(_, file)| file).collect();
            if files.len() < 2 {
                let Some(file) = files.into_iter().next() else {
                    continue;
                };
                let quick_key = file.quick_key.clone();
                hash_one(
                    source,
                    file.scanned,
                    quick_key,
                    &known_quick_keys,
                    &mut hashed,
                    &mut skipped,
                );
                continue;
            }

            let quick_pairs: Vec<(String, u64)> = files
                .iter()
                .map(|file| (file.quick_key.clone(), file.quick.length))
                .collect();
            let set_quick_key = identity::set_quick_key(&quick_pairs);
            let title = display;
            let scanned = loose_set_scanned(&title, &files);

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

            if let Some(file) =
                build_mp3_set(source, &files, None, &title, &set_quick_key, &mut skipped)
            {
                hashed.push(file);
            }
        }

        // Group by content so one file can never land twice. Groups keep first
        // discovery order, which is path order, so placement is stable.
        let mut order: Vec<String> = Vec::new();
        let mut groups: HashMap<String, Vec<HashedFile>> = HashMap::new();
        for file in hashed {
            let hash = file.content_hash.clone();
            if !groups.contains_key(&hash) {
                order.push(hash.clone());
            }
            groups.entry(hash).or_default().push(file);
        }

        let mut conn = self.connection()?;
        let tx = conn.transaction()?;

        let needs_cover_refresh = read_setting(&tx, COVER_RENDERER_VERSION)?.as_deref()
            != Some(COVER_RENDERER_VERSION_CURRENT);
        let mut existing: HashMap<String, ExistingBook> = HashMap::new();
        {
            let mut statement = tx.prepare(
                "SELECT content_hash, id, path, title, authors, format, cover_source FROM books",
            )?;
            let rows = statement.query_map([], |row| {
                let authors_json: String = row.get(4)?;
                Ok((
                    row.get::<_, String>(0)?,
                    ExistingBook {
                        id: row.get(1)?,
                        path: row.get(2)?,
                        title: row.get(3)?,
                        authors: serde_json::from_str(&authors_json).unwrap_or_default(),
                        format: row.get(5)?,
                        cover_source: row.get(6)?,
                    },
                ))
            })?;
            for row in rows {
                let (hash, book) = row?;
                existing.insert(hash, book);
            }
        }
        // Narration identity lives in its own table, so it must be reconciled
        // separately from the reading file it hangs off.
        let mut narrations: HashMap<String, ExistingNarration> = HashMap::new();
        // A set's identity changes when a chapter is added or removed. Its
        // folder is the stable handle that keeps the same Book through that
        // edit, so an existing set is found by path before its new hash exists.
        let mut existing_sets: HashMap<String, (String, ExistingNarration)> = HashMap::new();
        {
            let mut statement =
                tx.prepare("SELECT content_hash, book_id, auto_pair, path, shape FROM narrations")?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    ExistingNarration {
                        book_id: row.get(1)?,
                        auto_pair: row.get::<_, i64>(2)? != 0,
                    },
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?;
            for row in rows {
                let (hash, narration, path, shape) = row?;
                if shape == "mp3-set" {
                    existing_sets.insert(path, (hash.clone(), narration.clone()));
                }
                narrations.insert(hash, narration);
            }
        }

        let mut shelves = load_shelf_slots(&tx)?;
        let capacity = shelf_capacity(&tx)?;
        let mut added = 0usize;
        let mut removed = 0usize;
        let mut relinked = 0usize;
        let mut duplicates = 0usize;
        let mut placements = Vec::new();
        let mut narration_issues = Vec::new();
        let mut touched: HashSet<String> = HashSet::new();
        let mut touched_narrations: HashSet<i64> = HashSet::new();
        let mut present_text: HashSet<String> = HashSet::new();
        let mut discarded_covers: Vec<String> = Vec::new();

        for hash in &order {
            duplicates += groups[hash].len().saturating_sub(1);
        }

        // Reading files first: a narration can then pair with a Book that this
        // same scan just discovered, whichever file sorted first.
        for hash in &order {
            let group = &groups[hash];
            let representative = &group[0];
            if representative.scanned.format == BookFormat::Audio {
                continue;
            }
            present_text.insert(hash.clone());

            if let Some(known) = existing.get(hash) {
                touched.insert(hash.clone());
                if let Some(title) =
                    metadata::repaired_filename_title(&known.title, &representative.scanned.name)
                {
                    tx.execute(
                        "UPDATE books SET title = ?1 WHERE id = ?2",
                        params![title, known.id],
                    )?;
                }
                if needs_cover_refresh
                    && known.format == BookFormat::Pdf
                    && known.cover_source == Some(CoverSource::Rendered)
                    && let Ok(bytes) = source.read_file(&representative.scanned.handle)
                    && let Ok(parsed) = metadata::extract(
                        representative.scanned.format,
                        &bytes,
                        &representative.scanned.name,
                    )
                {
                    let cached = cover::cover_path(&self.cover_dir, hash);
                    let _ = fs::remove_file(cached);
                    let refreshed = cover::ensure(
                        &self.cover_dir,
                        hash,
                        parsed.cover.as_deref(),
                        if parsed.cover_rendered {
                            CoverSource::Rendered
                        } else {
                            CoverSource::Embedded
                        },
                    );
                    if let Some((cover_path, cover_source)) = refreshed {
                        tx.execute(
                            "UPDATE books SET cover_path = ?1, cover_source = ?2 WHERE id = ?3",
                            params![cover_path.to_string_lossy(), cover_source, known.id],
                        )?;
                    }
                }
                if !group.iter().any(|file| file.scanned.path == known.path) {
                    tx.execute(
                        "UPDATE books SET path = ?1, quick_key = ?2 WHERE content_hash = ?3",
                        params![representative.scanned.path, representative.quick_key, hash],
                    )?;
                    relinked += 1;
                }
                continue;
            }

            let bytes = match source.read_file(&representative.scanned.handle) {
                Ok(bytes) => bytes,
                Err(_) => {
                    skipped.push(ScanIssue {
                        name: representative.scanned.name.clone(),
                        reason: ScanIssueReason::Unreadable,
                    });
                    continue;
                }
            };
            let parsed = match metadata::extract(
                representative.scanned.format,
                &bytes,
                &representative.scanned.name,
            ) {
                Ok(parsed) => parsed,
                Err(reason) => {
                    skipped.push(ScanIssue {
                        name: representative.scanned.name.clone(),
                        reason,
                    });
                    continue;
                }
            };

            let cover = cover::ensure(
                &self.cover_dir,
                hash,
                parsed.cover.as_deref(),
                if parsed.cover_rendered {
                    CoverSource::Rendered
                } else {
                    CoverSource::Embedded
                },
            );

            let (shelf_id, slot_index, shelf_ordinal, appended_shelf) =
                allocate_slot(&tx, &mut shelves, capacity)?;
            insert_book(
                &tx,
                NewBook {
                    scanned: &representative.scanned,
                    content_hash: hash,
                    quick_key: &representative.quick_key,
                    metadata: &parsed,
                    cover: cover.as_ref(),
                    shelf_id,
                    slot_index,
                    added_at: now,
                },
            )?;
            let book_id = tx.last_insert_rowid();
            existing.insert(
                hash.clone(),
                ExistingBook {
                    id: book_id,
                    path: representative.scanned.path.clone(),
                    title: parsed.title.clone().unwrap_or_default(),
                    authors: parsed.authors.clone(),
                    format: representative.scanned.format,
                    cover_source: cover.as_ref().map(|(_, source)| *source),
                },
            );
            placements.push(Placement {
                book_id,
                shelf_id,
                shelf_ordinal,
                appended_shelf,
            });
            touched.insert(hash.clone());
            added += 1;
        }

        // Every reading file present now, with whether it already carries a
        // narration. Only an EPUB can take one; a PDF has fixed pages.
        let mut candidates = load_candidates(&tx, &present_text)?;

        // A paired Book whose recording was moved or renamed would otherwise
        // be declared missing before the audio loop ever sees it. Repair the
        // safe matches first, in the same transaction.
        let relink = super::relink::relink_missing(
            &tx,
            source,
            &groups,
            &mut narrations,
            &mut touched_narrations,
        )?;
        relinked += relink.relinked;
        narration_issues.extend(relink.issues);

        for hash in &order {
            let group = &groups[hash];
            let representative = &group[0];
            if representative.scanned.format != BookFormat::Audio {
                continue;
            }

            // A chapter added or removed changes the set hash. Match the folder
            // instead, then move the same narration and Book to the new
            // identity rather than shelving a second copy of the book.
            let folder_match = if !narrations.contains_key(hash)
                && representative
                    .set
                    .as_ref()
                    .is_some_and(|set| set.duration_ms.is_some())
            {
                representative
                    .set_folder()
                    .and_then(|folder| existing_sets.get(folder))
                    .cloned()
            } else {
                None
            };
            if let Some((old_hash, narration)) = folder_match {
                let set = representative.set.as_ref();
                let duration_ms = set.and_then(|set| set.duration_ms).unwrap_or(0);
                let chapters = set.and_then(|set| set.chapters.as_deref()).unwrap_or("[]");
                tx.execute(
                    "UPDATE narrations
                     SET content_hash = ?1, quick_key = ?2, path = ?3,
                         duration_ms = ?4, chapters = ?5, missing = 0
                     WHERE book_id = ?6",
                    params![
                        hash,
                        representative.quick_key,
                        representative.narration_path(),
                        duration_ms,
                        chapters,
                        narration.book_id,
                    ],
                )?;
                let book_format: BookFormat = tx.query_row(
                    "SELECT format FROM books WHERE id = ?1",
                    [narration.book_id],
                    |row| row.get(0),
                )?;
                if book_format == BookFormat::Audio {
                    let known_book = existing.remove(&old_hash);
                    if let Some(book) = &known_book
                        && let Some(title) = metadata::repaired_filename_title(
                            &book.title,
                            &representative.scanned.name,
                        )
                    {
                        tx.execute(
                            "UPDATE books SET title = ?1 WHERE id = ?2",
                            params![title, book.id],
                        )?;
                    }
                    tx.execute(
                        "UPDATE books
                         SET content_hash = ?1, quick_key = ?2, path = ?3
                         WHERE id = ?4",
                        params![
                            hash,
                            representative.quick_key,
                            representative.narration_path(),
                            narration.book_id,
                        ],
                    )?;
                    if let Some(mut book) = known_book {
                        book.path = representative.narration_path().to_owned();
                        existing.insert(hash.clone(), book);
                    }
                    touched.insert(hash.clone());
                }
                touched_narrations.insert(narration.book_id);
                continue;
            }

            let known = narrations.get(hash).cloned();
            if let Some(narration) = known {
                let refreshed_chapters = representative
                    .set
                    .as_ref()
                    .map(|set| refreshed_set_chapters(&tx, narration.book_id, set))
                    .transpose()?
                    .flatten();
                let book_format: BookFormat = tx.query_row(
                    "SELECT format FROM books WHERE id = ?1",
                    [narration.book_id],
                    |row| row.get(0),
                )?;

                if book_format == BookFormat::Audio {
                    // The recording is still its own Book. If a reading file
                    // has since arrived, pair the two rows now.
                    let (audio_title, audio_authors) = existing
                        .get(hash)
                        .map(|book| (book.title.clone(), book.authors.clone()))
                        .unwrap_or_default();
                    // Never merge away labels or a position the reader gave
                    // the audio row; that merge waits for the Flip's confirm.
                    let (labels, has_position) = source_extras(&tx, narration.book_id)?;
                    let audio_folder = representative
                        .set_folder()
                        .unwrap_or_else(|| folder_of(&representative.scanned.path));
                    let target = (narration.auto_pair && labels == 0 && !has_position).then(|| {
                        pick_pair_target(audio_folder, &audio_title, &audio_authors, &candidates)
                    });
                    if let Some(Some(target)) = target {
                        let target_id = candidates[target].book_id;
                        if let Some(path) = merge_narration(&tx, target_id, narration.book_id)? {
                            discarded_covers.push(path);
                        }
                        existing.remove(hash);
                        candidates[target].has_narration = true;
                        shelves = load_shelf_slots(&tx)?;
                        tx.execute(
                            "UPDATE narrations
                             SET path = ?1, quick_key = ?2,
                                 chapters = COALESCE(?3, chapters), missing = 0
                             WHERE book_id = ?4",
                            params![
                                representative.narration_path(),
                                representative.quick_key,
                                refreshed_chapters.as_deref(),
                                target_id
                            ],
                        )?;
                        touched_narrations.insert(target_id);
                        continue;
                    }

                    touched.insert(hash.clone());
                    if let Some(known_book) = existing.get(hash) {
                        if let Some(title) = metadata::repaired_filename_title(
                            &known_book.title,
                            &representative.scanned.name,
                        ) {
                            tx.execute(
                                "UPDATE books SET title = ?1 WHERE id = ?2",
                                params![title, known_book.id],
                            )?;
                        }
                        if representative.narration_path() != known_book.path {
                            tx.execute(
                                "UPDATE books SET path = ?1, quick_key = ?2 WHERE id = ?3",
                                params![
                                    representative.narration_path(),
                                    representative.quick_key,
                                    known_book.id
                                ],
                            )?;
                            relinked += 1;
                        }
                    }
                }

                // A container owns no chapter rows. Writing the empty list
                // instead of COALESCE clears the synthetic "one chapter per
                // file" list a row carried when it was recorded as a set, so
                // the Listen view stops showing the file's ASIN as a chapter.
                let stored_chapters = if representative.shape() == NarrationShape::Mp3Set.as_str() {
                    refreshed_chapters.as_deref()
                } else {
                    Some("[]")
                };
                tx.execute(
                    "UPDATE narrations
                     SET path = ?1, quick_key = ?2, shape = ?3,
                         chapters = COALESCE(?4, chapters), missing = 0
                     WHERE book_id = ?5",
                    params![
                        representative.narration_path(),
                        representative.quick_key,
                        representative.shape(),
                        stored_chapters,
                        narration.book_id
                    ],
                )?;
                touched_narrations.insert(narration.book_id);
                continue;
            }

            // An audio Book from before narration rows existed: keep its slot
            // and give it the narration it lacks.
            if let Some(known) = existing.get(hash) {
                touched.insert(hash.clone());
                let parsed = if representative.set.is_none() {
                    parse_audio_metadata(source, &representative.scanned, &mut skipped)
                } else {
                    None
                };
                let duration_ms = representative
                    .set
                    .as_ref()
                    .and_then(|set| set.duration_ms)
                    .or_else(|| parsed.as_ref().and_then(|parsed| parsed.duration_ms));
                if let Some(duration_ms) = duration_ms {
                    let chapters = chapters_json(representative, parsed.as_ref());
                    tx.execute(
                        "INSERT INTO narrations (
                             book_id, path, content_hash, shape, duration_ms, chapters,
                             source, added_at, quick_key
                         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'scan', ?7, ?8)",
                        params![
                            known.id,
                            representative.narration_path(),
                            hash,
                            representative.shape(),
                            duration_ms,
                            chapters,
                            now,
                            representative.quick_key,
                        ],
                    )?;
                    touched_narrations.insert(known.id);
                }
                continue;
            }

            let bytes = match source.read_file(&representative.scanned.handle) {
                Ok(bytes) => bytes,
                Err(_) => {
                    skipped.push(ScanIssue {
                        name: representative.scanned.name.clone(),
                        reason: ScanIssueReason::Unreadable,
                    });
                    continue;
                }
            };
            let parsed = match metadata::extract(
                representative.scanned.format,
                &bytes,
                &representative.scanned.name,
            ) {
                Ok(parsed) => parsed,
                Err(reason) => {
                    skipped.push(ScanIssue {
                        name: representative.scanned.name.clone(),
                        reason,
                    });
                    continue;
                }
            };

            let duration_ms = representative
                .set
                .as_ref()
                .and_then(|set| set.duration_ms)
                .or(parsed.duration_ms);
            let chapters = chapters_json(representative, Some(&parsed));
            let shape = representative.shape();

            // Co-location, then a normalised title and identical authors, then
            // the only unpaired reading file in the library. See
            // [`pick_pair_target`] for the order and its guards.
            let audio_folder = representative
                .set_folder()
                .unwrap_or_else(|| folder_of(&representative.scanned.path));
            if let Some(target) = pick_pair_target(
                audio_folder,
                parsed.title.as_deref().unwrap_or_default(),
                &parsed.authors,
                &candidates,
            ) {
                let target_id = candidates[target].book_id;
                tx.execute(
                    "INSERT INTO narrations (
                         book_id, path, content_hash, shape, duration_ms, chapters,
                         source, added_at, quick_key
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'scan', ?7, ?8)",
                    params![
                        target_id,
                        representative.narration_path(),
                        hash,
                        shape,
                        duration_ms,
                        chapters,
                        now,
                        representative.quick_key,
                    ],
                )?;
                candidates[target].has_narration = true;
                touched_narrations.insert(target_id);
                continue;
            }

            // No certain match: the narration is an Audiobook of its own and
            // the Flip will offer Pair narration against it.
            let cover = cover::ensure(&self.cover_dir, hash, None, CoverSource::Generated);
            let (shelf_id, slot_index, shelf_ordinal, appended_shelf) =
                allocate_slot(&tx, &mut shelves, capacity)?;
            insert_book(
                &tx,
                NewBook {
                    scanned: &representative.scanned,
                    content_hash: hash,
                    quick_key: &representative.quick_key,
                    metadata: &parsed,
                    cover: cover.as_ref(),
                    shelf_id,
                    slot_index,
                    added_at: now,
                },
            )?;
            let book_id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO narrations (
                     book_id, path, content_hash, shape, duration_ms, chapters,
                     source, added_at, quick_key
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'scan', ?7, ?8)",
                params![
                    book_id,
                    representative.narration_path(),
                    hash,
                    shape,
                    duration_ms,
                    chapters,
                    now,
                    representative.quick_key,
                ],
            )?;
            existing.insert(
                hash.clone(),
                ExistingBook {
                    id: book_id,
                    path: representative.scanned.path.clone(),
                    title: parsed.title.clone().unwrap_or_default(),
                    authors: parsed.authors.clone(),
                    format: BookFormat::Audio,
                    cover_source: cover.as_ref().map(|(_, source)| *source),
                },
            );
            placements.push(Placement {
                book_id,
                shelf_id,
                shelf_ordinal,
                appended_shelf,
            });
            touched.insert(hash.clone());
            touched_narrations.insert(book_id);
            added += 1;
        }

        // A recording whose files left the folder leaves the Book in place and
        // is marked missing; putting them back clears the mark.
        for narration in narrations.values() {
            if touched_narrations.contains(&narration.book_id) {
                continue;
            }
            tx.execute(
                "UPDATE narrations SET missing = 1 WHERE book_id = ?1",
                [narration.book_id],
            )?;
        }

        for (hash, known) in &existing {
            if touched.contains(hash) {
                continue;
            }
            // A finished book stays finished. For the first transition, update
            // only the status so an in-progress read keeps its progress and
            // manual/automatic source.
            let changed = tx.execute(
                "INSERT INTO reading_state (book_id, status, status_source, progress, finished_at)
                 VALUES (?1, 'finished', 'auto', 1, ?2)
                 ON CONFLICT(book_id) DO UPDATE SET
                     status = 'finished',
                     finished_at = excluded.finished_at
                 WHERE reading_state.status <> 'finished'",
                params![known.id, now],
            )?;
            removed += changed;
        }

        if needs_cover_refresh {
            tx.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                params![
                    COVER_RENDERER_VERSION,
                    COVER_RENDERER_VERSION_CURRENT,
                    unix_timestamp()
                ],
            )?;
        }

        let total: i64 = tx.query_row("SELECT COUNT(*) FROM books", [], |row| row.get(0))?;
        tx.commit()?;
        for path in discarded_covers {
            let _ = fs::remove_file(path);
        }

        Ok(ScanReport {
            total: total as usize,
            added,
            relinked,
            removed,
            duplicates,
            skipped,
            narration_issues,
            placements,
        })
    }
}

fn parse_audio_metadata(
    source: &dyn FileSource,
    scanned: &ScannedBook,
    skipped: &mut Vec<ScanIssue>,
) -> Option<metadata::ParsedMetadata> {
    let bytes = source.read_file(&scanned.handle).ok()?;
    match metadata::extract(scanned.format, &bytes, &scanned.name) {
        Ok(parsed) => Some(parsed),
        Err(reason) => {
            skipped.push(ScanIssue {
                name: scanned.name.clone(),
                reason,
            });
            None
        }
    }
}

/// The persisted chapter list for a narration.
///
/// A folder set already carries one per file. A single container's marks are
/// read from its own atom and stored as absolute starts, so the Listen view can
/// seek without knowing the shape.
fn chapters_json(representative: &HashedFile, parsed: Option<&metadata::ParsedMetadata>) -> String {
    if let Some(chapters) = representative
        .set
        .as_ref()
        .and_then(|set| set.chapters.as_deref())
    {
        return chapters.to_owned();
    }
    let Some(parsed) = parsed else {
        return "[]".to_owned();
    };
    if parsed.chapters.is_empty() {
        return "[]".to_owned();
    }
    let path = representative.narration_path();
    let stored: Vec<crate::models::StoredNarrationChapter> = parsed
        .chapters
        .iter()
        .map(|chapter| crate::models::StoredNarrationChapter {
            title: chapter.title.clone(),
            path: path.to_owned(),
            start_ms: chapter.start_ms,
            duration_ms: chapter.duration_ms,
        })
        .collect();
    serde_json::to_string(&stored).unwrap_or_else(|_| "[]".to_owned())
}

fn load_candidates(
    conn: &rusqlite::Connection,
    present_text: &HashSet<String>,
) -> Result<Vec<PairCandidate>> {
    let mut statement = conn.prepare(
        "SELECT b.id, b.content_hash, b.path, b.title, b.authors,
                EXISTS(SELECT 1 FROM narrations n WHERE n.book_id = b.id)
         FROM books b
         WHERE b.format = 'epub'",
    )?;
    let rows = statement.query_map([], |row| {
        let hash: String = row.get(1)?;
        let authors_json: String = row.get(4)?;
        Ok((
            hash,
            PairCandidate {
                book_id: row.get(0)?,
                path: row.get(2)?,
                title: row.get(3)?,
                authors: serde_json::from_str(&authors_json).unwrap_or_default(),
                has_narration: row.get(5)?,
            },
        ))
    })?;
    let mut candidates = Vec::new();
    for row in rows {
        let (hash, candidate) = row?;
        if present_text.contains(&hash) {
            candidates.push(candidate);
        }
    }
    Ok(candidates)
}

#[derive(Clone)]
struct ExistingBook {
    id: i64,
    path: String,
    title: String,
    authors: Vec<String>,
    format: BookFormat,
    cover_source: Option<CoverSource>,
}

#[derive(Clone)]
pub(super) struct ExistingNarration {
    pub(super) book_id: i64,
    pub(super) auto_pair: bool,
}
