//! The deterministic folder tree for everything the app stores.
//!
//! A Book owns one folder under its author: `Author/Title/` or, when the
//! metadata names a series, `Author/Series/Title/`. The file names inside stay
//! as the source or the user left them. Everything here is a pure string rule
//! so the download landing path, the scan and the one-off migration all agree
//! on the same answer.
//!
//! See `docs/adr/0011-library-layout.md` for the decisions and their reasons.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Folder used when no author is known.
pub const UNKNOWN_AUTHOR: &str = "Unknown author";
/// Folder used when no title is known.
pub const UNTITLED: &str = "Untitled";

/// A name that is safe as one path component on Android and a host.
///
/// This mirrors the download naming sanitizer: separators and characters a
/// document provider may reject become spaces, runs are collapsed, and a name
/// that only leaves dots falls back to `fallback`.
pub fn sanitize_component(value: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut last_space = false;
    for ch in value.chars() {
        let replacement = if ch.is_control()
            || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        {
            ' '
        } else {
            ch
        };
        if replacement == ' ' {
            if last_space {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        out.push(replacement);
        if out.chars().count() >= 120 {
            break;
        }
    }
    let trimmed = out.trim_matches(|ch: char| ch == ' ' || ch == '.');
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The folder a Book belongs in, before resolving a collision.
///
/// The first author is the top level, an optional series sits below it, and the
/// title is the leaf. Missing author and title use the fixed fallbacks so every
/// Book still has a stable home.
pub fn book_folder(authors: &[String], series: Option<&str>, title: &str) -> String {
    let author = authors
        .iter()
        .map(|author| author.trim())
        .find(|author| !author.is_empty())
        .map(|author| sanitize_component(author, UNKNOWN_AUTHOR))
        .unwrap_or_else(|| UNKNOWN_AUTHOR.to_owned());
    let mut parts = vec![author];
    if let Some(series) = series.map(str::trim).filter(|series| !series.is_empty()) {
        parts.push(sanitize_component(series, UNTITLED));
    }
    let title = if title.trim().is_empty() {
        UNTITLED
    } else {
        title
    };
    parts.push(sanitize_component(title, UNTITLED));
    parts.join("/")
}

/// `(2)`, `(3)`… appended to one path component.
///
/// A component that already ends in a number keeps its stem so two collisions
/// do not grow `Title (2) (3)`.
fn bumped(component: &str) -> String {
    let (stem, next) = match component.rsplit_once(" (") {
        Some((stem, rest)) => match rest.strip_suffix(')').and_then(|n| n.parse::<u32>().ok()) {
            Some(n) if !stem.trim().is_empty() => (stem.to_owned(), n + 1),
            _ => (component.to_owned(), 2),
        },
        None => (component.to_owned(), 2),
    };
    format!("{stem} ({next})")
}

fn components(path: &str) -> Vec<String> {
    path.split('/').map(str::to_owned).collect()
}

fn is_prefix(prefix: &str, path: &str) -> bool {
    path.len() > prefix.len()
        && path.starts_with(prefix)
        && path.as_bytes().get(prefix.len()) == Some(&b'/')
}

/// A Book folder that does not sit on top of another Book's folder.
///
/// `taken` holds every folder already assigned in this pass. A clash is either
/// the same folder, a folder below it, or a book folder above it (a series name
/// that is also a title). The conflicting component is bumped so the tree never
/// has a file and a directory with one name.
pub fn unique_book_folder(proposed: &str, taken: &[String]) -> String {
    let mut parts = components(proposed);
    let taken: Vec<String> = taken.iter().map(|path| path.to_lowercase()).collect();
    for _ in 0..10_000 {
        let candidate = parts.join("/").to_lowercase();
        if let Some(conflict) = taken.iter().find(|folder| **folder == candidate) {
            let index = components(conflict).len() - 1;
            parts[index] = bumped(&parts[index]);
            continue;
        }
        if let Some(conflict) = taken.iter().find(|folder| is_prefix(folder, &candidate)) {
            let index = components(conflict).len() - 1;
            parts[index] = bumped(&parts[index]);
            continue;
        }
        if taken.iter().any(|folder| is_prefix(&candidate, folder)) {
            let index = parts.len() - 1;
            parts[index] = bumped(&parts[index]);
            continue;
        }
        return parts.join("/");
    }
    parts.join("/")
}

/// The last path component, or the whole path when there is no `/`.
pub fn basename(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The folder holding `path`, or `""` for a name at the library root.
pub fn folder_of(path: &str) -> &str {
    path.rsplit_once('/')
        .map(|(folder, _)| folder)
        .unwrap_or("")
}

/// Join a folder and a file name without a leading separator.
pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// Only library-relative paths are eligible to move.
///
/// Absolute paths, `..`, `.`, and backslash paths are never touched: they do
/// not describe a file inside the granted library folder.
pub fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') {
        return false;
    }
    let parsed = Path::new(path);
    if parsed.is_absolute() {
        return false;
    }
    path.split('/').all(|part| {
        !part.is_empty() && part != "." && part != ".." && !part.chars().any(|ch| ch.is_control())
    })
}

/// Prefix `proposed` with ` (2)`, ` (3)`… until it is not in `taken`.
pub fn unique_file_name(taken: &[String], proposed: &str) -> String {
    let taken: Vec<String> = taken.iter().map(|name| name.to_lowercase()).collect();
    if !taken.contains(&proposed.to_lowercase()) {
        return proposed.to_owned();
    }
    let (stem, extension) = proposed.rsplit_once('.').unwrap_or((proposed, ""));
    for number in 2..1000 {
        let candidate = if extension.is_empty() {
            format!("{stem} ({number})")
        } else {
            format!("{stem} ({number}).{extension}")
        };
        if !taken.contains(&candidate.to_lowercase()) {
            return candidate;
        }
    }
    proposed.to_owned()
}

/// What a one-off tidy is doing, for the Settings progress line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyProgress {
    pub done: usize,
    pub total: usize,
    pub moved: usize,
    pub failed: usize,
}

/// One file the tidy could not move, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyFailure {
    pub path: String,
    pub reason: String,
}

