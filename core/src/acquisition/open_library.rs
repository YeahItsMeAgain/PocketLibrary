//! Open Library as the relevance index for the acquisition desk.
//!
//! LG+ has no relevance ranking. A title search returns every row that
//! contains the words in the database's own order, so `Dune` opens on French
//! and Italian translations and on unrelated books that happen to contain the
//! word. Open Library's search *is* ranked, and every work record carries the
//! ISBNs of its editions.
//!
//! The desk therefore asks Open Library for the work first, then asks one
//! Libgen mirror for the files of those ISBNs in a single `req` (`|` is OR
//! inside `columns[]=i`; see [`super::parse::search_url`]). This module owns
//! only the lookup; the provider owns the merge, the fallback and the page
//! filters.

use std::time::Duration;

use wreq_util::Emulation;

use super::parse::normalize_isbn;
use crate::error::{Error, Result};

/// The public search API.
pub const OPEN_LIBRARY_URL: &str = "https://openlibrary.org";

/// How many ISBNs one Libgen request may carry.
///
/// Probes on 2026-11-29: 50 ISBNs answered in about a second, 64 still
/// answered, 70 timed out and 100 returned zero. Fifty is the conservative
/// cap that kept every probe under the request timeout.
pub const MAX_INDEX_ISBNS: usize = 50;

/// Only the fields this lookup reads. Asking for fewer fields keeps the
/// response small for works with a thousand editions.
const SEARCH_FIELDS: &str = "key,title,author_name,first_publish_year,isbn";

/// A small client for Open Library's search endpoint.
pub struct OpenLibraryIndex {
    client: wreq::Client,
    base: String,
}

impl OpenLibraryIndex {
    pub fn new() -> Result<Self> {
        Self::with_base(OPEN_LIBRARY_URL)
    }

    /// Build against another base. Used by tests, which point this at a local
    /// fake server.
    pub fn with_base(base: impl Into<String>) -> Result<Self> {
        let client = wreq::Client::builder()
            .emulation(Emulation::Chrome136)
            .connect_timeout(Duration::from_secs(3))
            // The index is optional. A slow answer is worse than a fallback to
            // the mirror's own text search, so this is shorter than the
            // Libgen timeout on purpose.
            .timeout(Duration::from_secs(5))
            .redirect(wreq::redirect::Policy::limited(3))
            .build()
            .map_err(|error| {
                eprintln!("pocketlibrary error (open_library_client): {error}");
                Error::Offline
            })?;
        Ok(Self {
            client,
            base: base.into().trim_end_matches('/').to_owned(),
        })
    }

    /// Find the edition ISBNs of the work the user named.
    ///
    /// `title`/`author` are the advanced fields; `text` is the basic
    /// title-or-author box. A failure is an empty list, never an error: the
    /// desk must still be able to fall back to the mirror's own search.
    pub async fn isbns(&self, title: &str, author: &str, text: &str) -> Vec<String> {
        let Some(url) = self.search_url(title, author, text) else {
            return Vec::new();
        };
        let wanted = if title.trim().is_empty() {
            text.trim()
        } else {
            title.trim()
        };
        let Ok(response) = self
            .client
            .get(url)
            .header(wreq::header::ACCEPT, "application/json")
            .send()
            .await
        else {
            return Vec::new();
        };
        if !response.status().is_success() {
            return Vec::new();
        }
        let Ok(bytes) = response.bytes().await else {
            return Vec::new();
        };
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            return Vec::new();
        };
        select_isbns(&value, wanted)
    }

    fn search_url(&self, title: &str, author: &str, text: &str) -> Option<String> {
        let title = title.trim();
        let author = author.trim();
        let text = text.trim();
        if title.is_empty() && text.is_empty() {
            return None;
        }
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        if !title.is_empty() {
            params.append_pair("title", title);
            if !author.is_empty() {
                params.append_pair("author", author);
            }
        } else {
            params.append_pair("q", text);
        }
        params
            .append_pair("fields", SEARCH_FIELDS)
            .append_pair("limit", "5");
        Some(format!("{}/search.json?{}", self.base, params.finish()))
    }
}

