//! Word lookup for the Reader's Define action (ADR 0015).
//!
//! The bundled dictionary is a trimmed SQLite built by
//! `scripts/build-dictionary-db.py`: English descriptions from Simple
//! English Wiktionary and Open English WordNet, stored in the app-private
//! copy of the asset so online hits can be cached in the same file. A
//! lookup tries, in order: the online-hit cache, the bundled entries
//! (exact word, irregular-form table, then simple suffix rules), and only
//! then the network — sending the word alone, never the book's sentence.
//! The wire shape is [`DefineOutcome`]; the UI renders it as-is and never
//! invents a definition the sources did not provide.

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DictionaryError {
    #[error("dictionary database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("dictionary unavailable: {0}")]
    Unavailable(String),
    #[error("online dictionary lookup failed: {0}")]
    Online(String),
}

pub type DictionaryResult<T> = Result<T, DictionaryError>;

/// One sense of a word, in the language of the book.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefineSense {
    pub part_of_speech: String,
    pub gloss: String,
    pub example: Option<String>,
}

/// Where a definition came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DefineSource {
    /// The bundled offline dictionary.
    Offline,
    /// A keyless online dictionary API, fetched for this word.
    Online,
    /// No definition was found anywhere.
    None,
}

/// Why a lookup found nothing. `offline` means the bundled dictionary
/// missed and the device could not reach the online fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefineMissReason {
    NotFound,
    Offline,
    Unavailable,
}

/// The result of looking one word up. `found` is false exactly when
/// `reason` is set; the UI shows the matching wording per reason.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefineOutcome {
    /// The normalised word that was asked for.
    pub word: String,
    pub found: bool,
    /// The lemma the senses belong to (`ran` → `run`).
    pub headword: Option<String>,
    /// The plain-language description, when a bundled source has one.
    pub simple: Option<String>,
    pub ipa: Option<String>,
    pub senses: Vec<DefineSense>,
    pub source: DefineSource,
    /// True when this answer came back from the local online-hit cache
    /// rather than a fresh network fetch.
    pub cached: bool,
    pub reason: Option<DefineMissReason>,
}

impl DefineOutcome {
    fn miss(word: String, reason: DefineMissReason) -> Self {
        Self {
            word,
            found: false,
            headword: None,
            simple: None,
            ipa: None,
            senses: Vec::new(),
            source: DefineSource::None,
            cached: false,
            reason: Some(reason),
        }
    }
}

