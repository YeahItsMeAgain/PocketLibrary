//! Tidy an existing flat library into the documented folder tree.
//!
//! The plan is persisted before the first move and every completed step is
//! committed with the path update that belongs to it, so an interrupted run
//! resumes instead of copying a file twice. Only paths the catalogue already
//! knows, and only library-relative ones, can enter the plan.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};

use super::pairing::{folder_of, pick_pair_target, unpaired_text_books};
use super::{Service, read_setting, unix_timestamp};
use crate::download::DownloadSink;
use crate::error::{Error, Result};
use crate::library_layout::{
    TIDY_PLAN_SETTING, TIDY_PLAN_VERSION, TidyEntry, TidyFailure, TidyKind, TidyPlan, TidyProgress,
    TidyReport, basename, book_folder, is_safe_relative_path, join, unique_book_folder,
    unique_file_name,
};
use crate::models::{BookFormat, Download, NarrationShape, StoredNarrationChapter};

#[derive(Clone)]
struct LayoutBook {
    id: i64,
    path: String,
    format: BookFormat,
    title: String,
    authors: Vec<String>,
    series: Option<String>,
    set_folder: bool,
}

#[derive(Clone)]
struct LayoutNarration {
    book_id: i64,
    path: String,
    folder: bool,
    chapters: Vec<StoredNarrationChapter>,
}

impl Service {
    /// The folder a new text download should land in.
    ///
    /// The acquisition supplies the author and title; a series only becomes
    /// available after the file is read, so a later Tidy can still add it.
    pub fn download_folder(&self, authors: &[String], title: &str) -> Result<String> {
        let conn = self.connection()?;
        let taken = book_folders(&conn)?;
        Ok(unique_book_folder(
            &book_folder(authors, None, title),
            &taken,
        ))
    }

    /// The folder a new narration should land in.
    ///
    /// A narration that the shared pairing rule would attach to an existing
    /// text Book goes into that Book's own folder. Otherwise it gets its own
    /// Book folder, numbered if the title is already taken.
    pub fn audio_download_folder(&self, download: &Download) -> Result<String> {
        let conn = self.connection()?;
        let candidates = unpaired_text_books(&conn)?;
        // A sentinel that no real folder can equal: the illustration of
        // co-location is decided after the files are actually written.
        if let Some(index) =
            pick_pair_target("\u{0}", &download.title, &download.authors, &candidates)
        {
            return Ok(folder_of(&candidates[index].path).to_owned());
        }
        let taken = book_folders(&conn)?;
        Ok(unique_book_folder(
            &book_folder(&download.authors, None, &download.title),
            &taken,
        ))
    }

