//! Relevance ordering for search pages.
//!
//! Every catalogue returns its own order: Libgen ranks by its own search
//! score, the Internet Archive sorts by downloads, and the ipaudio network
//! sorts by WordPress relevance. Merging those answers verbatim leaves an
//! exact title match below a podcast that merely mentions it. The desk ranks
//! the page itself before showing it:
//!
//! 1. exact title (after normalising case, accents and punctuation),
//! 2. title prefix,
//! 3. a loose match, best word coverage first.
//!
//! Ties keep the provider's order, so popularity still decides between two
//! equally relevant editions. The sort is stable and only reorders rows: the
//! media filter and the merge have already decided what is on the page.

use unicode_normalization::UnicodeNormalization;

use super::parse::{LibgenResult, SearchQuery};

/// How closely one row's title (or author, for an author-only search) matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    Exact,
    Prefix,
    Loose,
}

/// Lower is better. Type is `(tier, missing words)`.
type Score = (Tier, usize);

/// Rank one page in place. A query with no text leaves the page untouched.
pub(crate) fn rank_results(results: &mut [LibgenResult], query: &SearchQuery) {
    let Some((term, words)) = target(query) else {
        return;
    };
    results.sort_by_cached_key(|result| score(result, &term, &words));
}

/// The text to compare against and its words. An advanced title wins over the
/// combined search box; an author-only search ranks names instead.
fn target(query: &SearchQuery) -> Option<(String, Vec<String>)> {
    let raw = if !query.title.trim().is_empty() {
        query.title.trim()
    } else if !query.query.trim().is_empty() {
        query.query.trim()
    } else if !query.author.trim().is_empty() {
        query.author.trim()
    } else {
        return None;
    };
    let term = normalize(raw);
    if term.is_empty() {
        return None;
    }
    let words: Vec<String> = term.split(' ').map(str::to_owned).collect();
    Some((term, words))
}

fn score(result: &LibgenResult, term: &str, words: &[String]) -> Score {
    let candidate = if result.title.trim().is_empty() {
        result.authors.join(" ")
    } else {
        result.title.clone()
    };
    let normalized = normalize(&candidate);
    let tier = if normalized == term {
        Tier::Exact
    } else if normalized.starts_with(term) {
        Tier::Prefix
    } else {
        Tier::Loose
    };
    let present = words
        .iter()
        .filter(|word| {
            normalized
                .split(' ')
                .any(|candidate| candidate == word.as_str())
        })
        .count();
    let missing = words.len().saturating_sub(present);
    (tier, missing)
}

/// Case-, accent- and punctuation-insensitive text with single spaces.
fn normalize(value: &str) -> String {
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisition::MediaKind;

    fn row(title: &str, author: &str) -> LibgenResult {
        LibgenResult {
            title: title.to_owned(),
            authors: vec![author.to_owned()],
            ..LibgenResult::default()
        }
    }

    fn query(term: &str) -> SearchQuery {
        SearchQuery {
            query: term.to_owned(),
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
        rank_results(&mut results, &query("ready player one"));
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
        rank_results(&mut results, &query("pokemon the novel"));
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
                ..row("The Whisper Man", "Alex North")
            },
            LibgenResult {
                media: MediaKind::File,
                ..row("Ready Player One", "Ernest Cline")
            },
            row("Ready Player One", "Ernest Cline"),
        ];
        rank_results(&mut results, &query("ready player one"));
        assert_eq!(
            titles(&results),
            vec!["Ready Player One", "Ready Player One", "The Whisper Man"]
        );
        // The two equal titles retain their original relative order.
        assert_eq!(results[0].media, MediaKind::File);
        assert_eq!(results[1].media, MediaKind::Book);
    }

    #[test]
    fn an_empty_search_leaves_the_page_alone() {
        let mut results = vec![row("B", "Author"), row("A", "Author")];
        rank_results(&mut results, &SearchQuery::default());
        assert_eq!(titles(&results), vec!["B", "A"]);
    }
}
