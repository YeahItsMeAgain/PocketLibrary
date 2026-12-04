//! The book's own words, extracted from the EPUB for the aligner.
//!
//! The aligner never guesses a transcript: it force-aligns these sentences. The
//! artifact key uses [`BookText::hash`], so replacing the EPUB invalidates the
//! map even when the title and narration are unchanged.
//!
//! Chapter slicing is proportional: a narration chapter's share of the audio
//! time selects the same share of the book's characters. Chapter marks and EPUB
//! spine entries do not correspond one-to-one in real files, and the aligner's
//! confidence is the honest signal when the split is wrong. Whole-book files
//! (one unit) use every sentence.

use std::io::Cursor;

use rbook::Epub;
use scraper::Html;

/// A book's sentences, ready to be sliced per narration chapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookText {
    pub sentences: Vec<String>,
    /// SHA-256-style content identity of the sentence list.
    pub hash: String,
    /// The EPUB spine section each sentence came from, parallel to
    /// [`Self::sentences`]. A sentence's position is a property of the text, so
    /// the map can carry it: Follow then searches one section instead of the
    /// whole book, which is what makes a repeated line resolvable.
    pub sections: Vec<usize>,
    /// Cumulative character count before each sentence.
    starts: Vec<usize>,
    total_chars: usize,
}

/// The fraction of a sentence range where one sentence starts.
///
/// [`BookText::chapter_slice`] selects sentences by character offset, so this
/// inverse counts characters too: the probe reports a sentence index and the
/// rest of the shell addresses text by fraction, and mixing the two by count
/// would put an anchor a few sentences off in a chapter of short lines.
pub fn sentence_fraction(slice: &[String], offset: usize, from: f64, to: f64) -> f64 {
    let total: usize = slice.iter().map(|sentence| sentence.chars().count()).sum();
    if total == 0 {
        return from;
    }
    let before: usize = slice
        .iter()
        .take(offset.min(slice.len()))
        .map(|sentence| sentence.chars().count())
        .sum();
    from + (to - from) * (before as f64 / total as f64)
}

impl BookText {
    pub fn from_sentences(sentences: Vec<String>) -> Self {
        let sentences: Vec<String> = sentences
            .into_iter()
            .map(|sentence| sentence.trim().to_owned())
            .filter(|sentence| !sentence.is_empty())
            .collect();
        let mut starts = Vec::with_capacity(sentences.len());
        let mut cursor = 0usize;
        for sentence in &sentences {
            starts.push(cursor);
            cursor += sentence.chars().count() + 1;
        }
        let joined = sentences.join("\n");
        let hash = blake3::hash(joined.as_bytes()).to_hex().to_string();
        let sections = vec![0; sentences.len()];
        Self {
            sentences,
            hash,
            sections,
            starts,
            total_chars: cursor,
        }
    }

    /// The same sentences, each tagged with the spine section it came from.
    ///
    /// The tags are only kept when they line up one-to-one; a caller that
    /// filtered the list must not shift every later tag by one.
    pub fn from_sectioned(sentences: Vec<String>, sections: Vec<usize>) -> Self {
        let mut book = Self::from_sentences(sentences);
        if sections.len() == book.sentences.len() {
            book.sections = sections;
        }
        book
    }

    pub fn is_empty(&self) -> bool {
        self.sentences.is_empty()
    }

    pub fn len(&self) -> usize {
        self.sentences.len()
    }

    /// The contiguous sentence slice whose character midpoints fall inside the
    /// fraction range. The slice is never empty when the book is not empty, so
    /// a short chapter still gets a sentence to align.
    pub fn chapter_slice(&self, start_fraction: f64, end_fraction: f64) -> &[String] {
        let range = self.sentence_range(start_fraction, end_fraction);
        &self.sentences[range]
    }

    /// The index range [`Self::chapter_slice`] returns.
    ///
    /// The aligner needs the global sentence index of every kept sentence, so a
    /// window entry can record where in the book its text lives.
    pub fn sentence_range(&self, start_fraction: f64, end_fraction: f64) -> std::ops::Range<usize> {
        if self.sentences.is_empty() {
            return 0..0;
        }
        let total = self.total_chars.max(1) as f64;
        let start = (start_fraction.clamp(0.0, 1.0) * total) as usize;
        let end = (end_fraction.clamp(0.0, 1.0) * total) as usize;
        let first = self
            .starts
            .iter()
            .position(|offset| *offset + self.midpoint_width(*offset) > start)
            .unwrap_or(0);
        let mut last = self
            .starts
            .iter()
            .position(|offset| *offset >= end)
            .unwrap_or(self.sentences.len());
        if last <= first {
            last = (first + 1).min(self.sentences.len());
        }
        first..last
    }

    /// The spine section a global sentence came from.
    pub fn section_of(&self, sentence: usize) -> Option<usize> {
        self.sections.get(sentence).copied()
    }

