# Dictionary bundle provenance

`dictionary.sqlite` is the generated offline dictionary for Reader word
lookup (see `docs/adr/0015-offline-dictionary.md`). It is built by
`scripts/build-dictionary-db.py` from two pinned upstream sources:

- **Open English WordNet 2025** — `english-wordnet-2025.zip` from
  en-word.net (CC BY 4.0): 107,519 synsets, 127,311 lemmas, 185,129
  lemma–synset links, plus the `.exc` irregular-form tables.
- **Simple English Wiktionary** — Kaikki `simple-extract.jsonl.gz`
  (CC BY-SA 4.0): 53,892 words, 73,204 senses.

`dictionary-bundle.json` records each source's URL, SHA-256, size and
licence, the row counts (pinned in the build script — a drift fails the
build), and the generated DB's own size + SHA-256, which
`scripts/stage-dictionary-android-assets.sh` and the Rust asset pins check
against.

Regenerating after a re-pin: update the URLs/SHA-256/expected counts in
`scripts/build-dictionary-db.py`, re-run it, then update the pins in the
stage script and `src-tauri/src/dictionary_assets.rs`. Downloads are cached
under `../cache/` (gitignored).
