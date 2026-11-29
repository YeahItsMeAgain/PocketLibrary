//! Scanning a library folder and reconciling it with the catalogue.

use std::collections::{HashMap, HashSet};
use std::fs;

use rusqlite::params;

use super::pairing::{folder_of, merge_narration, normalise, normalise_authors, source_extras};
use super::placement::{NewBook, allocate_slot, insert_book, load_shelf_slots};
use super::{Service, read_setting, shelf_capacity, unix_timestamp};
use crate::error::Result;
use crate::models::{BookFormat, CoverSource, Placement, ScanIssue, ScanIssueReason, ScanReport};
use crate::source::{FileSource, ScannedBook, collect_books};
use crate::{cover, identity, metadata};

const COVER_RENDERER_VERSION: &str = "cover_renderer_version";
/// Bump when cover extraction changes enough that cached covers must be made
/// again. Version 2 skips PDF title pages in favour of a jacket-like page.
const COVER_RENDERER_VERSION_CURRENT: &str = "2";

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

            if let Some(content_hash) = known_quick_keys.get(&quick_key) {
                hashed.push(HashedFile {
                    quick_key,
                    content_hash: content_hash.clone(),
                    scanned: file,
                });
                continue;
            }

            match source.read_file(&file.handle) {
                Ok(bytes) => hashed.push(HashedFile {
                    quick_key: identity::quick_key(&bytes),
                    content_hash: identity::content_hash(&bytes),
                    scanned: file,
                }),
                Err(_) => skipped.push(ScanIssue {
                    name: file.name,
                    reason: ScanIssueReason::Unreadable,
                }),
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
        {
            let mut statement =
                tx.prepare("SELECT content_hash, book_id, auto_pair FROM narrations")?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    ExistingNarration {
                        book_id: row.get(1)?,
                        auto_pair: row.get::<_, i64>(2)? != 0,
                    },
                ))
            })?;
            for row in rows {
                let (hash, narration) = row?;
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
        let mut touched: HashSet<String> = HashSet::new();
        let mut touched_narrations: HashSet<String> = HashSet::new();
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

        for hash in &order {
            let group = &groups[hash];
            let representative = &group[0];
            if representative.scanned.format != BookFormat::Audio {
                continue;
            }

            let known = narrations.get(hash).cloned();
            if let Some(narration) = known {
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
                    let target = (narration.auto_pair && labels == 0 && !has_position).then(|| {
                        pick_candidate(
                            &representative.scanned,
                            &audio_title,
                            &audio_authors,
                            &candidates,
                        )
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
                             SET path = ?1, quick_key = ?2, missing = 0
                             WHERE book_id = ?3",
                            params![
                                representative.scanned.path,
                                representative.quick_key,
                                target_id
                            ],
                        )?;
                        touched_narrations.insert(hash.clone());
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
                        if representative.scanned.path != known_book.path {
                            tx.execute(
                                "UPDATE books SET path = ?1, quick_key = ?2 WHERE id = ?3",
                                params![
                                    representative.scanned.path,
                                    representative.quick_key,
                                    known_book.id
                                ],
                            )?;
                            relinked += 1;
                        }
                    }
                }

                tx.execute(
                    "UPDATE narrations
                     SET path = ?1, quick_key = ?2, missing = 0
                     WHERE book_id = ?3",
                    params![
                        representative.scanned.path,
                        representative.quick_key,
                        narration.book_id
                    ],
                )?;
                touched_narrations.insert(hash.clone());
                continue;
            }

            // An audio Book from before narration rows existed: keep its slot
            // and give it the narration it lacks.
            if let Some(known) = existing.get(hash) {
                touched.insert(hash.clone());
                let duration_ms =
                    parse_audio_duration(source, &representative.scanned, &mut skipped);
                if let Some(duration_ms) = duration_ms {
                    tx.execute(
                        "INSERT INTO narrations (
                             book_id, path, content_hash, shape, duration_ms, source, added_at, quick_key
                         ) VALUES (?1, ?2, ?3, ?4, ?5, 'scan', ?6, ?7)",
                        params![
                            known.id,
                            representative.scanned.path,
                            hash,
                            narration_shape(&representative.scanned.name),
                            duration_ms,
                            now,
                            representative.quick_key,
                        ],
                    )?;
                    touched_narrations.insert(hash.clone());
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

            // Co-location, or a normalised title and identical authors, and
            // only when exactly one unpaired reading file answers.
            if let Some(target) = pick_candidate(
                &representative.scanned,
                parsed.title.as_deref().unwrap_or_default(),
                &parsed.authors,
                &candidates,
            ) {
                let target_id = candidates[target].book_id;
                tx.execute(
                    "INSERT INTO narrations (
                         book_id, path, content_hash, shape, duration_ms, source, added_at, quick_key
                     ) VALUES (?1, ?2, ?3, ?4, ?5, 'scan', ?6, ?7)",
                    params![
                        target_id,
                        representative.scanned.path,
                        hash,
                        narration_shape(&representative.scanned.name),
                        parsed.duration_ms,
                        now,
                        representative.quick_key,
                    ],
                )?;
                candidates[target].has_narration = true;
                touched_narrations.insert(hash.clone());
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
                     book_id, path, content_hash, shape, duration_ms, source, added_at, quick_key
                 ) VALUES (?1, ?2, ?3, ?4, ?5, 'scan', ?6, ?7)",
                params![
                    book_id,
                    representative.scanned.path,
                    hash,
                    narration_shape(&representative.scanned.name),
                    parsed.duration_ms,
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
            touched_narrations.insert(hash.clone());
            added += 1;
        }

        // A recording whose files left the folder leaves the Book in place and
        // is marked missing; putting them back clears the mark.
        for (hash, narration) in &narrations {
            if touched_narrations.contains(hash) {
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
            placements,
        })
    }
}