/// Pick the ISBNs from the first work whose title matches what the user
/// typed. Open Library ranks well, but a title search can still put a
/// sequel or an adaptation first; an exact folded title match is the honest
/// guard. When nothing matches the text (a query with extra words, or an
/// author-led search) the provider's own order decides.
fn select_isbns(value: &serde_json::Value, title: &str) -> Vec<String> {
    let Some(docs) = value.get("docs").and_then(|docs| docs.as_array()) else {
        return Vec::new();
    };
    let wanted = fold(title);
    let doc = docs
        .iter()
        .find(|doc| !wanted.is_empty() && fold(doc_title(doc)) == wanted)
        .or_else(|| docs.iter().find(|doc| !doc_isbns(doc).is_empty()));
    let Some(doc) = doc else {
        return Vec::new();
    };
    finish_isbns(doc_isbns(doc))
}

fn doc_title(doc: &serde_json::Value) -> &str {
    doc.get("title")
        .and_then(|value| value.as_str())
        .unwrap_or("")
}

fn doc_isbns(doc: &serde_json::Value) -> Vec<String> {
    doc.get("isbn")
        .and_then(|value| value.as_array())
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str())
                .map(normalize_isbn)
                .filter(|isbn| !isbn.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Dedupe, keep the provider's order and cap the batch.
fn finish_isbns(isbns: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut unique = Vec::with_capacity(isbns.len().min(MAX_INDEX_ISBNS));
    for isbn in isbns {
        if seen.insert(isbn.clone()) {
            unique.push(isbn);
            if unique.len() == MAX_INDEX_ISBNS {
                break;
            }
        }
    }
    unique
}

/// Case-fold, strip punctuation and collapse whitespace for title matching.
fn fold(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUNE_SEARCH: &str = r#"{
      "docs": [
        {"key": "/works/OL893461W", "title": "Dune Messiah", "isbn": ["9780593099323"]},
        {"key": "/works/OL893414W", "title": "Dune", "isbn": ["978-0-441-17271-9", "2266320548", "9780441172719"]}
      ]
    }"#;

    #[test]
    fn an_exact_title_match_is_preferred_over_a_ranked_sequel() {
        let value: serde_json::Value = serde_json::from_str(DUNE_SEARCH).expect("json");
        let isbns = select_isbns(&value, "Dune");
        assert_eq!(
            isbns,
            vec!["9780441172719".to_owned(), "2266320548".to_owned()],
            "hyphens are stripped and the duplicate folded away"
        );
    }

    #[test]
    fn a_bare_query_uses_the_provider_order() {
        let value: serde_json::Value = serde_json::from_str(DUNE_SEARCH).expect("json");
        assert_eq!(
            select_isbns(&value, ""),
            vec!["9780593099323".to_owned()],
            "the first work with an ISBN wins"
        );
    }

    #[test]
    fn the_batch_stops_at_the_cap() {
        let many: Vec<String> = (0..80).map(|index| format!("9780000{index:05}")).collect();
        let value = serde_json::json!({
            "docs": [{"title": "Dune", "isbn": many}]
        });
        let isbns = select_isbns(&value, "Dune");
        assert_eq!(isbns.len(), MAX_INDEX_ISBNS);
        assert_eq!(isbns[0], "978000000000");
        assert_eq!(isbns[MAX_INDEX_ISBNS - 1], "978000000049");
    }

    #[test]
    fn a_malformed_or_empty_response_is_empty() {
        assert!(select_isbns(&serde_json::json!({}), "Dune").is_empty());
        assert!(select_isbns(&serde_json::json!({"docs": []}), "Dune").is_empty());
        assert!(select_isbns(&serde_json::json!({"docs": [{"title": "Dune"}]}), "Dune").is_empty());
    }

    #[test]
    fn the_url_uses_the_field_search_or_the_basic_box() {
        let index = OpenLibraryIndex::with_base("https://example.test").expect("index");
        let field = index
            .search_url("Dune", "Frank Herbert", "")
            .expect("field url");
        assert!(field.starts_with("https://example.test/search.json?"));
        assert!(field.contains("title=Dune"));
        assert!(field.contains("author=Frank+Herbert"));
        assert!(field.contains("fields=key%2Ctitle"));
        let basic = index.search_url("", "", "Dune").expect("basic url");
        assert!(basic.contains("q=Dune"));
        assert!(!basic.contains("title="));
        assert!(index.search_url("  ", "", "  ").is_none());
    }
}