    /// Move every catalogue-known file into its Book folder.
    ///
    /// Each step is its own transaction: the provider move runs first, then the
    /// stored paths change, then the journal marks the step done. A refused
    /// move leaves both the file and the record where they were and appears in
    /// the report. A re-run loads the journal and continues.
    ///
    /// The catalogue lock is held for the reads and writes of each step and for
    /// nothing else. A move through a document provider is a copy of the whole
    /// file followed by a delete, so a 1 GB narration is minutes of reads and
    /// writes; holding the one connection for that long would stop every other
    /// command — the shelf, the Flip, a page turn — behind it, which is exactly
    /// what made the app look stuck while it filed the library.
    pub fn tidy_library(
        &self,
        files: &dyn DownloadSink,
        progress: &mut dyn FnMut(TidyProgress),
    ) -> Result<TidyReport> {
        let saved = {
            let conn = self.connection()?;
            read_plan(&conn)?
        };
        let mut plan = match saved {
            Some(plan) => plan,
            None => {
                // The catalogue reads only: the provider listing that follows
                // is slow and needs no lock.
                let mut plan = {
                    let conn = self.connection()?;
                    build_plan(&conn)?
                };
                resolve_file_collisions(&mut plan.entries, files);
                order_entries(&mut plan.entries);
                let conn = self.connection()?;
                save_plan(&conn, &plan)?;
                plan
            }
        };

        let total = plan.entries.len();
        let mut report = TidyReport {
            total,
            ..TidyReport::default()
        };

        for index in 0..plan.entries.len() {
            if plan.entries[index].done {
                continue;
            }
            let entry = plan.entries[index].clone();
            let step = run_entry(files, &entry);
            // One file at a time with a breath between them: a library of
            // large narrations is a long copy, and the reader should never
            // meet a burst of them.
            std::thread::sleep(std::time::Duration::from_millis(120));
            let mut progress_now = TidyProgress {
                done: plan.entries.iter().filter(|entry| entry.done).count(),
                total,
                moved: report.moved,
                failed: report.failed,
            };

            match step {
                Step::Apply {
                    actual,
                    moved,
                    already,
                } => {
                    {
                        let mut conn = self.connection()?;
                        let tx = conn.transaction()?;
                        if actual != entry.from {
                            update_paths(&tx, &entry.from, &actual)?;
                        }
                        plan.entries[index].done = true;
                        save_plan_tx(&tx, &plan)?;
                        tx.commit()?;
                    }
                    if moved {
                        report.moved += 1;
                    }
                    if already {
                        report.already += 1;
                    }
                    if entry.kind == TidyKind::File && moved && actual != entry.from {
                        // The old folder may now be empty; removing it is a
                        // cleanup, never a file delete. A provider that keeps a
                        // non-empty folder simply leaves it alone.
                        let _ = files.remove_empty_dir(folder_of(&entry.from));
                    }
                    progress_now.done = plan.entries.iter().filter(|entry| entry.done).count();
                    progress_now.moved = report.moved;
                    progress_now.failed = report.failed;
                    progress(progress_now);
                }
                Step::Failed { reason, complete } => {
                    report.failed += 1;
                    report.failures.push(TidyFailure {
                        path: entry.from.clone(),
                        reason,
                    });
                    if complete {
                        let mut conn = self.connection()?;
                        let tx = conn.transaction()?;
                        plan.entries[index].done = true;
                        save_plan_tx(&tx, &plan)?;
                        tx.commit()?;
                        progress_now.done = plan.entries.iter().filter(|entry| entry.done).count();
                    }
                    progress_now.moved = report.moved;
                    progress_now.failed = report.failed;
                    progress(progress_now);
                }
            }
        }

        report.pending = plan.entries.iter().filter(|entry| !entry.done).count();
        if report.pending == 0 {
            let conn = self.connection()?;
            conn.execute("DELETE FROM settings WHERE key = ?1", [TIDY_PLAN_SETTING])?;
        }
        Ok(report)
    }
}

enum Step {
    Apply {
        actual: String,
        moved: bool,
        already: bool,
    },
    Failed {
        reason: String,
        /// Whether the plan can move past this entry (a file that has gone, for
        /// example) or must retry it on the next run (a refused move).
        complete: bool,
    },
}

fn run_entry(files: &dyn DownloadSink, entry: &TidyEntry) -> Step {
    match entry.kind {
        TidyKind::Folder => match files.create_dir(&entry.to) {
            Ok(()) => Step::Apply {
                actual: entry.to.clone(),
                moved: entry.from != entry.to,
                already: entry.from == entry.to,
            },
            Err(error) => Step::Failed {
                reason: error.to_string(),
                complete: false,
            },
        },
        TidyKind::File => {
            let source = match files.exists(&entry.from) {
                Ok(exists) => exists,
                Err(error) => {
                    return Step::Failed {
                        reason: error.to_string(),
                        complete: false,
                    };
                }
            };
            let target = match files.exists(&entry.to) {
                Ok(exists) => exists,
                Err(error) => {
                    return Step::Failed {
                        reason: error.to_string(),
                        complete: false,
                    };
                }
            };
            if entry.from == entry.to {
                return Step::Apply {
                    actual: entry.to.clone(),
                    moved: false,
                    already: true,
                };
            }
            if !source && target {
                // The move finished but the process stopped before the catalog
                // update; adopt the file that is already in its place.
                return Step::Apply {
                    actual: entry.to.clone(),
                    moved: false,
                    already: true,
                };
            }
            if !source && !target {
                return Step::Failed {
                    reason: "the file is no longer in the library folder".to_owned(),
                    complete: true,
                };
            }
            if target {
                return Step::Failed {
                    reason: "a different file already has the destination name".to_owned(),
                    complete: false,
                };
            }
            match files.move_file(&entry.from, &entry.to) {
                Ok(actual) => Step::Apply {
                    actual,
                    moved: true,
                    already: false,
                },
                Err(error) => Step::Failed {
                    reason: error.to_string(),
                    complete: false,
                },
            }
        }
    }
}

