//! The desk's ordering over a merged search page.
//!
//! Split from `super::parse` when the ranking tests pushed that module past
//! its size budget. The page parser owns the wire shape and the URL; this
//! module owns what the reader sees first: an exact title, then a prefix, then
//! loose word coverage, with audio evidence only separating equal rows.

use unicode_normalization::UnicodeNormalization;

use super::audio_quality::{AudioEvidence, row_evidence};
use super::parse::{LibgenResult, MediaKind, SearchQuery, language_matches};

/// Put the rows that answer the user's words first.
///
/// LG+ has no relevance order. The index bridge narrows the candidate set to
/// one work, but translations of that work and ISBN collisions can still lead
/// the page. This score is deliberately small and deterministic: title
/// coverage outranks author coverage, an exact or prefix title match wins, and
/// the requested language and EPUB break the remaining ties.
///
/// Text is compared after case, accent and punctuation folding, so `Pokémon:`
/// matches `pokemon` and `Dune:` matches `dune`.
///
/// Audio rows carry one more tiebreak: within an equal score, a measured
/// narration sits above one whose provider reported no length or size, and a
/// row known to be too short sits last. That only separates equally relevant
/// rows: it never lifts an unmeasured audiobook above a closer title, and it
/// never hides a row (the runtime floor lives in [`SearchQuery::matches_filters`]
/// and the providers' own evidence checks).
pub(crate) fn rank_results(results: &mut [LibgenResult], query: &SearchQuery) {
    let title_text = if !query.title.trim().is_empty() {
        query.title.as_str()
    } else if !query.query.trim().is_empty() {
        query.query.as_str()
    } else {
        // An author-only search ranks the name it was given.
        query.author.as_str()
    };
    let title_terms = words(title_text);
    let author_terms = words(&query.author);
    let language = query.language.trim();
    if title_terms.is_empty() && author_terms.is_empty() && language.is_empty() {
        return;
    }
    results.sort_by_key(|result| {
        (
            std::cmp::Reverse(score(result, &title_terms, &author_terms, language)),
            evidence_rank(result),
        )
    });
}

/// Whether any row on a page actually is the work the user named.
///
/// The Open Library bridge trusts a Libgen ISBN batch to speak for one work,
/// but an edition's identifier list on Libgen can carry another edition's
/// ISBNs: *Mimic*'s Orion ISBNs sit on the French *Pietà* edition, so the
/// batch answers with French files whose title never mentions Mimic. A page
/// like that (or one the client filters emptied) must not be accepted as the
/// answer just because its badge reported rows; the caller falls back to the
/// mirror's own text search instead.
///
/// Structured title/author words must land where they belong (title words in
/// the title, author words in the authors). A free-text query mixes the two,
/// so its words may be split across a row's title and authors.
pub(crate) fn page_answers_query(results: &[LibgenResult], query: &SearchQuery) -> bool {
    let structured_title = !query.title.trim().is_empty();
    let title_text = if structured_title {
        query.title.as_str()
    } else if !query.query.trim().is_empty() {
        query.query.as_str()
    } else {
        query.author.as_str()
    };
    let title_terms = words(title_text);
    let author_terms = words(&query.author);
    if title_terms.is_empty() && author_terms.is_empty() {
        return !results.is_empty();
    }
    results.iter().any(|result| {
        let title = words(&result.title).join(" ");
        let authors = words(&result.authors.join(" ")).join(" ");
        let author_ok = author_terms
            .iter()
            .all(|term| authors.contains(term.as_str()));
        let title_ok = if structured_title {
            title_terms.iter().all(|term| title.contains(term.as_str()))
        } else {
            let combined = format!("{title} {authors}");
            title_terms
                .iter()
                .all(|term| combined.contains(term.as_str()))
        };
        author_ok && title_ok
    })
}

/// Books are always verified. Audio rows the provider could not measure rank
/// below measured ones, and a row known to be too short ranks last; none are
/// hidden by the ranking itself.
fn evidence_rank(result: &LibgenResult) -> u8 {
    if result.media == MediaKind::Book {
        return 0;
    }
    match row_evidence(result) {
        AudioEvidence::Verified => 0,
        AudioEvidence::Unknown => 1,
        AudioEvidence::Rejected => 2,
    }
}

