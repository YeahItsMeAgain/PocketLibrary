# 01 — Dictionary bundle build script and vendored bundle

Status: ready-for-agent
Blocked by: none

Build `scripts/build-dictionary-db.py`:

- Download pinned sources (record URL + SHA-256 in the bundle manifest):
  Open English WordNet 2025 (`english-wordnet-2025.zip`, en-word.net) and
  Kaikki Simple English extract (`simple-extract.jsonl.gz`, kaikki.org).
- Emit normalised SQLite `.scratch/word-lookup/bundle/dictionary.sqlite`:
  `meta`, `synset` (gloss stored once), `lemma_link(word, synset_id, ord)`,
  `simple_entry(word, pos, gloss, example)`, `form(form, lemma)` from the
  WordNet `.exc` files, and an empty `online_cache(word, outcome_json,
  fetched_at)` table the writable app copy will use.
- Lemma names: underscores → spaces, lowercased. Satellite adjectives
  (`s` in data.adj) map to the adjective index.
- Write `dictionary-bundle.json` manifest: source URLs, SHA-256s, byte
  sizes, row/lemma counts, schema version, bundle id
  `dictionary-en-wordnet2025-simple-v1`. Record the generated DB's own
  size + SHA-256 (needed as pins by issue 03).
- Provenance README in the bundle dir, mirroring `.scratch/align/README.md`
  (how to regenerate / re-vendor).

Acceptance: script runs end-to-end on this machine; DB contains
*serendipity* (WordNet + Simple), *petrichor* (Simple only), *ran* /
*children* in `form`; counts printed by the script match the spec
(127,311 WordNet lemmas / 53,893 Simple words, ±small drift only if a
source pin changes).

## Comments

2026-12-11: done. `scripts/build-dictionary-db.py` builds the normalised
bundle (26,046,464 bytes, sha256 `7c1a2c75…a3700`; ~10.5 MB compressed in
the APK). Counts: 107,519 synsets / 127,311 lemmas / 185,129 links;
53,892 Simple words (one fewer than the prototype count — the empty-word
entry is skipped) / 73,204 senses. All seven self-checks pass. Manifest at
`.scratch/word-lookup/bundle/dictionary-bundle.json`.
