//! The library file-source abstraction.
//!
//! Scan rules live here, over a deliberately small seam: a source can list one
//! directory at a time, hands back an opaque `handle` for each child, and can
//! read the bytes behind a file handle. A fake directory backs host tests; the
//! SAF adapter in `src-tauri` supplies content-URI handles. Nothing above this
//! module knows whether the entries come from a real folder, a tree picker or a
//! test fixture.

use std::path::Path;

use crate::error::{Error, Result};
use crate::identity::QUICK_SPAN;
use crate::models::{BookFormat, ScanIssue, ScanIssueReason};

/// What a directory listing entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    File,
    Directory,
}

/// One immediate child of a directory in a library source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEntry {
    /// File or directory name, without any parent path.
    pub name: String,
    /// Logical path relative to the library root, `/`-separated.
    pub path: String,
    pub kind: SourceKind,
    /// Source-specific handle: a directory handle to list, or a file handle to
    /// read. Never shown to the UI.
    pub handle: String,
}

/// The bytes needed to build a cheap identity check without reading a whole
/// file: its complete length plus the head and tail spans.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickBytes {
    pub length: u64,
    pub head: Vec<u8>,
    pub tail: Vec<u8>,
}

impl QuickBytes {
    /// Read the head and tail from a seekable file.
    pub fn read_from(file: &mut std::fs::File) -> Result<Self> {
        use std::io::{Read, Seek, SeekFrom};

        let length = file.metadata()?.len();
        let span = QUICK_SPAN as u64;
        let mut head = Vec::new();
        if length <= span * 2 {
            file.read_to_end(&mut head)?;
            return Ok(Self {
                length,
                head,
                tail: Vec::new(),
            });
        }

        head.resize(QUICK_SPAN, 0);
        file.read_exact(&mut head)?;
        let mut tail = vec![0u8; QUICK_SPAN];
        file.seek(SeekFrom::Start(length - span))?;
        file.read_exact(&mut tail)?;
        Ok(Self { length, head, tail })
    }
}

/// A directory tree that the scanner can walk and read.
pub trait FileSource {
    /// List the immediate children of `dir_handle`, or of the library root when
    /// it is `None`.
    fn list(&self, dir_handle: Option<&str>) -> Result<Vec<SourceEntry>>;

    /// Read the bytes needed for a quick key, without reading the whole file.
    fn read_quick(&self, handle: &str) -> Result<QuickBytes>;

    /// Read a file identified by a [`SourceEntry::handle`].
    fn read_file(&self, handle: &str) -> Result<Vec<u8>>;
}

/// A book file discovered by a scan, before it is written to the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ScannedBook {
    pub name: String,
    pub path: String,
    pub handle: String,
    pub format: BookFormat,
}

/// Names that start with a dot are hidden on both Unix and Android.
fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Recognise a book by extension, case-insensitively.
///
/// `.mp3` is audio too, but the scan groups it with its folder instead of
/// treating each chapter as a Book of its own.
fn format_for(name: &str) -> Option<BookFormat> {
    match extension(name).as_deref() {
        Some("epub") => Some(BookFormat::Epub),
        Some("pdf") => Some(BookFormat::Pdf),
        Some("m4b" | "m4a" | "mp3") => Some(BookFormat::Audio),
        _ => None,
    }
}

/// Whether an audio file is a chapter of an MP3 set rather than a container.
fn is_mp3(name: &str) -> bool {
    extension(name).as_deref() == Some("mp3")
}

/// Audio-shaped extensions this build cannot play. A folder set that is only
/// these is reported rather than silently ignored.
fn is_unsupported_audio(name: &str) -> bool {
    matches!(
        extension(name).as_deref(),
        Some(
            "aac"
                | "aiff"
                | "aif"
                | "alac"
                | "ape"
                | "flac"
                | "m4p"
                | "mka"
                | "mpc"
                | "oga"
                | "ogg"
                | "opus"
                | "wav"
                | "wma"
                | "wv"
        )
    )
}

/// Audio the app recognises but will not open.
///
/// Audible's `.aax` and `.aa` are encrypted containers: they would land on the
/// shelf and fail on the first play, so the scan reports them instead. Other
/// audio extensions are refused as unsupported rather than ignored.
fn rejection_for(name: &str) -> Option<ScanIssueReason> {
    match extension(name).as_deref() {
        Some("aax" | "aa") => Some(ScanIssueReason::DrmProtected),
        _ if is_unsupported_audio(name) => Some(ScanIssueReason::UnsupportedAudio),
        _ => None,
    }
}

fn extension(name: &str) -> Option<String> {
    Some(Path::new(name).extension()?.to_str()?.to_ascii_lowercase())
}

