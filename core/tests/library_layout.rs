//! The folder layout, new-download landing and the one-off tidy migration.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{epub_with, minimal_mp3};
use pocketlibrary_core::{
    Api, DownloadSink, FileSource, QuickBytes, Result, SourceEntry, SourceKind,
};

/// A host directory as the download/migration file store.
struct DiskSink {
    root: PathBuf,
}

impl DiskSink {
    fn new(root: PathBuf) -> Self {
        fs::create_dir_all(&root).expect("library root");
        Self { root }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }
}

impl DownloadSink for DiskSink {
    fn list_root(&self) -> Result<Vec<String>> {
        self.list_dir("")
    }

    fn list_dir(&self, dir: &str) -> Result<Vec<String>> {
        let path = self.path(dir);
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.into()),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry?;
            if let Some(name) = entry.file_name().to_str() {
                names.push(name.to_owned());
            }
        }
        Ok(names)
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if path.exists() {
            return Err(pocketlibrary_core::Error::LibraryFile {
                message: format!("{name} already exists"),
            });
        }
        fs::write(&path, bytes)?;
        Ok(())
    }

    fn write_file_from_path(&self, name: &str, source: &Path) -> Result<()> {
        let bytes = fs::read(source)?;
        self.write_file(name, &bytes)
    }

    fn create_dir(&self, dir: &str) -> Result<()> {
        fs::create_dir_all(self.path(dir))?;
        Ok(())
    }

    fn move_file(&self, from: &str, to: &str) -> Result<String> {
        let source = self.path(from);
        let target = self.path(to);
        if target.exists() {
            return Err(pocketlibrary_core::Error::LibraryFile {
                message: format!("{to} already exists"),
            });
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(source, target)?;
        Ok(to.to_owned())
    }

    fn exists(&self, path: &str) -> Result<bool> {
        Ok(self.path(path).exists())
    }

    fn remove_empty_dir(&self, dir: &str) -> Result<()> {
        let _ = fs::remove_dir(self.path(dir));
        Ok(())
    }
}

/// A store whose provider refuses every move.
struct RefusingSink {
    inner: DiskSink,
}

impl DownloadSink for RefusingSink {
    fn list_root(&self) -> Result<Vec<String>> {
        self.inner.list_root()
    }

    fn list_dir(&self, dir: &str) -> Result<Vec<String>> {
        self.inner.list_dir(dir)
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> Result<()> {
        self.inner.write_file(name, bytes)
    }

    fn write_file_from_path(&self, name: &str, source: &Path) -> Result<()> {
        self.inner.write_file_from_path(name, source)
    }

    fn create_dir(&self, dir: &str) -> Result<()> {
        self.inner.create_dir(dir)
    }

    fn move_file(&self, _from: &str, _to: &str) -> Result<String> {
        Err(pocketlibrary_core::Error::LibraryFile {
            message: "the provider refused the move".to_owned(),
        })
    }

    fn exists(&self, path: &str) -> Result<bool> {
        self.inner.exists(path)
    }

    fn remove_empty_dir(&self, dir: &str) -> Result<()> {
        self.inner.remove_empty_dir(dir)
    }
}

/// The real host directory as a scan source, so a rescan walks the moved tree.
struct DiskSource {
    root: PathBuf,
}

impl DiskSource {
    fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

impl FileSource for DiskSource {
    fn list(&self, dir_handle: Option<&str>) -> Result<Vec<SourceEntry>> {
        let dir = dir_handle.unwrap_or("");
        let path = if dir.is_empty() {
            self.root.clone()
        } else {
            self.root.join(dir)
        };
        let mut entries = Vec::new();
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let logical = if dir.is_empty() {
                name.clone()
            } else {
                format!("{dir}/{name}")
            };
            let kind = if entry.file_type()?.is_dir() {
                SourceKind::Directory
            } else {
                SourceKind::File
            };
            entries.push(SourceEntry {
                name,
                path: logical.clone(),
                kind,
                handle: logical,
            });
        }
        Ok(entries)
    }