/// What a tidy run changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyReport {
    pub total: usize,
    pub moved: usize,
    pub already: usize,
    pub failed: usize,
    pub pending: usize,
    pub failures: Vec<TidyFailure>,
}

/// Whether a planned entry needs a file move or only a stored-path repoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TidyKind {
    File,
    Folder,
}

/// One resumable step of the layout migration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyEntry {
    pub from: String,
    pub to: String,
    pub kind: TidyKind,
    pub done: bool,
}

/// The persisted journal for an interrupted tidy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TidyPlan {
    pub version: u32,
    pub entries: Vec<TidyEntry>,
}

/// Current journal version.
pub const TIDY_PLAN_VERSION: u32 = 1;

/// Settings key holding an interrupted tidy's journal.
///
/// Device-local: a plan describes paths on the device that wrote it and must
/// not travel in a backup.
pub const TIDY_PLAN_SETTING: &str = "library_layout_tidy_plan";

#[cfg(test)]
mod tests {
    use super::*;

    fn authors(value: &str) -> Vec<String> {
        vec![value.to_owned()]
    }

    #[test]
    fn a_book_sits_under_its_first_author_and_title() {
        assert_eq!(
            book_folder(&authors("Ernest Cline"), None, "Ready Player One"),
            "Ernest Cline/Ready Player One"
        );
    }

    #[test]
    fn a_series_adds_one_level_below_the_author() {
        assert_eq!(
            book_folder(&authors("Frank Herbert"), Some("Dune"), "Dune Messiah"),
            "Frank Herbert/Dune/Dune Messiah"
        );
    }

    #[test]
    fn an_unknown_author_gets_a_visible_home() {
        assert_eq!(
            book_folder(&[], None, "Loose Book"),
            "Unknown author/Loose Book"
        );
        assert_eq!(
            book_folder(&["  ".into()], None, "  "),
            "Unknown author/Untitled"
        );
    }

    #[test]
    fn separators_and_control_characters_never_escape_a_component() {
        assert_eq!(book_folder(&authors("A/B"), None, "C:D"), "A B/C D");
        assert_eq!(sanitize_component("..", UNTITLED), UNTITLED);
    }

    #[test]
    fn a_collision_bumps_the_leaf_not_the_author() {
        let taken = vec!["Ernest Cline/Ready Player One".to_owned()];
        assert_eq!(
            unique_book_folder("Ernest Cline/Ready Player One", &taken),
            "Ernest Cline/Ready Player One (2)"
        );
        let taken = vec!["Ernest Cline/Dune/Dune Messiah".to_owned()];
        assert_eq!(
            unique_book_folder("Ernest Cline/Dune", &taken),
            "Ernest Cline/Dune (2)"
        );
        let taken = vec!["Ernest Cline/Dune".to_owned()];
        assert_eq!(
            unique_book_folder("Ernest Cline/Dune/Dune Messiah", &taken),
            "Ernest Cline/Dune (2)/Dune Messiah"
        );
    }

    #[test]
    fn a_file_collision_gets_a_distinct_name() {
        let taken = vec!["Chapter 01.mp3".to_owned()];
        assert_eq!(
            unique_file_name(&taken, "Chapter 01.mp3"),
            "Chapter 01 (2).mp3"
        );
    }

    #[test]
    fn only_relative_paths_inside_the_library_are_safe() {
        assert!(is_safe_relative_path("Author/Title/book.epub"));
        assert!(is_safe_relative_path("book.epub"));
        assert!(!is_safe_relative_path("/sdcard/book.epub"));
        assert!(!is_safe_relative_path("../book.epub"));
        assert!(!is_safe_relative_path("Author/../book.epub"));
        assert!(!is_safe_relative_path("Author\\book.epub"));
        assert!(!is_safe_relative_path(""));
    }
}