fn build_plan(conn: &Connection) -> Result<TidyPlan> {
    let books = load_books(conn)?;
    let narrations = load_narrations(conn)?;
    let mut taken = Vec::new();
    let mut folders: HashMap<i64, String> = HashMap::new();
    for book in &books {
        let folder = unique_book_folder(
            &book_folder(&book.authors, book.series.as_deref(), &book.title),
            &taken,
        );
        taken.push(folder.clone());
        folders.insert(book.id, folder);
    }

    let mut entries: Vec<TidyEntry> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |from: &str, to: String, kind: TidyKind| {
        if !is_safe_relative_path(from)
            || !is_safe_relative_path(&to)
            || from == to && kind == TidyKind::Folder
        {
            return;
        }
        if seen.insert(from.to_owned()) {
            entries.push(TidyEntry {
                from: from.to_owned(),
                to,
                kind,
                done: false,
            });
        }
    };

    for book in &books {
        let Some(folder) = folders.get(&book.id) else {
            continue;
        };
        if book.set_folder {
            push(&book.path, folder.clone(), TidyKind::Folder);
        } else {
            let target = join(folder, basename(&book.path));
            push(&book.path, target, TidyKind::File);
        }
    }

    for narration in &narrations {
        let Some(folder) = folders.get(&narration.book_id) else {
            continue;
        };
        if narration.folder {
            push(&narration.path, folder.clone(), TidyKind::Folder);
            for chapter in &narration.chapters {
                let target = join(folder, basename(&chapter.path));
                push(&chapter.path, target, TidyKind::File);
            }
        } else {
            // A loose set's parts are separate files wherever they were found;
            // they all belong in the Book's folder together. Moving only the
            // representative would leave the rest behind and split the set.
            let mut members: Vec<String> = narration
                .chapters
                .iter()
                .map(|chapter| chapter.path.clone())
                .collect();
            if !members.contains(&narration.path) {
                members.push(narration.path.clone());
            }
            for path in members {
                let target = join(folder, basename(&path));
                push(&path, target, TidyKind::File);
            }
        }
    }

    Ok(TidyPlan {
        version: TIDY_PLAN_VERSION,
        entries,
    })
}

/// A file's path must be updated before the set folder that contains it, so the
/// folder step runs last and its chapters already point at the new tree.
fn order_entries(entries: &mut [TidyEntry]) {
    entries.sort_by_key(|entry| match entry.kind {
        TidyKind::File => 0,
        TidyKind::Folder => 1,
    });
}

fn resolve_file_collisions(entries: &mut [TidyEntry], files: &dyn DownloadSink) {
    let mut names_by_folder: HashMap<String, Vec<String>> = HashMap::new();
    for entry in entries
        .iter_mut()
        .filter(|entry| entry.kind == TidyKind::File)
    {
        let folder = folder_of(&entry.to).to_lowercase();
        let actual_folder = folder_of(&entry.to).to_owned();
        let names = names_by_folder
            .entry(folder)
            .or_insert_with(|| files.list_dir(&actual_folder).unwrap_or_default());
        let name = basename(&entry.to).to_owned();
        let exists = names
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&name));
        let target_taken = exists && files.exists(&entry.to).unwrap_or(false);
        let source_present = files.exists(&entry.from).unwrap_or(false);
        if target_taken && source_present && entry.from != entry.to {
            let unique = unique_file_name(names, &name);
            entry.to = join(&actual_folder, &unique);
        }
        names.push(basename(&entry.to).to_owned());
    }
}

fn load_books(conn: &Connection) -> Result<Vec<LayoutBook>> {
    let mut statement = conn.prepare(
        "SELECT b.id, b.path, b.format, b.title, b.authors, b.series,
                EXISTS(
                    SELECT 1 FROM narrations n
                    WHERE n.book_id = b.id AND n.shape = 'mp3-set'
                )
         FROM books b ORDER BY b.id",
    )?;
    let rows = statement.query_map([], |row| {
        let authors_json: String = row.get(4)?;
        Ok(LayoutBook {
            id: row.get(0)?,
            path: row.get(1)?,
            format: row.get(2)?,
            title: row.get(3)?,
            authors: serde_json::from_str(&authors_json).unwrap_or_default(),
            series: row.get(5)?,
            set_folder: row.get::<_, i64>(6)? != 0,
        })
    })?;
    let mut books = Vec::new();
    for row in rows {
        books.push(row?);
    }
    // A loose MP3 is an mp3-set but its path is a file. Only a narration whose
    // chapters live below the path is a folder set.
    let narrations = load_narrations(conn)?;
    let folder_books: HashSet<i64> = narrations
        .iter()
        .filter(|narration| narration.folder)
        .map(|narration| narration.book_id)
        .collect();
    for book in &mut books {
        book.set_folder = book.format == BookFormat::Audio && folder_books.contains(&book.id);
    }
    Ok(books)
}