    fn midpoint_width(&self, start: usize) -> usize {
        // The sentence's own width is not stored separately; the next start is
        // the end, and the final sentence ends at total_chars.
        let next = self
            .starts
            .iter()
            .copied()
            .find(|offset| *offset > start)
            .unwrap_or(self.total_chars);
        next.saturating_sub(start)
    }
}

/// Why a book could not be turned into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlignTextError {
    Epub(String),
    Empty,
}

impl std::fmt::Display for AlignTextError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Epub(message) => write!(formatter, "the EPUB could not be read: {message}"),
            Self::Empty => write!(formatter, "the EPUB contains no readable sentences"),
        }
    }
}

impl std::error::Error for AlignTextError {}

/// Extract the readable spine text and split it into sentences.
pub fn extract_epub(bytes: &[u8]) -> Result<BookText, AlignTextError> {
    let epub = Epub::options()
        .skip_toc(true)
        .read(Cursor::new(bytes.to_vec()))
        .map_err(|error| AlignTextError::Epub(error.to_string()))?;

    let mut text = String::new();
    // (byte start, byte end, spine section) for every document that was read.
    let mut spans: Vec<(usize, usize, usize)> = Vec::new();
    for (section, entry) in epub.spine().iter().enumerate() {
        let Some(manifest_entry) = entry.manifest_entry() else {
            continue;
        };
        let Ok(xhtml) = manifest_entry.read_str() else {
            continue;
        };
        let start = text.len();
        text.push('\n');
        text.push_str(&html_text(&xhtml));
        text.push('\n');
        spans.push((start, text.len(), section));
    }

    let spanned = split_sentences_at(&text);
    if spanned.is_empty() {
        return Err(AlignTextError::Empty);
    }
    let sections = spanned
        .iter()
        .map(|(_, offset)| {
            spans
                .iter()
                .rev()
                .find(|(start, _, _)| *offset >= *start)
                .map_or(0, |(_, _, section)| *section)
        })
        .collect();
    let sentences = spanned.into_iter().map(|(sentence, _)| sentence).collect();
    Ok(BookText::from_sectioned(sentences, sections))
}

/// Strip tags and scripts from one XHTML document, keeping block breaks.
fn html_text(xhtml: &str) -> String {
    let document = Html::parse_document(xhtml);
    let mut text = String::new();
    for node in document.root_element().descendants() {
        let skipped = node.ancestors().any(|ancestor| {
            ancestor
                .value()
                .as_element()
                .is_some_and(|element| matches!(element.name(), "script" | "style" | "head"))
        });
        if skipped {
            continue;
        }
        if let Some(element) = node.value().as_element() {
            match element.name() {
                "p" | "div" | "br" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    text.push('\n');
                }
                _ => {}
            }
        }
        if let Some(value) = node.value().as_text() {
            // A source line wrap inside a text node is whitespace, not a
            // paragraph. Only the block markers pushed above are newlines, so
            // the sentence splitter can treat a newline as a real block edge
            // without fragmenting a line-wrapped `<p>`.
            for (index, line) in value.split(['\n', '\r']).enumerate() {
                if index > 0 {
                    text.push(' ');
                }
                text.push_str(line);
            }
            text.push(' ');
        }
    }
    text
}

/// Split prose into sentences at `.`, `!` and `?`, keeping closing quotes.
///
/// Deliberately simple: an abbreviation may split early, and the aligner will
/// report lower confidence for that sentence rather than pretending otherwise.
/// Split prose into sentences at `.`, `!` and `?`, keeping closing quotes.
///
/// Deliberately simple: an unknown abbreviation may still split early, and the
/// aligner reports lower confidence for that sentence rather than pretending
/// otherwise. The common titles and references are named so "Mr. Bennet" does
/// not become two sentences.
pub fn split_sentences(text: &str) -> Vec<String> {
    split_sentences_at(text)
        .into_iter()
        .map(|(sentence, _)| sentence)
        .collect()
}

/// The same split, keeping each sentence's byte offset in `text`.
///
/// [`extract_epub`] uses the offset to tag the sentence with its spine section;
/// the offset is the first non-whitespace byte of the sentence.
fn split_sentences_at(text: &str) -> Vec<(String, usize)> {
    const ABBREVIATIONS: &[&str] = &[
        "mr", "mrs", "ms", "dr", "prof", "st", "jr", "sr", "vs", "etc", "fig", "no", "vol", "ch",
        "pp", "mt", "ft", "gen", "col", "capt", "rev", "hon",
    ];
    let mut sentences = Vec::new();
    let mut start = 0usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();

    let mut push = |raw: &str, at: usize| {
        let trimmed = raw.trim();
        if !trimmed.chars().any(char::is_alphanumeric) {
            return;
        }
        let offset = at + raw.len().saturating_sub(raw.trim_start().len());
        sentences.push((collapse_whitespace(trimmed), offset));
    };

    for (position, (byte, character)) in chars.iter().enumerate() {
        // A block boundary ends a sentence even when the block itself has no
        // terminal punctuation: a heading, a dedication, a contents entry or
        // the last line of a copyright page are separate units, not
        // prefixes of the prose that follows. Without this, *Ready Player
        // One*'s copyright tail, dedication, contents page and the prologue's
        // opening sentence became one 823-character "sentence" that the
        // aligner then had to place over two minutes of narration.
        if matches!(character, '\n' | '\r') {
            push(&text[start..*byte], start);
            start = *byte + character.len_utf8();
            continue;
        }
        if !matches!(character, '.' | '!' | '?') {
            continue;
        }
        if *character == '.' && is_abbreviation(&text[..chars[position].0], ABBREVIATIONS) {
            continue;
        }
        // Include closing quotes and brackets in the sentence.
        let mut next = position + 1;
        while next < chars.len() && matches!(chars[next].1, '"' | '\'' | '”' | '’' | ')' | ']')
        {
            next += 1;
        }
        let at_end = next >= chars.len();
        let has_space = !at_end && chars[next].1.is_whitespace();
        if !at_end && !has_space {
            continue;
        }
        let end = if at_end { text.len() } else { chars[next].0 };
        push(&text[start..end], start);
        start = if at_end { text.len() } else { chars[next].0 };
    }
    push(&text[start..], start);
    sentences
}