/// The files a scan found, and the ones it will not take, with a reason each.
///
/// Hidden files and directories, and files with any other extension, are
/// skipped. A folder of MP3s stays a list of files here; the scan groups them
/// into one narration. Results are sorted by relative path so shelf placement
/// is stable across scans.
///
/// Any failure to list a directory (including one below the root) aborts the
/// whole scan and is reported as `library_unavailable`. Returning a partial tree
/// would make the caller treat unlisted books as removed.
pub(crate) struct Collected {
    pub(crate) books: Vec<ScannedBook>,
    /// Files and folders the app refuses, such as DRM'd or unreadable audio.
    pub(crate) rejected: Vec<ScanIssue>,
}

pub(crate) fn collect_books(source: &dyn FileSource) -> Result<Collected> {
    let root = source
        .list(None)
        .map_err(|error| Error::SourceUnavailable {
            message: format!("could not list the library root: {error}"),
        })?;

    let mut books = Vec::new();
    let mut rejected = Vec::new();
    walk(source, root, "", &mut books, &mut rejected, 0)?;
    books.sort_by(|left, right| left.path.cmp(&right.path));
    rejected.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Collected { books, rejected })
}

fn walk(
    source: &dyn FileSource,
    entries: Vec<SourceEntry>,
    dir_path: &str,
    books: &mut Vec<ScannedBook>,
    rejected: &mut Vec<ScanIssue>,
    depth: usize,
) -> Result<()> {
    // A damaged or hostile tree must not make the scan run forever.
    if depth > 64 {
        return Err(Error::SourceUnavailable {
            message: "the library tree is nested more than 64 levels deep".to_owned(),
        });
    }

    let mut directories = Vec::new();
    let mut singles = Vec::new();
    let mut mp3s = Vec::new();
    let mut unsupported_audio = 0usize;
    let mut visible_files = 0usize;

    for entry in entries {
        if is_hidden(&entry.name) {
            continue;
        }

        match entry.kind {
            SourceKind::Directory => directories.push(entry),
            SourceKind::File => {
                visible_files += 1;
                match format_for(&entry.name) {
                    Some(format) if is_mp3(&entry.name) => mp3s.push(ScannedBook {
                        name: entry.name,
                        path: entry.path,
                        handle: entry.handle,
                        format,
                    }),
                    Some(format) if format == BookFormat::Audio => singles.push(ScannedBook {
                        name: entry.name,
                        path: entry.path,
                        handle: entry.handle,
                        format,
                    }),
                    Some(format) => books.push(ScannedBook {
                        name: entry.name,
                        path: entry.path,
                        handle: entry.handle,
                        format,
                    }),
                    None => {
                        if let Some(reason) = rejection_for(&entry.name) {
                            unsupported_audio += 1;
                            rejected.push(ScanIssue {
                                name: entry.name,
                                reason,
                            });
                        }
                    }
                }
            }
        }
    }

    // A non-root folder that holds no files and no subfolders was probably
    // meant to be a narration but arrived empty. The library root itself is
    // allowed to be empty.
    if depth > 0 && visible_files == 0 && directories.is_empty() {
        rejected.push(ScanIssue {
            name: folder_name(dir_path),
            reason: ScanIssueReason::NoAudio,
        });
    }

    if !mp3s.is_empty() {
        // A set is all-or-nothing: one unplayable audio file beside its
        // chapters refuses the folder instead of landing a lopsided Book.
        if !singles.is_empty() || unsupported_audio > 0 {
            rejected.push(ScanIssue {
                name: folder_name(dir_path),
                reason: ScanIssueReason::MixedUnsupported,
            });
        } else {
            books.extend(mp3s);
        }
    }
    books.extend(singles);

    for entry in directories {
        let children =
            source
                .list(Some(&entry.handle))
                .map_err(|error| Error::SourceUnavailable {
                    message: format!("could not list {}: {error}", entry.path),
                })?;
        walk(source, children, &entry.path, books, rejected, depth + 1)?;
    }

    Ok(())
}

fn folder_name(path: &str) -> String {
    path.rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_names_and_other_extensions_are_ignored() {
        assert!(is_hidden(".stfolder"));
        assert!(!is_hidden("books"));
        assert_eq!(format_for("Novel.EPUB"), Some(BookFormat::Epub));
        assert_eq!(format_for("paper.pdf"), Some(BookFormat::Pdf));
        assert_eq!(format_for("notes.txt"), None);
        assert_eq!(format_for("Chapter 01.M4B"), Some(BookFormat::Audio));
        assert_eq!(format_for("book.m4a"), Some(BookFormat::Audio));
        assert_eq!(format_for("chapter 10.MP3"), Some(BookFormat::Audio));
        assert_eq!(
            rejection_for("book.aax"),
            Some(ScanIssueReason::DrmProtected)
        );
        assert_eq!(
            rejection_for("book.flac"),
            Some(ScanIssueReason::UnsupportedAudio)
        );
        assert_eq!(rejection_for("book.epub"), None);
    }
}
