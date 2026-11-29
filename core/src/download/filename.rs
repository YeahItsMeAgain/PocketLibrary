//! Naming policy for downloaded books: the user's pattern, placeholders
//! filled from metadata, and collision-free names in the library folder.

use crate::models::{BookFormat, Download};

/// Apply the user's naming pattern to a download, with placeholders when
/// fields are missing. Empty bracket pairs left by a missing year are dropped
/// so `{author} - {title} ({year})` stays readable without a year.
pub fn proposed_filename(download: &Download, pattern: &str) -> String {
    let author = download
        .authors
        .first()
        .map(|author| author.trim())
        .filter(|author| !author.is_empty())
        .unwrap_or("Unknown author");
    let title = download.title.trim();
    let title = if title.is_empty() { "Untitled" } else { title };
    let year = download.year.map(|year| year.to_string());
    let extension = match download.format {
        BookFormat::Epub => "epub",
        BookFormat::Pdf => "pdf",
        BookFormat::Audio => "m4b",
    };
    let stem = substitute(pattern, author, title, year.as_deref());
    let stem = tidy_missing_year(&stem);
    let stem = sanitize(&stem);
    format!("{stem}.{extension}")
}

/// Replace the three placeholders in one pass so a title that itself contains
/// `{year}` is never expanded twice.
fn substitute(pattern: &str, author: &str, title: &str, year: Option<&str>) -> String {
    let mut out = String::with_capacity(pattern.len() + author.len() + title.len());
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        if let Some(end) = after.find('}') {
            let token = &after[1..end];
            match token {
                "author" => out.push_str(author),
                "title" => out.push_str(title),
                "year" => out.push_str(year.unwrap_or("")),
                _ => out.push_str(&after[..=end]),
            }
            rest = &after[end + 1..];
        } else {
            out.push_str(after);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

/// Remove bracket pairs emptied by a missing placeholder and collapse the
/// spaces/separators they leave behind.
fn tidy_missing_year(value: &str) -> String {
    let mut current = value.trim().to_owned();
    loop {
        let mut next = current
            .replace("()", "")
            .replace("[]", "")
            .replace("{}", "");
        while next.contains("  ") {
            next = next.replace("  ", " ");
        }
        next = next.trim().to_owned();
        if next == current {
            return next;
        }
        current = next;
    }
}

fn sanitize(value: &str) -> String {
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
        if out.chars().count() >= 160 {
            break;
        }
    }
    let trimmed = out.trim_matches(|ch: char| ch == ' ' || ch == '.');
    if trimmed.is_empty() {
        "Untitled".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Insert ` (2)`, ` (3)`… before the extension until the name is free.
pub fn unique_filename(existing: Vec<String>, proposed: &str) -> String {
    let taken: Vec<String> = existing
        .into_iter()
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    if !taken.contains(&proposed.to_ascii_lowercase()) {
        return proposed.to_owned();
    }
    let (stem, extension) = proposed.rsplit_once('.').unwrap_or((proposed, ""));
    for number in 2..1000 {
        let candidate = if extension.is_empty() {
            format!("{stem} ({number})")
        } else {
            format!("{stem} ({number}).{extension}")
        };
        if !taken.contains(&candidate.to_ascii_lowercase()) {
            return candidate;
        }
    }
    proposed.to_owned()
}