/// Normalise a selection for lookup: trim surrounding punctuation and
/// whitespace, collapse inner whitespace, lowercase. Inner apostrophes and
/// hyphens (don't, well-known) survive.
pub fn normalise_word(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(|c: char| !c.is_alphanumeric());
    trimmed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Simple de-inflection candidates, most likely lemma first. These only
/// *candidate* anything: a candidate counts only when the dictionary
/// actually has senses for it.
fn suffix_candidates(word: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let push = |candidate: String, out: &mut Vec<String>| {
        if !candidate.is_empty() && candidate != word && !out.contains(&candidate) {
            out.push(candidate);
        }
    };
    if let Some(stem) = word.strip_suffix("ies") {
        push(format!("{stem}y"), &mut out);
    }
    if let Some(stem) = word.strip_suffix("es") {
        push(stem.to_owned(), &mut out);
    }
    if let Some(stem) = word.strip_suffix('s')
        && !word.ends_with("ss")
    {
        push(stem.to_owned(), &mut out);
    }
    for suffix in ["ing", "ed", "er", "est"] {
        if let Some(stem) = word.strip_suffix(suffix) {
            if stem.is_empty() {
                continue;
            }
            push(stem.to_owned(), &mut out);
            push(format!("{stem}e"), &mut out);
            // Undoubled stem: running -> run, stopped -> stop, bigger -> big.
            let chars: Vec<char> = stem.chars().collect();
            if chars.len() >= 2
                && chars[chars.len() - 1] == chars[chars.len() - 2]
                && !matches!(chars[chars.len() - 1], 'a' | 'e' | 'i' | 'o' | 'u')
            {
                let cut: String = chars[..chars.len() - 1].iter().collect();
                push(cut, &mut out);
            }
            // happier -> happy (the -ier- stem ends in i).
            if (suffix == "er" || suffix == "est") && stem.ends_with('i') {
                push(format!("{}y", &stem[..stem.len() - 1]), &mut out);
            }
        }
    }
    if let Some(stem) = word.strip_suffix("ly") {
        push(stem.to_owned(), &mut out);
    }
    out
}

fn simple_pos(raw: &str) -> String {
    match raw {
        "adj" | "a" => "adjective".to_owned(),
        "adv" | "r" => "adverb".to_owned(),
        "n" => "noun".to_owned(),
        "v" => "verb".to_owned(),
        other => other.to_owned(),
    }
}

/// The bundled dictionary plus its online-hit cache, in one SQLite file.
pub struct Dictionary {
    conn: Connection,
}

impl Dictionary {
    /// Open the writable app-private copy of the bundled dictionary. The
    /// cache table ships empty in the bundle; creating it if absent keeps
    /// a trimmed fixture DB (tests) working too.
    pub fn open(path: &Path) -> DictionaryResult<Self> {
        let conn = Connection::open(path)
            .map_err(|error| DictionaryError::Unavailable(error.to_string()))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS online_cache (
                 word TEXT PRIMARY KEY, outcome_json TEXT NOT NULL,
                 fetched_at INTEGER NOT NULL
             ) WITHOUT ROWID;",
        )?;
        Ok(Self { conn })
    }

    fn cached(&self, word: &str) -> Option<DefineOutcome> {
        let json = self
            .conn
            .query_row(
                "SELECT outcome_json FROM online_cache WHERE word = ?1",
                [word],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()?;
        let mut outcome = serde_json::from_str::<DefineOutcome>(json.as_str()).ok()?;
        if outcome.word != word || !outcome.found {
            return None;
        }
        outcome.cached = true;
        Some(outcome)
    }

    fn simple_senses(&self, word: &str) -> Vec<DefineSense> {
        let Ok(mut stmt) = self
            .conn
            .prepare("SELECT pos, gloss, example FROM simple_entry WHERE word = ?1 ORDER BY rowid")
        else {
            return Vec::new();
        };
        let rows = stmt.query_map([word], |row| {
            Ok(DefineSense {
                part_of_speech: simple_pos(&row.get::<_, String>(0)?),
                gloss: row.get(1)?,
                example: row.get(2)?,
            })
        });
        let Ok(rows) = rows else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    fn lemma_senses(&self, lemma: &str) -> Vec<DefineSense> {
        let lemma_id: Option<i64> = self
            .conn
            .query_row("SELECT id FROM lemma WHERE word = ?1", [lemma], |row| {
                row.get(0)
            })
            .optional()
            .ok()
            .flatten();
        let Some(lemma_id) = lemma_id else {
            return Vec::new();
        };
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT s.pos, s.gloss, s.example
             FROM lemma_link l JOIN synset s ON s.id = l.synset_id
             WHERE l.lemma_id = ?1 ORDER BY l.ord",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([lemma_id], |row| {
            Ok(DefineSense {
                part_of_speech: row.get(0)?,
                gloss: row.get(1)?,
                example: row.get(2)?,
            })
        });
        let Ok(rows) = rows else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }

    /// The cached online answer or the bundled offline answer for `raw`,
    /// or `None` when neither knows the word (the caller then goes
    /// online). A cache row wins over the bundle: it is the fuller entry.
    pub fn cached_or_offline(&self, raw: &str) -> Option<DefineOutcome> {
        let word = normalise_word(raw);
        if word.is_empty() {
            return None;
        }
        if let Some(hit) = self.cached(&word) {
            return Some(hit);
        }

        let mut candidates: Vec<String> = vec![word.clone()];
        if let Ok(Some(lemma)) = self
            .conn
            .query_row("SELECT lemma FROM form WHERE form = ?1", [&word], |row| {
                row.get::<_, String>(0)
            })
            .optional()
        {
            candidates.push(lemma);
        }
        candidates.extend(suffix_candidates(&word));

        let word_simple = self.simple_senses(&word);
        // A Simple-only hit is held as a fallback while later candidates
        // (the irregular-form lemma, suffix stems) are tried for real
        // WordNet senses: "ran" has its own Simple entry, but the senses
        // the reader wants are run's.
        let mut simple_fallback: Option<DefineOutcome> = None;
        for candidate in candidates {
            if candidate.is_empty() {
                continue;
            }
            let senses = self.lemma_senses(&candidate);
            let candidate_simple = if candidate == word {
                word_simple.clone()
            } else {
                self.simple_senses(&candidate)
            };
            if !senses.is_empty() {
                let simple = word_simple
                    .first()
                    .or(candidate_simple.first())
                    .map(|sense| sense.gloss.clone());
                return Some(DefineOutcome {
                    word: word.clone(),
                    found: true,
                    headword: Some(candidate),
                    simple,
                    ipa: None,
                    senses,
                    source: DefineSource::Offline,
                    cached: false,
                    reason: None,
                });
            }
            if simple_fallback.is_none() && !candidate_simple.is_empty() {
                // The senses themselves would come from the Simple rows,
                // so the plain description stays unset: it would just
                // repeat the first sense.
                simple_fallback = Some(DefineOutcome {
                    word: word.clone(),
                    found: true,
                    headword: Some(candidate),
                    simple: None,
                    ipa: None,
                    senses: candidate_simple,
                    source: DefineSource::Offline,
                    cached: false,
                    reason: None,
                });
            }
        }
        simple_fallback
    }

    /// Remember an online answer under its normalised word.
    pub fn store_online(&self, word: &str, outcome: &DefineOutcome) -> DictionaryResult<()> {
        let json = serde_json::to_string(outcome)
            .map_err(|error| DictionaryError::Unavailable(error.to_string()))?;
        let fetched_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        self.conn.execute(
            "INSERT OR REPLACE INTO online_cache (word, outcome_json, fetched_at)
             VALUES (?1, ?2, ?3)",
            rusqlite::params![word, json, fetched_at],
        )?;
        Ok(())
    }
}

