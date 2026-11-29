//! Chapter marks declared by a single audio container.
//!
//! Only Nero-style `chpl` lists are read here. A folder of MP3s supplies its
//! own chapter list from the file names, and a container without marks keeps
//! an empty list rather than guessing.

/// One chapter mark read from an audio container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedChapter {
    pub title: String,
    pub start_ms: i64,
    pub duration_ms: i64,
}

/// Read a Nero `chpl` chapter list: a version byte, flags, reserved bytes, a
/// count, then `(start in 100 ns units, length-prefixed title)` per chapter.
pub(crate) fn chpl_marks(body: &[u8]) -> Vec<(String, i64)> {
    let Some(&version) = body.first() else {
        return Vec::new();
    };
    // version (1) + flags (3), then four reserved bytes; version 1 has four more.
    let mut at = 4 + 4;
    if version > 0 {
        at += 4;
    }
    let Some(&count) = body.get(at) else {
        return Vec::new();
    };
    at += 1;

    let mut marks = Vec::new();
    for _ in 0..count {
        let Some(units) = body.get(at..at + 8) else {
            break;
        };
        let units = u64::from_be_bytes(units.try_into().unwrap_or_default());
        let Some(&title_length) = body.get(at + 8) else {
            break;
        };
        let start = at + 9;
        let end = start + usize::from(title_length);
        let Some(title) = body.get(start..end) else {
            break;
        };
        marks.push((
            String::from_utf8_lossy(title).trim().to_owned(),
            i64::try_from(units / 10_000).unwrap_or(i64::MAX),
        ));
        at = end;
    }
    marks
}

/// Give each mark a duration: the next mark's start, or the container's end.
pub(crate) fn chapters_with_durations(
    mut marks: Vec<(String, i64)>,
    total_ms: Option<i64>,
) -> Vec<ParsedChapter> {
    marks.sort_by_key(|(_, start)| *start);
    let mut chapters = Vec::with_capacity(marks.len());
    for (index, (title, start_ms)) in marks.iter().enumerate() {
        let end_ms = marks
            .get(index + 1)
            .map(|(_, start)| *start)
            .or(total_ms)
            .unwrap_or(*start_ms);
        chapters.push(ParsedChapter {
            title: if title.is_empty() {
                format!("Chapter {}", index + 1)
            } else {
                title.clone()
            },
            start_ms: *start_ms,
            duration_ms: (end_ms - start_ms).max(0),
        });
    }
    chapters
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chpl(entries: &[(&str, u64)]) -> Vec<u8> {
        let mut body = vec![0u8; 9];
        body[8] = u8::try_from(entries.len()).expect("fixture count fits");
        for (title, start_ms) in entries {
            body.extend_from_slice(&(start_ms * 10_000).to_be_bytes());
            body.push(u8::try_from(title.len()).expect("fixture title fits"));
            body.extend_from_slice(title.as_bytes());
        }
        body
    }

    #[test]
    fn chapter_starts_are_hundred_nanosecond_units() {
        let marks = chpl_marks(&chpl(&[("One", 0), ("Two", 1_800_000)]));
        assert_eq!(
            marks,
            vec![("One".to_owned(), 0), ("Two".to_owned(), 1_800_000)]
        );
    }

    #[test]
    fn durations_end_at_the_next_mark_or_the_container() {
        let chapters = chapters_with_durations(
            vec![("Two".to_owned(), 1_800_000), ("One".to_owned(), 0)],
            Some(5_400_000),
        );
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].title, "One");
        assert_eq!(chapters[0].duration_ms, 1_800_000);
        assert_eq!(chapters[1].start_ms, 1_800_000);
        assert_eq!(chapters[1].duration_ms, 3_600_000);
    }

    #[test]
    fn a_truncated_list_keeps_the_marks_it_could_read() {
        let mut body = chpl(&[("One", 0), ("Two", 10_000)]);
        body.truncate(body.len() - 3);
        assert_eq!(chpl_marks(&body), vec![("One".to_owned(), 0)]);
    }
}