    fn read_quick(&self, handle: &str) -> Result<QuickBytes> {
        let mut file = fs::File::open(self.root.join(handle))?;
        QuickBytes::read_from(&mut file)
    }

    fn read_file(&self, handle: &str) -> Result<Vec<u8>> {
        Ok(fs::read(self.root.join(handle))?)
    }
}

fn dune_epub() -> Vec<u8> {
    epub_with(
        "dune",
        &[
            "<dc:title>Dune</dc:title>".to_owned(),
            "<dc:creator>Frank Herbert</dc:creator>".to_owned(),
        ],
        None,
    )
}

fn twins_epub(marker: &str) -> Vec<u8> {
    epub_with(
        marker,
        &[
            "<dc:title>Twins</dc:title>".to_owned(),
            "<dc:creator>Same Author</dc:creator>".to_owned(),
        ],
        None,
    )
}

fn database_at(dir: &Path) -> (PathBuf, Api) {
    let path = dir.join("library.db");
    let api = Api::open(&path).expect("open api");
    (path, api)
}

fn tree(root: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).expect("read tree") {
            let entry = entry.expect("entry");
            let path = entry.path();
            let relative = path.strip_prefix(root).expect("relative").to_string_lossy();
            let relative = relative.replace('\\', "/");
            out.push(relative);
            if entry.file_type().expect("type").is_dir() {
                walk(root, &path, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

#[test]
fn new_downloads_land_under_the_author_and_title() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let (_db, api) = database_at(dir.path());

    let folder = api
        .download_folder(&["Ernest Cline".into()], "Ready Player One")
        .expect("folder");
    assert_eq!(folder, "Ernest Cline/Ready Player One");

    let folder = api
        .download_folder(&[], "Loose Book")
        .expect("unknown author");
    assert_eq!(folder, "Unknown author/Loose Book");
}

#[test]
fn tidying_a_flat_library_moves_books_and_rewrites_a_paired_narration() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let root = dir.path().join("library");
    let sink = DiskSink::new(root.clone());
    fs::write(root.join("Download.epub"), dune_epub()).expect("text");
    fs::create_dir_all(root.join("Dune")).expect("paired set folder");
    fs::write(root.join("Dune/01.mp3"), minimal_mp3("dune-one", 3)).expect("paired part one");
    fs::write(root.join("Dune/02.mp3"), minimal_mp3("dune-two", 4)).expect("paired part two");
    fs::create_dir_all(root.join("RPO")).expect("set folder");
    fs::write(root.join("RPO/01.mp3"), minimal_mp3("one", 3)).expect("part one");
    fs::write(root.join("RPO/02.mp3"), minimal_mp3("two", 4)).expect("part two");
    fs::write(root.join("notes.txt"), b"the reader's own file").expect("unknown file");

    let (db_path, api) = database_at(dir.path());
    let report = api
        .scan(&DiskSource::new(root.clone()))
        .expect("scan flat library");
    assert_eq!(
        report.added, 2,
        "Dune is one paired Book and RPO is one audio Book"
    );

    // A completed download row carries the old path in its filename for the
    // migration to rewrite with the book row.
    {
        let conn = rusqlite::Connection::open(&db_path).expect("connection");
        let book_id: i64 = conn
            .query_row(
                "SELECT id FROM books WHERE path = 'Download.epub'",
                [],
                |row| row.get(0),
            )
            .expect("text book");
        conn.execute(
            "INSERT INTO downloads
                (md5, title, authors, format, source, mirror_urls, state, bytes,
                 book_id, filename, created_at, updated_at)
             VALUES ('md5', 'Dune', '[]', 'epub', 'libgen', '[]', 'completed', 1,
                     ?1, 'Download.epub', 1, 1)",
            [book_id],
        )
        .expect("download row");
    }

    let report = api
        .tidy_library(&sink, &mut |_| {})
        .expect("tidy the library");
    assert_eq!(report.failed, 0, "{:?}", report.failures);
    assert_eq!(report.pending, 0);
    assert!(report.moved >= 3);

    let books = api.list_books().expect("books");
    let dune = books
        .iter()
        .find(|book| book.title.eq_ignore_ascii_case("Dune"))
        .expect("Dune");
    assert_eq!(dune.path, "Frank Herbert/Dune/Download.epub");
    let narration = api
        .narration(dune.id)
        .expect("narration")
        .expect("paired narration");
    let narration_path = api
        .narration_files(dune.id)
        .expect("narration files")
        .into_iter()
        .map(|file| file.path)
        .collect::<Vec<_>>();
    assert_eq!(
        narration_path,
        vec![
            "Frank Herbert/Dune/01.mp3".to_owned(),
            "Frank Herbert/Dune/02.mp3".to_owned(),
        ],
        "every chapter path follows the Book's folder"
    );
    assert!(!narration.missing);

    let rpo = books
        .iter()
        .find(|book| book.title.eq_ignore_ascii_case("RPO"))
        .expect("RPO");
    assert_eq!(rpo.path, "Unknown author/RPO");
    assert_eq!(
        api.narration_files(rpo.id)
            .expect("set files")
            .into_iter()
            .map(|file| file.path)
            .collect::<Vec<_>>(),
        vec![
            "Unknown author/RPO/01.mp3".to_owned(),
            "Unknown author/RPO/02.mp3".to_owned(),
        ]
    );

    // Everything the app knew moved; nothing else was touched.
    assert_eq!(
        fs::read(root.join("notes.txt")).expect("unknown file"),
        b"the reader's own file"
    );
    assert!(!root.join("Download.epub").exists());
    assert!(
        !root.join("Dune").exists(),
        "the emptied set folder is gone"
    );
    assert!(!root.join("RPO").exists(), "the emptied set folder is gone");
    assert_eq!(
        fs::read(root.join("Frank Herbert/Dune/01.mp3")).expect("audio bytes"),
        minimal_mp3("dune-one", 3)
    );

    // The download row now points at the moved file, not the old place.
    {
        let conn = rusqlite::Connection::open(&db_path).expect("connection");
        let filename: String = conn
            .query_row("SELECT filename FROM downloads", [], |row| row.get(0))
            .expect("filename");
        assert_eq!(filename, "Frank Herbert/Dune/Download.epub");
    }

    // A second run is a no-op rather than a duplicate.
    let before = tree(&root);
    let second = api.tidy_library(&sink, &mut |_| {}).expect("second tidy");
    assert_eq!(second.moved, 0);
    assert_eq!(second.pending, 0);
    assert_eq!(tree(&root), before);

    let rescan = api
        .scan(&DiskSource::new(root.clone()))
        .expect("rescan moved tree");
    assert_eq!(rescan.added, 0, "no duplicate Book");
    assert_eq!(rescan.removed, 0, "no Book vanished");
    assert_eq!(rescan.duplicates, 0, "no duplicate file");
    assert_eq!(rescan.relinked, 0, "stored paths already match the tree");
    let books = api.list_books().expect("books after rescan");
    for book in &books {
        if let Some(narration) = api.narration(book.id).expect("narration") {
            assert!(!narration.missing, "{} still has its narration", book.title);
        }
    }
}

#[test]
fn a_collision_gets_a_distinct_folder_and_a_distinct_file_name() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let root = dir.path().join("library");
    let sink = DiskSink::new(root.clone());
    fs::write(root.join("one.epub"), twins_epub("twin-one")).expect("first");
    fs::write(root.join("two.epub"), twins_epub("twin-two")).expect("second");

    let (_db, api) = database_at(dir.path());
    api.scan(&DiskSource::new(root.clone())).expect("scan");

    // An unknown file already sits where the first Book wants its file. The
    // migration must number the incoming file, not overwrite the stranger.
    fs::create_dir_all(root.join("Same Author/Twins")).expect("target folder");
    fs::write(
        root.join("Same Author/Twins/one.epub"),
        b"a file the app does not know",
    )
    .expect("squatter");

    let report = api
        .tidy_library(&sink, &mut |_| {})
        .expect("tidy collisions");
    assert_eq!(report.failed, 0, "{:?}", report.failures);

    assert_eq!(
        fs::read(root.join("Same Author/Twins/one.epub")).expect("unknown file"),
        b"a file the app does not know"
    );
    let books = api.list_books().expect("books");
    let paths = books
        .iter()
        .map(|book| book.path.as_str())
        .collect::<Vec<_>>();
    assert!(paths.contains(&"Same Author/Twins/one (2).epub"));
    assert!(paths.contains(&"Same Author/Twins (2)/two.epub"));
}

#[test]
fn a_refused_move_leaves_the_record_and_the_file_untouched() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let root = dir.path().join("library");
    let inner = DiskSink::new(root.clone());
    fs::write(root.join("book.epub"), twins_epub("refused")).expect("book");