/// Look a word up in the dictionary at `db_path`: cache, bundle, then —
/// only on a miss — the online dictionary APIs. Network failure after a
/// miss is reported in the outcome (`reason: offline`), not as an error;
/// only an unusable database is an error.
pub async fn define_word(db_path: &Path, raw: &str) -> DictionaryResult<DefineOutcome> {
    let dictionary = Dictionary::open(db_path)?;
    let word = normalise_word(raw);
    if word.is_empty() {
        return Ok(DefineOutcome::miss(word, DefineMissReason::NotFound));
    }
    if let Some(hit) = dictionary.cached_or_offline(&word) {
        return Ok(hit);
    }
    match fetch_online(&word).await {
        Ok(Some(outcome)) => {
            dictionary.store_online(&word, &outcome)?;
            Ok(outcome)
        }
        Ok(None) => Ok(DefineOutcome::miss(word, DefineMissReason::NotFound)),
        Err(_) => Ok(DefineOutcome::miss(word, DefineMissReason::Offline)),
    }
}

const ONLINE_HOSTS: [&str; 2] = [
    "https://api.dictionaryapi.dev/api/v2/entries/en/",
    "https://api.opendictionary.dev/api/v2/entries/en/",
];
const MAX_ONLINE_SENSES: usize = 40;

async fn fetch_online(word: &str) -> DictionaryResult<Option<DefineOutcome>> {
    let client = wreq::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(15))
        .redirect(wreq::redirect::Policy::limited(5))
        .build()
        .map_err(|error| DictionaryError::Online(error.to_string()))?;
    let user_agent = format!(
        "PocketLibrary/{} (+https://github.com/YeahItsMeAgain/PocketLibrary)",
        env!("CARGO_PKG_VERSION")
    );
    let encoded = word.replace(' ', "%20");
    let mut last_error = String::from("no online dictionary host answered");
    for base in ONLINE_HOSTS {
        let response = client
            .get(format!("{base}{encoded}"))
            .header(wreq::header::USER_AGENT, &user_agent)
            .header(wreq::header::ACCEPT, "application/json")
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(error) => {
                last_error = error.to_string();
                continue;
            }
        };
        if response.status() == wreq::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            last_error = format!("online dictionary answered {}", response.status());
            continue;
        }
        let bytes = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(error) => {
                last_error = error.to_string();
                continue;
            }
        };
        if let Some(outcome) = parse_online_entries(&bytes, word) {
            return Ok(Some(outcome));
        }
        last_error = "online dictionary answer could not be parsed".to_owned();
    }
    Err(DictionaryError::Online(last_error))
}