fn load_narrations(conn: &Connection) -> Result<Vec<LayoutNarration>> {
    let mut statement =
        conn.prepare("SELECT book_id, path, shape, chapters FROM narrations ORDER BY book_id")?;
    let rows = statement.query_map([], |row| {
        let shape: String = row.get(2)?;
        let chapters_json: String = row.get(3)?;
        let chapters: Vec<StoredNarrationChapter> =
            serde_json::from_str(&chapters_json).unwrap_or_default();
        let path: String = row.get(1)?;
        // A set's path is its folder; a loose part, however many siblings it
        // has, is a file. Testing the count alone treated a loose set as a
        // folder and tried to create a directory where its first part lived.
        let folder = shape == NarrationShape::Mp3Set.as_str()
            && !chapters.is_empty()
            && !chapters.iter().any(|chapter| chapter.path == path);
        Ok(LayoutNarration {
            book_id: row.get(0)?,
            path,
            folder,
            chapters,
        })
    })?;
    let mut narrations = Vec::new();
    for row in rows {
        narrations.push(row?);
    }
    Ok(narrations)
}

fn book_folders(conn: &Connection) -> Result<Vec<String>> {
    let books = load_books(conn)?;
    let mut taken = Vec::with_capacity(books.len());
    for book in &books {
        let folder = unique_book_folder(
            &book_folder(&book.authors, book.series.as_deref(), &book.title),
            &taken,
        );
        taken.push(folder);
    }
    Ok(taken)
}

fn update_paths(conn: &Connection, from: &str, to: &str) -> Result<()> {
    let mut affected: HashSet<i64> = HashSet::new();
    {
        let mut statement = conn.prepare("SELECT id FROM books WHERE path = ?1")?;
        let rows = statement.query_map([from], |row| row.get::<_, i64>(0))?;
        for row in rows {
            affected.insert(row?);
        }
    }
    {
        let mut statement = conn.prepare("SELECT book_id FROM narrations WHERE path = ?1")?;
        let rows = statement.query_map([from], |row| row.get::<_, i64>(0))?;
        for row in rows {
            affected.insert(row?);
        }
    }

    let chapters: Vec<(i64, String, Vec<StoredNarrationChapter>)> = {
        let mut statement = conn.prepare("SELECT book_id, chapters FROM narrations")?;
        let rows = statement.query_map([], |row| {
            let json: String = row.get(1)?;
            Ok((
                row.get::<_, i64>(0)?,
                json.clone(),
                serde_json::from_str(&json).unwrap_or_default(),
            ))
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()?
    };
    for (book_id, json, mut stored) in chapters {
        let mut changed = false;
        for chapter in &mut stored {
            if chapter.path == from {
                chapter.path = to.to_owned();
                changed = true;
            }
        }
        if !changed {
            continue;
        }
        affected.insert(book_id);
        let encoded = serde_json::to_string(&stored).map_err(|error| Error::LibraryFile {
            message: error.to_string(),
        })?;
        conn.execute(
            "UPDATE narrations SET chapters = ?1 WHERE book_id = ?2 AND chapters = ?3",
            params![encoded, book_id, json],
        )?;
    }

    conn.execute(
        "UPDATE books SET path = ?1 WHERE path = ?2",
        params![to, from],
    )?;
    conn.execute(
        "UPDATE narrations SET path = ?1 WHERE path = ?2",
        params![to, from],
    )?;
    conn.execute(
        "UPDATE downloads SET filename = ?1 WHERE filename = ?2",
        params![to, from],
    )?;
    let old_name = basename(from);
    if old_name != from {
        for book_id in affected {
            conn.execute(
                "UPDATE downloads SET filename = ?1
                 WHERE filename = ?2 AND book_id = ?3",
                params![to, old_name, book_id],
            )?;
        }
    }
    Ok(())
}

fn read_plan(conn: &Connection) -> Result<Option<TidyPlan>> {
    let Some(json) = read_setting(conn, TIDY_PLAN_SETTING)? else {
        return Ok(None);
    };
    Ok(serde_json::from_str::<TidyPlan>(&json)
        .ok()
        .filter(|plan| plan.version == TIDY_PLAN_VERSION))
}

fn save_plan(conn: &Connection, plan: &TidyPlan) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![TIDY_PLAN_SETTING, plan_json(plan)?, unix_timestamp()],
    )?;
    Ok(())
}

fn save_plan_tx(conn: &Connection, plan: &TidyPlan) -> Result<()> {
    save_plan(conn, plan)
}

fn plan_json(plan: &TidyPlan) -> Result<String> {
    serde_json::to_string(plan).map_err(|error| Error::LibraryFile {
        message: error.to_string(),
    })
}