    let (_db, api) = database_at(dir.path());
    api.scan(&DiskSource::new(root.clone())).expect("scan");
    let before = api.list_books().expect("books")[0].path.clone();

    let refusing = RefusingSink { inner };
    let report = api
        .tidy_library(&refusing, &mut |_| {})
        .expect("tidy refused");
    assert!(report.failed >= 1);
    assert!(report.pending >= 1, "a refused move is retried later");
    assert_eq!(api.list_books().expect("books")[0].path, before);
    assert!(root.join("book.epub").exists(), "the file stayed put");
    assert!(!root.join("Same Author/Twins/book.epub").exists());
}

#[test]
fn an_unknown_file_is_never_moved() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let root = dir.path().join("library");
    let sink = DiskSink::new(root.clone());
    fs::write(
        root.join("Manual.pdf"),
        b"%PDF-1.4 not a book the scan accepts",
    )
    .expect("unknown pdf");
    fs::write(root.join("notes.txt"), b"notes").expect("notes");

    let (_db, api) = database_at(dir.path());
    api.scan(&DiskSource::new(root.clone())).expect("scan");
    assert!(api.list_books().expect("books").is_empty());

    let report = api.tidy_library(&sink, &mut |_| {}).expect("tidy");
    assert_eq!(report.total, 0);
    assert!(root.join("Manual.pdf").exists());
    assert!(root.join("notes.txt").exists());
}