/// Parse a Dictionary API v2 response (the shape both hosts serve) into an
/// outcome. Unknown JSON is a miss, never a guess.
fn parse_online_entries(bytes: &[u8], requested: &str) -> Option<DefineOutcome> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let entry = value.as_array()?.first()?;
    let headword = entry
        .get("word")
        .and_then(serde_json::Value::as_str)
        .map(normalise_word)
        .filter(|w| !w.is_empty())
        .unwrap_or_else(|| requested.to_owned());
    let ipa = entry
        .get("phonetic")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            entry
                .get("phonetics")?
                .as_array()?
                .iter()
                .find_map(|p| p.get("text").and_then(serde_json::Value::as_str))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });
    let mut senses = Vec::new();
    for meaning in entry.get("meanings")?.as_array()? {
        let pos = meaning
            .get("partOfSpeech")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let definitions = meaning
            .get("definitions")
            .and_then(serde_json::Value::as_array)?;
        for definition in definitions {
            if senses.len() >= MAX_ONLINE_SENSES {
                break;
            }
            let gloss = definition
                .get("definition")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim()
                .to_owned();
            if gloss.is_empty() {
                continue;
            }
            let example = definition
                .get("example")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            senses.push(DefineSense {
                part_of_speech: pos.clone(),
                gloss,
                example,
            });
        }
        if senses.len() >= MAX_ONLINE_SENSES {
            break;
        }
    }
    if senses.is_empty() {
        return None;
    }
    Some(DefineOutcome {
        word: requested.to_owned(),
        found: true,
        headword: Some(headword),
        simple: None,
        ipa,
        senses,
        source: DefineSource::Online,
        cached: false,
        reason: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_dictionary() -> (tempfile::TempDir, Dictionary) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("dictionary.sqlite");
        let conn = Connection::open(&path).expect("fixture db");
        conn.execute_batch(
            "CREATE TABLE lemma (id INTEGER PRIMARY KEY, word TEXT NOT NULL UNIQUE);
             CREATE TABLE synset (id INTEGER PRIMARY KEY, pos TEXT NOT NULL,
                                  gloss TEXT NOT NULL, example TEXT);
             CREATE TABLE lemma_link (lemma_id INTEGER NOT NULL, synset_id INTEGER NOT NULL,
                                      ord INTEGER NOT NULL, PRIMARY KEY (lemma_id, ord)) WITHOUT ROWID;
             CREATE TABLE simple_entry (word TEXT NOT NULL, pos TEXT NOT NULL,
                                        gloss TEXT NOT NULL, example TEXT);
             CREATE TABLE form (form TEXT PRIMARY KEY, lemma TEXT NOT NULL) WITHOUT ROWID;",
        )
        .expect("fixture schema");
        for (id, word) in [(0, "run"), (1, "child"), (2, "cat"), (3, "serendipity")] {
            conn.execute(
                "INSERT INTO lemma VALUES (?1, ?2)",
                rusqlite::params![id, word],
            )
            .expect("lemma");
        }
        for (id, pos, gloss, example) in [
            (0, "noun", "a race run on foot", None::<&str>),
            (
                1,
                "verb",
                "move at a speed faster than a walk",
                Some("she runs every morning"),
            ),
            (2, "noun", "a young human being", None::<&str>),
            (
                3,
                "noun",
                "a small domesticated carnivorous mammal",
                Some("the cat slept"),
            ),
            (
                4,
                "noun",
                "good luck in making unexpected and fortunate discoveries",
                None::<&str>,
            ),
        ] {
            conn.execute(
                "INSERT INTO synset VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, pos, gloss, example],
            )
            .expect("synset");
        }
        for (lemma_id, synset_id, ord) in [(0, 0, 0), (0, 1, 1), (1, 2, 0), (2, 3, 0), (3, 4, 0)] {
            conn.execute(
                "INSERT INTO lemma_link VALUES (?1, ?2, ?3)",
                rusqlite::params![lemma_id, synset_id, ord],
            )
            .expect("link");
        }
        for (word, pos, gloss, example) in [
            (
                "serendipity",
                "noun",
                "It means finding valuable things by chance.",
                None::<&str>,
            ),
            (
                "petrichor",
                "noun",
                "Petrichor is the smell after rain on dry ground.",
                None::<&str>,
            ),
            ("ran", "verb", "The simple past of run.", None::<&str>),
            (
                "children",
                "noun",
                "The plural form of child.",
                None::<&str>,
            ),
        ] {
            conn.execute(
                "INSERT INTO simple_entry VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![word, pos, gloss, example],
            )
            .expect("simple");
        }
        for (form, lemma) in [("ran", "run"), ("children", "child")] {
            conn.execute(
                "INSERT INTO form VALUES (?1, ?2)",
                rusqlite::params![form, lemma],
            )
            .expect("form");
        }
        drop(conn);
        let dictionary = Dictionary::open(&path).expect("open fixture");
        (dir, dictionary)
    }

    #[test]
    fn normalise_strips_punctuation_and_case() {
        assert_eq!(normalise_word("  “Serendipity!” "), "serendipity");
        assert_eq!(normalise_word("DON'T"), "don't");
        assert_eq!(normalise_word("   "), "");
    }

    #[test]
    fn exact_word_returns_simple_description_and_senses() {
        let (_dir, dictionary) = fixture_dictionary();
        let outcome = dictionary.cached_or_offline("Serendipity!").expect("hit");
        assert!(outcome.found);
        assert_eq!(outcome.headword.as_deref(), Some("serendipity"));
        assert_eq!(
            outcome.simple.as_deref(),
            Some("It means finding valuable things by chance.")
        );
        assert_eq!(outcome.senses.len(), 1);
        assert_eq!(
            outcome.senses[0].gloss,
            "good luck in making unexpected and fortunate discoveries"
        );
        assert_eq!(outcome.source, DefineSource::Offline);
    }

    #[test]
    fn irregular_form_resolves_to_lemma() {
        let (_dir, dictionary) = fixture_dictionary();
        let outcome = dictionary.cached_or_offline("ran").expect("hit");
        assert_eq!(outcome.headword.as_deref(), Some("run"));
        assert_eq!(outcome.simple.as_deref(), Some("The simple past of run."));
        assert_eq!(outcome.senses.len(), 2);
        assert_eq!(outcome.senses[1].part_of_speech, "verb");
    }

    #[test]
    fn simple_only_word_uses_simple_senses_without_repeating() {
        let (_dir, dictionary) = fixture_dictionary();
        let outcome = dictionary.cached_or_offline("petrichor").expect("hit");
        assert_eq!(outcome.headword.as_deref(), Some("petrichor"));
        assert_eq!(outcome.simple, None);
        assert_eq!(outcome.senses.len(), 1);
        assert!(outcome.senses[0].gloss.contains("after rain"));
    }

    #[test]
    fn suffix_rule_resolves_regular_inflection() {
        let (_dir, dictionary) = fixture_dictionary();
        let outcome = dictionary.cached_or_offline("cats").expect("hit");
        assert_eq!(outcome.headword.as_deref(), Some("cat"));
    }

    #[test]
    fn unknown_word_misses_offline() {
        let (_dir, dictionary) = fixture_dictionary();
        assert!(dictionary.cached_or_offline("zzqxw").is_none());
    }

    #[test]
    fn online_hit_is_cached_and_served_without_the_bundle() {
        let (_dir, dictionary) = fixture_dictionary();
        let online = DefineOutcome {
            word: "zzqxw".to_owned(),
            found: true,
            headword: Some("zzqxw".to_owned()),
            simple: None,
            ipa: Some("/zɒks/".to_owned()),
            senses: vec![DefineSense {
                part_of_speech: "noun".to_owned(),
                gloss: "a made-up test word".to_owned(),
                example: None,
            }],
            source: DefineSource::Online,
            cached: false,
            reason: None,
        };
        dictionary.store_online("zzqxw", &online).expect("store");
        let hit = dictionary.cached_or_offline("zzqxw").expect("cache hit");
        assert!(hit.cached);
        assert_eq!(hit.source, DefineSource::Online);
        assert_eq!(hit.ipa.as_deref(), Some("/zɒks/"));
    }

    #[test]
    fn parses_dictionary_api_response() {
        // Captured shape from api.dictionaryapi.dev for "petrichor"
        // (trimmed to the first entry's fields the parser reads).
        let body = r#"[{"word":"petrichor","phonetic":"/ˈpɛtɹɪkɚ/",
            "phonetics":[{"text":"/ˈpɛtɹɪkɚ/","audio":""}],
            "meanings":[{"partOfSpeech":"noun","definitions":[
              {"definition":"The distinctive scent, caused by geosmin, which accompanies the first rain after a long, warm, dry spell.","synonyms":[],"antonyms":[]},
              {"definition":"The yellow organic oil that yields this scent.","example":"the petrichor after the storm","synonyms":[],"antonyms":[]}]}]}]"#
            .as_bytes();
        let outcome = parse_online_entries(body, "petrichor").expect("parsed");
        assert_eq!(outcome.headword.as_deref(), Some("petrichor"));
        assert_eq!(outcome.ipa.as_deref(), Some("/ˈpɛtɹɪkɚ/"));
        assert_eq!(outcome.senses.len(), 2);
        assert_eq!(outcome.senses[0].part_of_speech, "noun");
        assert!(outcome.senses[0].gloss.starts_with("The distinctive scent"));
        assert_eq!(
            outcome.senses[1].example.as_deref(),
            Some("the petrichor after the storm")
        );
        assert_eq!(outcome.source, DefineSource::Online);
    }

    #[test]
    fn unparseable_online_answer_is_a_miss() {
        assert!(parse_online_entries(b"not json", "petrichor").is_none());
        assert!(parse_online_entries(br#"[{"word":"x","meanings":[]}]"#, "x").is_none());
    }
}
