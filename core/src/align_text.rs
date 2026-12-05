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
//!
//! Footnote and endnote bodies are moved to the marker that reads them. Many
//! EPUBs store a footnote body at the end of the spine section, while the
//! narrator reads it inline where the marker sits. Because the aligner places
//! text monotonically, a body left at the section's end stretches the local map
//! by the length of the displaced text. The body is emitted at its first
//! referring anchor instead, which keeps the sentence order the order of
//! narration; [`html_text`] documents the exact rule.

use std::collections::HashMap;
use std::io::Cursor;

use rbook::Epub;
use scraper::{ElementRef, Html};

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
///
/// Footnote and endnote bodies are emitted where they are read, not where the
/// EPUB stores them. A body is a block element — a paragraph, list item, div,
/// aside, blockquote or definition — that an inline anchor earlier in the same
/// document links to, and that opens with the marker the anchor prints (`*`,
/// `†`, `‡`, `§`, `¶`, a superscript digit or a superscript letter). Each such
/// body is moved to its first referring anchor, so a narrator who reads the
/// note inline gets the order the recording has. A body left at the end of the
/// section would otherwise stretch the forced aligner's monotonic map by the
/// length of the displaced text.
///
/// The link is the whole test: no block moves unless a link in the prose names
/// it, so a bullet list, a scene break or a table of contents is untouched.
fn html_text(xhtml: &str) -> String {
    let document = Html::parse_document(xhtml);
    let root = document.root_element();
    let elements: Vec<ElementRef<'_>> = root.descendent_elements().collect();
    // Element order by node identity, so an id or an ancestor maps to its
    // index in `elements` without naming ego-tree's node type.
    let mut order: HashMap<_, usize> = HashMap::new();
    for (index, element) in elements.iter().enumerate() {
        order.insert(element.id(), index);
    }
    let parent_of: Vec<Option<usize>> = elements
        .iter()
        .map(|element| {
            element
                .parent()
                .and_then(|parent| order.get(&parent.id()).copied())
        })
        .collect();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    for (index, element) in elements.iter().enumerate() {
        if let Some(id) = element.attr("id") {
            ids.entry(id).or_insert(index);
        }
    }

    // The first referring anchor for each note body, keyed by body index.
    let mut referred: HashMap<usize, usize> = HashMap::new();
    for (anchor, element) in elements.iter().enumerate() {
        if element.value().name() != "a" {
            continue;
        }
        let Some(href) = element.attr("href") else {
            continue;
        };
        let Some(id) = href.strip_prefix('#') else {
            continue;
        };
        let Some(&target) = ids.get(id) else {
            continue;
        };
        // The forward link must sit in running prose, not in a nav or a
        // contents list where the same numbering is navigation, not a note.
        if !element
            .ancestors()
            .filter_map(ElementRef::wrap)
            .any(|parent| {
                matches!(
                    parent.value().name(),
                    "p" | "li" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                )
            })
        {
            continue;
        }
        // A marker mid-sentence is a citation, and inserting the body there
        // would cut the sentence in half. Only a marker that ends the prose it
        // follows is a note read inline.
        if !ends_a_sentence(*element) {
            continue;
        }
        // The id can sit on an inner `<a>`; the body is the nearest block, and
        // it has to read as the marker this link printed.
        let Some(body) = note_block(&elements, &parent_of, target) else {
            continue;
        };
        if body <= anchor {
            continue;
        }
        if !opens_with_marker(elements[body], *element) {
            continue;
        }
        referred.entry(body).or_insert(anchor);
    }

    // When both a container and one of its paragraphs are referred, move only
    // the paragraph: it has the precise anchor, and hiding it inside the
    // container's move would put every note at the container's first marker.
    // Moving only the innermost bodies never duplicates text, because each
    // moved subtree is hidden wherever it was.
    let mut bodies: Vec<usize> = referred.keys().copied().collect();
    bodies.sort_unstable();
    let bodies: Vec<usize> = bodies
        .iter()
        .copied()
        .filter(|index| {
            !bodies
                .iter()
                .any(|other| other != index && is_ancestor(elements[*index], elements[*other]))
        })
        .collect();

    // One insertion per anchor, its bodies in document order.
    let mut plan: Vec<(usize, Vec<ElementRef<'_>>)> = Vec::new();
    for &body in &bodies {
        let Some(&anchor) = referred.get(&body) else {
            continue;
        };
        match plan.iter_mut().find(|(at, _)| *at == anchor) {
            Some((_, group)) => group.push(elements[body]),
            None => plan.push((anchor, vec![elements[body]])),
        }
    }
    let insertions: Vec<(ElementRef<'_>, Vec<ElementRef<'_>>)> = plan
        .into_iter()
        .map(|(anchor, group)| (elements[anchor], group))
        .collect();
    let moved: Vec<ElementRef<'_>> = bodies.iter().map(|index| elements[*index]).collect();
    // The inline marker glyph is not narration: drop it once its note body is
    // moved, so the body's own leader is the only marker in the text. Only the
    // anchors of bodies actually moved lose their glyph.
    let markers: Vec<ElementRef<'_>> = bodies
        .iter()
        .filter_map(|body| referred.get(body))
        .map(|anchor| elements[*anchor])
        .collect();
    render_text(root, &moved, &markers, &insertions)
}

/// The nearest block that can be a note body at or above an id target.
///
/// The innermost block wins, so an id on the body's own paragraph is preferred
/// to its enclosing div.
fn note_block(
    elements: &[ElementRef<'_>],
    parent_of: &[Option<usize>],
    target: usize,
) -> Option<usize> {
    let block_like = |element: ElementRef<'_>| {
        matches!(
            element.value().name(),
            "p" | "li" | "div" | "aside" | "blockquote" | "dd"
        )
    };
    let mut candidate = Some(target);
    while let Some(index) = candidate {
        let element = *elements.get(index)?;
        if block_like(element) {
            return Some(index);
        }
        candidate = parent_of.get(index).copied().flatten();
    }
    None
}

/// True when `body` opens with the marker its referring `link` prints.
///
/// The marker must be short and sit at the very start of the block's text.
/// A leader character is accepted on its own; a digit or letter needs the
/// link's own text to match it, so ordinary numbered prose cannot qualify.
fn opens_with_marker(body: ElementRef<'_>, link: ElementRef<'_>) -> bool {
    let marker: String = link.text().collect();
    let marker = marker.trim();
    if marker.is_empty() || marker.chars().count() > 3 {
        return false;
    }
    let text: String = body.text().collect();
    let Some(text) = text.trim_start().strip_prefix(marker) else {
        return false;
    };
    if marker
        .chars()
        .next()
        .is_some_and(|first| matches!(first, '*' | '†' | '‡' | '§' | '¶'))
    {
        return true;
    }
    // A digit or letter is only a marker in superscript context.
    let superscript = link.ancestors().any(|ancestor| {
        ancestor
            .value()
            .as_element()
            .is_some_and(|element| element.name() == "sup")
    }) || link
        .descendent_elements()
        .any(|inner| inner.value().name() == "sup");
    if !superscript {
        return false;
    }
    // The marker must be its own word, not the stem of a longer number.
    text.is_empty() || text.starts_with(char::is_whitespace)
}

/// True when the marker `link` closes the prose before it.
///
/// A note read inline follows a sentence, so the marker sits after terminal
/// punctuation. A marker in the middle of a sentence is a citation; moving the
/// body there would split the sentence, which is worse than leaving the note
/// where the publisher stored it.
fn ends_a_sentence(link: ElementRef<'_>) -> bool {
    let Some(block) = link
        .ancestors()
        .filter_map(ElementRef::wrap)
        .find(|parent| {
            matches!(
                parent.value().name(),
                "p" | "li" | "blockquote" | "dd" | "div"
            )
        })
    else {
        return false;
    };
    let link_id = link.id();
    let mut before = String::new();
    for node in block.descendants() {
        if node.id() == link_id {
            break;
        }
        if let Some(value) = node.value().as_text() {
            before.push_str(value);
        }
    }
    let before = before.trim_end();
    if before.is_empty() {
        return false;
    }
    before
        .chars()
        .next_back()
        .is_some_and(|last| matches!(last, '.' | '!' | '?' | '"' | '\'' | '”' | '’' | ')' | ']'))
}

/// True when `ancestor` is a proper ancestor of `node`.
fn is_ancestor(ancestor: ElementRef<'_>, node: ElementRef<'_>) -> bool {
    let ancestor = ancestor.id();
    node.ancestors().any(|parent| parent.id() == ancestor)
}

/// Emit one element's text, skipping moved bodies and dropped markers, and
/// inserting each body after its anchor's subtree.
fn render_text(
    root: ElementRef<'_>,
    moved: &[ElementRef<'_>],
    markers: &[ElementRef<'_>],
    insertions: &[(ElementRef<'_>, Vec<ElementRef<'_>>)],
) -> String {
    let moved_ids: Vec<_> = moved.iter().map(|body| body.id()).collect();
    let marker_ids: Vec<_> = markers.iter().map(|marker| marker.id()).collect();
    let insertions: Vec<(_, Vec<ElementRef<'_>>)> = insertions
        .iter()
        .map(|(anchor, bodies)| (anchor.id(), bodies.clone()))
        .collect();
    let mut text = String::new();
    let mut nodes = root.descendants().peekable();
    while let Some(node) = nodes.next() {
        let hidden = moved_ids
            .iter()
            .chain(marker_ids.iter())
            .any(|body| node.id() == *body || node.ancestors().any(|parent| parent.id() == *body));
        if !hidden {
            let skipped = node.ancestors().any(|ancestor| {
                ancestor
                    .value()
                    .as_element()
                    .is_some_and(|element| matches!(element.name(), "script" | "style" | "head"))
            });
            if !skipped {
                if let Some(element) = node.value().as_element() {
                    match element.name() {
                        "p" | "div" | "br" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                            text.push('\n');
                        }
                        _ => {}
                    }
                }
                if let Some(value) = node.value().as_text() {
                    // A source line wrap inside a text node is whitespace, not
                    // a paragraph. Only the block markers pushed above are
                    // newlines, so the sentence splitter can treat a newline as
                    // a real block edge without fragmenting a line-wrapped
                    // `<p>`.
                    for (index, line) in value.split(['\n', '\r']).enumerate() {
                        if index > 0 {
                            text.push(' ');
                        }
                        text.push_str(line);
                    }
                    text.push(' ');
                }
            }
        }
        // The anchor's subtree is over when the next node is no longer inside
        // it. Insert there, before the prose that follows the marker.
        for (anchor, bodies) in &insertions {
            let inside =
                node.id() == *anchor || node.ancestors().any(|parent| parent.id() == *anchor);
            if !inside {
                continue;
            }
            let next_inside = nodes.peek().is_some_and(|next| {
                next.id() == *anchor || next.ancestors().any(|parent| parent.id() == *anchor)
            });
            if !next_inside {
                for body in bodies {
                    text.push_str(&render_text(*body, &[], &[], &[]));
                }
            }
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
    fn a_note_body_is_emitted_at_the_marker_that_reads_it() {
        // The shape *Ready Player One* stores: a body at the end of the
        // section, linked from the prose where the narrator reads it. The
        // extracted order must be the order of the recording.
        let xhtml = r##"<html><body>
            <p>Halliday is surrounded by teenagers.<a id="a1" href="#n1"><sup>*</sup></a> Halliday is dancing, too.</p>
            <p>He stops suddenly.<a id="a2" href="#n2"><sup>†</sup></a> The scene changes.</p>
            <div class="notes">
              <p id="n1"><a href="#a1">*</a> The teenagers are extras from John Hughes films.</p>
              <p id="n2"><a href="#a2">†</a> The set is from <em>Heathers</em>.</p>
            </div>
        </body></html>"##;
        assert_eq!(
            split_sentences(&html_text(xhtml)),
            vec![
                "Halliday is surrounded by teenagers.",
                "* The teenagers are extras from John Hughes films.",
                "Halliday is dancing, too.",
                "He stops suddenly.",
                "† The set is from Heathers .",
                "The scene changes.",
            ]
        );
    }

    #[test]
    fn a_bullet_or_a_contents_entry_is_not_a_note() {
        // A leader character at the start of a block is not enough on its own:
        // the block has to be the target of a forward link from the prose.
        let xhtml = r##"<html><body>
            <p>Some prose here.</p>
            <ul><li>* A bullet, not a note.</li><li>† Another bullet.</li></ul>
            <nav><a href="#s1">1</a> <a href="#s2">2</a></nav>
            <p id="s1">1 First chapter.</p>
            <p id="s2">2 Second chapter.</p>
        </body></html>"##;
        assert_eq!(
            split_sentences(&html_text(xhtml)),
            vec![
                "Some prose here.",
                "* A bullet, not a note.",
                "† Another bullet.",
                "1 2",
                "1 First chapter.",
                "2 Second chapter.",
            ]
        );
    }

    #[test]
    fn a_numbered_reference_in_prose_only_moves_a_matching_superscript_note() {
        // A prose link to numbered material moves nothing: without a
        // superscript the number is a reference, not a footnote marker.
        let prose = r##"<html><body>
            <p>As shown in <a href="#ref">1</a>, the rule holds.</p>
            <p id="ref">1 Some numbered reference.</p>
        </body></html>"##;
        assert_eq!(
            split_sentences(&html_text(prose)),
            vec![
                "As shown in 1 , the rule holds.",
                "1 Some numbered reference."
            ]
        );
        // A superscript link does move the note, and the two-line body stays
        // together under the marker.
        let note = r##"<html><body>
            <p>As shown here.<sup><a href="#n1">1</a></sup></p>
            <p id="n1">1 A footnote with two sentences. It continues here.</p>
        </body></html>"##;
        assert_eq!(
            split_sentences(&html_text(note)),
            vec![
                "As shown here.",
                "1 A footnote with two sentences.",
                "It continues here.",
            ]
        );
    }

    #[test]
    fn a_note_link_from_a_nav_does_not_move_a_chapter_title() {
        // Endnote pages often list their own targets in a nav. A contents list
        // that links a heading must not reorder the headings.
        let xhtml = r##"<html><body>
            <nav><a href="#c1">1</a></nav>
            <h1 id="c1">1 A Chapter</h1>
            <p>The chapter's prose.</p>
        </body></html>"##;
        assert_eq!(
            split_sentences(&html_text(xhtml)),
            vec!["1", "1 A Chapter", "The chapter's prose."]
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