#[test]
fn tidying_a_loose_set_moves_every_part_into_one_folder() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let root = dir.path().join("library");
    let sink = DiskSink::new(root.clone());
    fs::write(root.join("Dune Part 1.mp3"), minimal_mp3("one", 3)).expect("part one");
    fs::write(root.join("Dune Part 2.mp3"), minimal_mp3("two", 4)).expect("part two");

    let (_db, api) = database_at(dir.path());
    let report = api.scan(&DiskSource::new(root.clone())).expect("scan");
    assert_eq!(report.added, 1, "the two parts are one Book");
    let report = api.tidy_library(&sink, &mut |_| {}).expect("tidy");
    assert_eq!(report.failed, 0, "{:?}", report.failures);
    assert_eq!(report.pending, 0);

    let books = api.list_books().expect("books");
    assert_eq!(books.len(), 1);
    let files: Vec<String> = api
        .narration_files(books[0].id)
        .expect("narration files")
        .into_iter()
        .map(|file| file.path)
        .collect();
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(
        files
            .iter()
            .all(|path| path.starts_with("Unknown author/Dune/")),
        "{files:?}"
    );
    let tree = tree(&root);
    assert!(
        tree.iter().any(|entry| entry == "Unknown author/Dune"),
        "{tree:?}"
    );
    assert!(
        !tree
            .iter()
            .any(|entry| entry.ends_with(".mp3") && !entry.starts_with("Unknown author/")),
        "no part may be left behind: {tree:?}"
    );
}