fn parse_audio_duration(
    source: &dyn FileSource,
    scanned: &ScannedBook,
    skipped: &mut Vec<ScanIssue>,
) -> Option<i64> {
    let bytes = source.read_file(&scanned.handle).ok()?;
    match metadata::extract(scanned.format, &bytes, &scanned.name) {
        Ok(parsed) => Some(parsed.duration_ms.unwrap_or(0)),
        Err(reason) => {
            skipped.push(ScanIssue {
                name: scanned.name.clone(),
                reason,
            });
            None
        }
    }
}

#[derive(Clone)]
struct ReadingCandidate {
    book_id: i64,
    path: String,
    title: String,
    authors: Vec<String>,
    has_narration: bool,
}

fn load_candidates(
    conn: &rusqlite::Connection,
    present_text: &HashSet<String>,
) -> Result<Vec<ReadingCandidate>> {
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
            ReadingCandidate {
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

/// The one reading file a narration may join, if there is exactly one.
///
/// Co-location wins outright when it names a single candidate. Otherwise an
/// exact normalised title with an identical author list must name exactly one.
/// Two answers, or none, pair nothing.
fn pick_candidate(
    audio: &ScannedBook,
    title: &str,
    authors: &[String],
    candidates: &[ReadingCandidate],
) -> Option<usize> {
    let folder = folder_of(&audio.path);
    let local: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| !candidate.has_narration && folder_of(&candidate.path) == folder)
        .map(|(index, _)| index)
        .collect();
    if local.len() == 1 {
        return Some(local[0]);
    }

    let wanted_title = normalise(title);
    let wanted_authors = normalise_authors(authors);
    if wanted_title.is_empty() {
        return None;
    }
    let matching: Vec<usize> = candidates
        .iter()
        .enumerate()
        .filter(|(_, candidate)| {
            !candidate.has_narration
                && normalise(&candidate.title) == wanted_title
                && normalise_authors(&candidate.authors) == wanted_authors
        })
        .map(|(index, _)| index)
        .collect();
    if matching.len() == 1 {
        Some(matching[0])
    } else {
        None
    }
}

/// Which audio shape a file is, from its extension. The scan only takes the
/// MP4 container; a folder of MP3s is grouped into a set by its own ticket.
fn narration_shape(name: &str) -> &'static str {
    match name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("m4a") => "m4a",
        _ => "m4b",
    }
}

struct HashedFile {
    scanned: ScannedBook,
    content_hash: String,
    quick_key: String,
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
struct ExistingNarration {
    book_id: i64,
    auto_pair: bool,
}
