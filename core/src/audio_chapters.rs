//! Chapter marks and the narration's single timeline.
//!
//! Only Nero-style `chpl` lists are read here. A folder of MP3s supplies its
//! own chapter list from the file names, and a container without marks keeps
//! an empty list rather than guessing.
//!
//! [`Timeline`] is the other half: the whole narration as consecutive files.
//! Media3 plays a set as a playlist and speaks in `(file, offset)`, while the
//! listener has one Position in the Book, so the mapping between the two lives
//! here, in one tested place.

use crate::models::NarrationFile;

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

/// A narration laid out as files that play back to back.
///
/// `starts` follow the catalogue's chapter marks, which are already relative to
/// the whole narration; Media3 concatenates the files in the same order, so the
/// two only disagree by the small drift between a stored chapter duration and
/// the decoder's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    starts: Vec<i64>,
    durations: Vec<i64>,
}

impl Timeline {
    /// Build from `(start_ms, duration_ms)` pairs in listening order.
    pub fn new(files: impl IntoIterator<Item = (i64, i64)>) -> Self {
        let mut starts = Vec::new();
        let mut durations = Vec::new();
        for (start, duration) in files {
            starts.push(start.max(0));
            durations.push(duration.max(0));
        }
        Self { starts, durations }
    }

    /// Build from the catalogue's ordered file list.
    pub fn from_files(files: &[NarrationFile]) -> Self {
        Self::new(files.iter().map(|file| (file.start_ms, file.duration_ms)))
    }