fn collapse_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// True when the word immediately before `before` is a known abbreviation.
fn is_abbreviation(before: &str, abbreviations: &[&str]) -> bool {
    let word = before
        .split_whitespace()
        .next_back()
        .unwrap_or("")
        .trim_matches(|character: char| !character.is_alphanumeric() && character != '.')
        .trim_end_matches('.')
        .to_lowercase();
    abbreviations.contains(&word.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_split_on_terminal_punctuation_and_keep_quotes() {
        let text = "CHAPTER I.\n\nIt is a truth. \"Do you agree?\" she asked!\nMr. Bennet replied.";
        let sentences = split_sentences(text);
        assert_eq!(
            sentences,
            vec![
                "CHAPTER I.",
                "It is a truth.",
                "\"Do you agree?\"",
                "she asked!",
                "Mr. Bennet replied.",
            ]
        );
    }

    #[test]
    fn an_unpunctuated_block_does_not_merge_into_the_prose_after_it() {
        // *Ready Player One*'s copyright tail, dedication and contents page
        // have no terminal punctuation. Treating the block break as nothing
        // made one 823-character "sentence" that swallowed the prologue's
        // opening line, and the aligner then spent the first two minutes of
        // narration trying to place unread front matter.
        let text = "PS3603.L548R43 2011\nFor Susan and Libby\nContents\nPrologue\nEveryone my age remembers the contest.";
        assert_eq!(
            split_sentences(text),
            vec![
                "PS3603.L548R43 2011",
                "For Susan and Libby",
                "Contents",
                "Prologue",
                "Everyone my age remembers the contest.",
            ]
        );
        // A block that does end with punctuation still ends where it did.
        assert_eq!(
            split_sentences("A heading\nA sentence. Another sentence."),
            vec!["A heading", "A sentence.", "Another sentence."]
        );
    }

    #[test]
    fn a_changed_sentence_list_changes_the_hash() {
        let first = BookText::from_sentences(vec!["One.".to_owned(), "Two.".to_owned()]);
        let second = BookText::from_sentences(vec!["One.".to_owned(), "Three.".to_owned()]);
        assert_ne!(first.hash, second.hash);
        assert_eq!(first.hash.len(), 64);
        assert_eq!(
            first,
            BookText::from_sentences(vec!["One.".to_owned(), "Two.".to_owned()])
        );
    }

    #[test]
    fn an_epub_spine_becomes_sentences_with_a_content_hash() {
        let book = extract_epub(include_bytes!("../tests/fixtures/align/mini.epub"))
            .expect("fixture EPUB");
        assert_eq!(
            book.sentences,
            vec![
                "CHAPTER I.",
                "It is a truth universally acknowledged.",
                "Mr. Bennet replied that he had not.",
                "Another sentence follows!",
            ]
        );
        assert_eq!(book.hash.len(), 64);
        // A different sentence list cannot share the artifact key.
        let other = BookText::from_sentences(book.sentences[..2].to_vec());
        assert_ne!(book.hash, other.hash);
    }

    #[test]
    fn chapter_slices_are_contiguous_and_never_empty() {
        let book =
            BookText::from_sentences((0..10).map(|index| format!("Sentence {index}.")).collect());
        let first = book.chapter_slice(0.0, 0.2);
        let second = book.chapter_slice(0.2, 0.4);
        assert!(!first.is_empty());
        assert!(!second.is_empty());
        assert_eq!(first.first().unwrap(), "Sentence 0.");
        assert_eq!(second.first().unwrap(), "Sentence 2.");

        // A degenerate range still yields one sentence.
        let tiny = book.chapter_slice(0.5, 0.5);
        assert_eq!(tiny.len(), 1);

        // The last chapter consumes through the end.
        assert_eq!(book.chapter_slice(0.9, 1.0).last().unwrap(), "Sentence 9.");
    }
}
