//! Integration check against the real generated dictionary bundle.
//! Ignored by default: it needs the 26 MB DB from
//! `scripts/build-dictionary-db.py`. Run with:
//!   POCKETLIBRARY_DICTIONARY_DB=.scratch/word-lookup/bundle/dictionary.sqlite \
//!     cargo test --manifest-path core/Cargo.toml --test dictionary_bundle -- --ignored

use std::path::Path;

use pocketlibrary_core::Dictionary;

#[test]
#[ignore = "needs POCKETLIBRARY_DICTIONARY_DB pointing at the generated bundle"]
fn bundled_dictionary_answers_sample_words() {
    let path = std::env::var("POCKETLIBRARY_DICTIONARY_DB").expect("bundle path env");
    let dictionary = Dictionary::open(Path::new(&path)).expect("open bundle");

    let serendipity = dictionary.cached_or_offline("serendipity").expect("hit");
    assert_eq!(serendipity.headword.as_deref(), Some("serendipity"));
    assert!(serendipity.simple.is_some());
    assert_eq!(serendipity.senses.len(), 1);

    let petrichor = dictionary.cached_or_offline("petrichor").expect("hit");
    assert_eq!(petrichor.senses.len(), 1);
    assert!(petrichor.senses[0].gloss.contains("rain"));

    let ran = dictionary.cached_or_offline("ran").expect("hit");
    assert_eq!(ran.headword.as_deref(), Some("run"));
    assert!(
        ran.senses.len() > 10,
        "run carries many senses, got {}",
        ran.senses.len()
    );

    let ineffable = dictionary.cached_or_offline("ineffable").expect("hit");
    assert_eq!(ineffable.senses[0].part_of_speech, "adjective");
}