    /// One entry per file; a single container is a timeline of one.
    pub fn len(&self) -> usize {
        self.starts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// The end of the whole narration, or zero before any file is known.
    pub fn total_ms(&self) -> i64 {
        self.starts
            .iter()
            .zip(&self.durations)
            .map(|(start, duration)| start.saturating_add(*duration))
            .max()
            .unwrap_or(0)
    }

    /// Where a file's position sits on the narration's timeline.
    ///
    /// Never clamped to the file's declared duration: a real file can run a
    /// little past its metadata, and clamping there would make the displayed
    /// Position stall while the audio keeps playing.
    pub fn global_position(&self, item_index: usize, item_position_ms: i64) -> i64 {
        let start = self.starts.get(item_index).copied().unwrap_or(0);
        start.saturating_add(item_position_ms.max(0))
    }

    /// The file and the offset inside it for a Position in the whole narration.
    ///
    /// A position exactly on a boundary belongs to the file that starts there,
    /// so a seek to "chapter 4" lands at 0:00 of chapter 4, not the last
    /// millisecond of chapter 3.
    pub fn locate(&self, global_ms: i64) -> (usize, i64) {
        let target = global_ms.max(0);
        if self.starts.is_empty() {
            return (0, target);
        }
        let mut index = 0;
        for (candidate, start) in self.starts.iter().enumerate() {
            if *start <= target {
                index = candidate;
            } else {
                break;
            }
        }
        (index, target - self.starts[index])
    }

    /// Resolve a jump (a notification skip, say) through the whole narration.
    pub fn jump(&self, item_index: usize, item_position_ms: i64, delta_ms: i64) -> (usize, i64) {
        self.locate(
            self.global_position(item_index, item_position_ms)
                .saturating_add(delta_ms),
        )
    }

    /// The narration's duration, falling back to the player's own duration when
    /// the catalogue has none (a container with no declared duration).
    pub fn duration_or(&self, fallback_ms: i64) -> i64 {
        match self.total_ms() {
            0 => fallback_ms.max(0),
            total => total,
        }
    }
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

    fn three_files() -> Timeline {
        Timeline::new([
            (0, 1_800_000),
            (1_800_000, 2_400_000),
            (4_200_000, 3_600_000),
        ])
    }

    #[test]
    fn a_report_inside_a_later_file_counts_from_the_start_of_the_book() {
        let timeline = three_files();
        assert_eq!(timeline.global_position(0, 0), 0);
        assert_eq!(timeline.global_position(1, 5_000), 1_805_000);
        assert_eq!(timeline.global_position(2, 3_600_000), 7_800_000);
        assert_eq!(timeline.total_ms(), 7_800_000);
    }

    #[test]
    fn a_seek_onto_a_boundary_lands_at_the_start_of_that_file() {
        let timeline = three_files();
        assert_eq!(timeline.locate(1_800_000), (1, 0));
        assert_eq!(timeline.locate(4_200_000), (2, 0));
        assert_eq!(timeline.locate(0), (0, 0));
    }

    #[test]
    fn a_seek_just_before_a_boundary_stays_in_the_previous_file() {
        let timeline = three_files();
        assert_eq!(timeline.locate(1_799_999), (0, 1_799_999));
        assert_eq!(timeline.locate(4_199_999), (1, 2_399_999));
    }

    #[test]
    fn a_round_trip_through_every_file_is_exact() {
        // Thirty hours in half-hour files, the shape of a real set.
        let files: Vec<(i64, i64)> = (0..60)
            .map(|index| (index * 1_800_000, 1_800_000))
            .collect();
        let timeline = Timeline::new(files.clone());

        for (index, (start, duration)) in files.iter().enumerate() {
            assert_eq!(timeline.locate(*start), (index, 0), "file {index} start");
            assert_eq!(
                timeline.locate(start + duration - 1),
                (index, duration - 1),
                "file {index} last millisecond"
            );
            assert_eq!(
                timeline.global_position(index, duration - 1),
                start + duration - 1
            );
        }
        assert_eq!(timeline.total_ms(), 60 * 1_800_000);
        assert_eq!(timeline.locate(60 * 1_800_000), (59, 1_800_000));
    }

    #[test]
    fn a_position_past_the_end_stays_in_the_last_file() {
        let timeline = three_files();
        assert_eq!(timeline.locate(8_000_000), (2, 3_800_000));
        assert_eq!(timeline.duration_or(0), 7_800_000);
    }

    #[test]
    fn a_negative_position_is_the_beginning() {
        let timeline = three_files();
        assert_eq!(timeline.locate(-5_000), (0, 0));
        assert_eq!(timeline.global_position(1, -5_000), 1_800_000);
    }

    #[test]
    fn a_skip_crosses_a_file_boundary_in_both_directions() {
        let timeline = three_files();
        // Ten seconds into file two, back thirty: the last twenty of file one.
        assert_eq!(timeline.jump(1, 10_000, -30_000), (0, 1_780_000));
        // Ten seconds before the last file's end, forward thirty: twenty past
        // it on the timeline, which the player clamps to the end.
        assert_eq!(timeline.jump(2, 3_590_000, 30_000), (2, 3_620_000));
        // Last second of file one, forward thirty: twenty-nine into file two.
        assert_eq!(timeline.jump(0, 1_799_000, 30_000), (1, 29_000));
    }

    #[test]
    fn an_empty_timeline_keeps_the_raw_position() {
        let timeline = Timeline::default();
        assert!(timeline.is_empty());
        assert_eq!(timeline.len(), 0);
        assert_eq!(timeline.total_ms(), 0);
        assert_eq!(timeline.duration_or(42_000), 42_000);
        assert_eq!(timeline.locate(42_000), (0, 42_000));
        assert_eq!(timeline.global_position(3, 42_000), 42_000);
    }

    #[test]
    fn a_single_file_is_the_identity() {
        let timeline = Timeline::new([(0, 5_400_000)]);
        assert_eq!(timeline.len(), 1);
        assert_eq!(timeline.locate(0), (0, 0));
        assert_eq!(timeline.locate(5_400_000), (0, 5_400_000));
        assert_eq!(timeline.global_position(0, 1_234), 1_234);
        assert_eq!(timeline.duration_or(0), 5_400_000);
    }
}