fn score(
    result: &LibgenResult,
    title_terms: &[String],
    author_terms: &[String],
    language: &str,
) -> u32 {
    let title = words(&result.title).join(" ");
    let authors = words(&result.authors.join(" ")).join(" ");
    let wanted = title_terms.join(" ");
    let mut score = 0;
    if !wanted.is_empty() {
        if title == wanted {
            score += 1_000;
        } else if title.starts_with(&wanted) {
            score += 500;
        }
        if title_terms.iter().all(|term| title.contains(term.as_str())) {
            score += 200;
        }
        score += 40
            * title_terms
                .iter()
                .filter(|term| title.contains(term.as_str()))
                .count() as u32;
    }
    score += 30
        * author_terms
            .iter()
            .filter(|term| authors.contains(term.as_str()))
            .count() as u32;
    if !language.is_empty() && language_matches(language, result.language.as_deref()) {
        // A tiebreaker, never stronger than a title term: a translation of the
        // right book still beats an unrelated book in the right language.
        score += 100;
    }
    if result.extension.eq_ignore_ascii_case("epub") {
        score += 10;
    }
    if result.year.is_some() {
        score += 2;
    }
    score
}

/// Case-, accent- and punctuation-insensitive words, so `Dune:` and `dune`
/// compare equal and `Pokémon` folds to `pokemon`.
fn words(value: &str) -> Vec<String> {
    let lowered: String = value
        .nfkd()
        .filter(|character| !unicode_normalization::char::is_combining_mark(*character))
        .flat_map(char::to_lowercase)
        .collect();
    let mut out = String::with_capacity(lowered.len());
    let mut space = false;
    for character in lowered.chars() {
        if character.is_alphanumeric() {
            out.push(character);
            space = false;
        } else if !space && !out.is_empty() {
            out.push(' ');
            space = true;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.split_whitespace().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::parse::MediaFilter;

    fn ranked(index: u32, title: &str, authors: &[&str], language: &str) -> LibgenResult {
        LibgenResult {
            md5: format!("md5-{index}"),
            title: title.to_owned(),
            authors: authors.iter().map(|author| (*author).to_owned()).collect(),
            publisher: None,
            year: Some(2021),
            language: Some(language.to_owned()),
            pages: Some(300),
            size_text: "1 MB".to_owned(),
            size_bytes: Some(1_000_000),
            extension: "epub".to_owned(),
            file_id: None,
            cover_url: None,
            source: "libgen.li".to_owned(),
            mirrors: Vec::new(),
            ..LibgenResult::default()
        }
    }

    #[test]
    fn relevance_puts_the_named_book_before_translations_and_collisions() {
        let mut results = vec![
            ranked(
                0,
                "Will Shetterly - Tangled Lands",
                &["Will Shetterly"],
                "English",
            ),
            ranked(1, "Le cycle de Dune 1", &["Frank Herbert"], "French"),
            ranked(
                2,
                "Phra Ajaan Dune Atulo - Gifts He Left Behind",
                &["Atulo"],
                "English",
            ),
            ranked(3, "Dune 1 - Dune", &["Frank Herbert"], "English"),
        ];
        let query = SearchQuery {
            query: "Dune".into(),
            language: "English".into(),
            ..SearchQuery::default()
        };
        rank_results(&mut results, &query);
        assert_eq!(results[0].title, "Dune 1 - Dune");
        assert_eq!(
            results[1].title, "Phra Ajaan Dune Atulo - Gifts He Left Behind",
            "the requested language breaks the title tie"
        );
        assert_eq!(results[2].title, "Le cycle de Dune 1");
        assert_eq!(
            results.last().expect("last").title,
            "Will Shetterly - Tangled Lands"
        );
    }

    #[test]
    fn rank_without_terms_is_stable() {
        let mut results = vec![
            ranked(0, "First", &[], "English"),
            ranked(1, "Second", &[], "English"),
        ];
        rank_results(&mut results, &SearchQuery::default());
        assert_eq!(results[0].title, "First");
        assert_eq!(results[1].title, "Second");
    }

    #[test]
    fn author_terms_lift_the_matching_author() {
        let mut results = vec![
            ranked(0, "Dune", &["Someone Else"], "English"),
            ranked(1, "Dune", &["Frank Herbert"], "English"),
        ];
        let query = SearchQuery {
            title: "Dune".into(),
            author: "Frank Herbert".into(),
            ..SearchQuery::default()
        };
        rank_results(&mut results, &query);
        assert_eq!(results[0].authors, vec!["Frank Herbert"]);
    }

    // --- The audiobook branch's relevance floor -------------------------
    //
    // Moved here from `acquisition::relevance` when ranking folded into the
    // parser with master's Open Library work. They describe the desk's
    // ordering: exact title, then prefix, then loose by word coverage, with
    // audio evidence only separating rows of equal relevance.

    fn row(title: &str, author: &str) -> LibgenResult {
        LibgenResult {
            title: title.to_owned(),
            authors: vec![author.to_owned()],
            ..LibgenResult::default()
        }
    }

    #[test]
    fn an_isbn_page_for_the_french_title_does_not_answer_the_english_one() {
        // Live shape (2026-12-09): Mimic's Orion ISBNs are listed on Libgen's
        // French Pietà edition, so the ISBN batch answers with Pietà files.
        let pieta = row("Pietà", "Cole, Daniel");
        let query = SearchQuery {
            title: "Mimic".into(),
            author: "Daniel Cole".into(),
            ..SearchQuery::default()
        };
        assert!(
            !page_answers_query(std::slice::from_ref(&pieta), &query),
            "the author matches but no row is titled Mimic"
        );
        assert!(
            !page_answers_query(&[], &query),
            "an emptied page never answers"
        );

        let mimic = row("Mimic", "Cole, Daniel");
        assert!(page_answers_query(&[pieta, mimic], &query));

        // The free-text box mixes title and author words across the row.
        let free_text = SearchQuery {
            query: "Mimic Daniel Cole".into(),
            ..SearchQuery::default()
        };
        assert!(page_answers_query(
            &[row("Mimic", "Cole, Daniel")],
            &free_text
        ));
        assert!(!page_answers_query(
            &[row("Pietà", "Cole, Daniel")],
            &free_text
        ));

        // A structured title must land in the title, not merely the author.
        let swapped = row("Daniel Cole: A Life", "Mimic Press");
        assert!(!page_answers_query(&[swapped], &query));
    }

    fn title_query(term: &str) -> SearchQuery {
        SearchQuery {
            title: term.to_owned(),
            ..SearchQuery::default()
        }
    }

    fn titles(results: &[LibgenResult]) -> Vec<&str> {
        results.iter().map(|row| row.title.as_str()).collect()
    }

    #[test]
    fn exact_then_prefix_then_loose_then_unrelated() {
        let mut results = vec![
            row("S&L Podcast - Ready Player One Kick-off", "Podcast"),
            row("Ready Player Two", "Ernest Cline"),
            row("Ready Player One Ernest Cline", "Ernest Cline"),
            row("Ready Player One", "Ernest Cline"),
        ];
        rank_results(&mut results, &title_query("ready player one"));
        // Among loose rows, one that carries the whole phrase beats one that
        // only shares two words.
        assert_eq!(
            titles(&results),
            vec![
                "Ready Player One",
                "Ready Player One Ernest Cline",
                "S&L Podcast - Ready Player One Kick-off",
                "Ready Player Two",
            ]
        );
    }

    #[test]
    fn case_accents_and_punctuation_do_not_hide_an_exact_title() {
        let mut results = vec![
            row("Pokémon: The Novel", "Author"),
            row("Pokemon The Novel And More", "Author"),
            row("POKEMON THE NOVEL", "Author"),
        ];
        rank_results(&mut results, &title_query("pokemon the novel"));
        // Both spellings normalise to the exact title; the longer title is a
        // prefix match and therefore ranks below them.
        assert_eq!(
            titles(&results),
            vec![
                "Pokémon: The Novel",
                "POKEMON THE NOVEL",
                "Pokemon The Novel And More",
            ]
        );
    }

    #[test]
    fn an_author_only_search_ranks_the_author() {
        let mut results = vec![row("A Book", "Alice Feeney"), row("Another", "Alice")];
        let mut author_query = SearchQuery {
            author: "alice feeney".to_owned(),
            ..SearchQuery::default()
        };
        rank_results(&mut results, &author_query);
        assert_eq!(titles(&results), vec!["A Book", "Another"]);

        // The title field, when present, is what the search is about.
        author_query.title = "another".to_owned();
        rank_results(&mut results, &author_query);
        assert_eq!(titles(&results), vec!["Another", "A Book"]);
    }

    #[test]
    fn ties_keep_the_provider_order_and_audio_rows_rank_like_books() {
        let mut results = vec![
            LibgenResult {
                media: MediaKind::Set,
                duration_seconds: Some(9 * 3600),
                ..row("The Whisper Man", "Alex North")
            },
            LibgenResult {
                media: MediaKind::File,
                duration_seconds: Some(9 * 3600),
                ..row("Ready Player One", "Ernest Cline")
            },
            row("Ready Player One", "Ernest Cline"),
        ];
        rank_results(&mut results, &title_query("ready player one"));
        assert_eq!(
            titles(&results),
            vec!["Ready Player One", "Ready Player One", "The Whisper Man"]
        );
        // The two equal titles retain their original relative order.
        assert_eq!(results[0].media, MediaKind::File);
        assert_eq!(results[1].media, MediaKind::Book);
    }

    #[test]
    fn an_unmeasured_audio_row_ranks_below_a_measured_one_of_the_same_title() {
        let mut results = vec![
            LibgenResult {
                media: MediaKind::File,
                ..row("Ready Player One", "Ernest Cline")
            },
            LibgenResult {
                media: MediaKind::File,
                duration_seconds: Some(9 * 3600),
                ..row("Ready Player One", "Ernest Cline")
            },
        ];
        rank_results(&mut results, &title_query("ready player one"));
        assert_eq!(results[0].duration_seconds, Some(9 * 3600));
        // Still shown: no size is not proof of a song.
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn an_empty_search_leaves_the_page_alone() {
        let mut results = vec![row("B", "Author"), row("A", "Author")];
        rank_results(&mut results, &SearchQuery::default());
        assert_eq!(titles(&results), vec!["B", "A"]);
    }

    #[test]
    fn a_real_audiobook_stays_above_an_unrelated_text_row_in_a_both_search() {
        // The merge appends the audio page after the text page, so without the
        // desk's own ranking the audiobook always trails. An exact audiobook
        // with a measured size must lead; an unrelated text row follows.
        let mut results = vec![
            row("Dune and Philosophy", "Kevin S. Decker"),
            row("Will Shetterly - Tangled Lands", "Will Shetterly"),
            LibgenResult {
                media: MediaKind::Torrent,
                infohash: Some("061850ead3eb6f1c5c6d8420211b4bbf2d4ee3e2".to_owned()),
                size_bytes: Some(1_202_590_844),
                extension: "m4b".to_owned(),
                ..row("Dune", "Frank Herbert")
            },
        ];
        let query = SearchQuery {
            title: "Dune".into(),
            author: "Frank Herbert".into(),
            media: MediaFilter::Both,
            ..SearchQuery::default()
        };
        rank_results(&mut results, &query);
        assert_eq!(results[0].title, "Dune");
        assert_eq!(results[0].media, MediaKind::Torrent);
        assert_eq!(
            results.last().map(|result| result.title.as_str()),
            Some("Will Shetterly - Tangled Lands")
        );
    }

    #[test]
    fn a_rejected_audio_row_ranks_last_but_a_books_search_hides_it() {
        let mut results = vec![
            LibgenResult {
                media: MediaKind::File,
                duration_seconds: Some(3 * 60),
                ..row("Dune", "Frank Herbert")
            },
            row("Dune", "Frank Herbert"),
        ];
        rank_results(&mut results, &title_query("Dune"));
        // Equal titles: the known-too-short track sinks below the book, and
        // the ranking never hides it.
        assert_eq!(results[0].media, MediaKind::Book);
        assert_eq!(results.len(), 2);

        // A books-only search is what keeps the text desk from drowning: the
        // audio row is removed by the media filter, not left to ranking.
        let books = SearchQuery {
            title: "Dune".into(),
            media: MediaFilter::Books,
            ..SearchQuery::default()
        };
        let audio = results
            .iter()
            .find(|result| result.media != MediaKind::Book)
            .expect("the audio row is still on the page");
        let book = results
            .iter()
            .find(|result| result.media == MediaKind::Book)
            .expect("the book row");
        assert!(!books.matches_filters(audio));
        assert!(books.matches_filters(book));
    }
}
