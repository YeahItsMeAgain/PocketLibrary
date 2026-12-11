# Word lookup in the Reader — spec

Status: confirmed by owner 2026-12-11 (grilling rounds Q1–Q9). **Hold: do not
push or release until the owner has tested the build on-device.**

## Problem

A reader meets an unfamiliar English word in a Book and has no in-app way to
check what it means without leaving the Reader. The owner asked for the
*description* of the word, not a translation.

## Decisions (locked)

- **Trigger (Q1):** the existing selection popover gains a **Define** button.
  Only a single-word selection enables it. The word is normalised (strip
  surrounding punctuation, lowercase) and morphology is resolved
  (`ran` → `run`, `children` → `child`) via dictionary exception forms plus
  simple suffix rules. The result shows the headword actually found. No
  tap-on-word gesture in v1.
- **Language (Q2):** English description only. No Hebrew translation. A
  non-English word with no entry reports not-found rather than guessing.
- **Source (Q3, revised):** offline-first hybrid, bundled in the APK:
  - Open English WordNet 2025 trimmed to lemma → part of speech → gloss +
    example (measured prototype: 127,311 lemmas, 185,129 word-senses,
    107,519 synsets; normalised SQLite target ≤ ~15 MB in the APK).
  - Simple English Wiktionary (Kaikki simple extract) trimmed the same way
    (measured: 53,893 words, 73,204 senses, 7.89 MB SQLite / 2.91 MB gz),
    shown first as the plain description where present.
  - **Automatic online fallback on a miss** (owner amendment): only the word
    is sent; a hit is cached locally tagged *Online* so it works offline
    afterwards. No connection + no cache → "Not in the offline dictionary,
    and no connection to look it up." Never invented definitions.
  - Sample-word evaluation (10 words) drove the choice: WordNet 9/10,
    Simple 8/10, hybrid 10/10; GCIDE/Webster 1913 missed *serendipity* and
    all modern words and is GPL; full Wiktionary is 3.2 GB source /
    53 senses for *bank*. See `docs/adr/0015-offline-dictionary.md`.
- **Content (Q4):** all main senses grouped by part of speech, examples
  where the source has them, IPA line only if present, and the book's own
  sentence shown at the top so the reader picks the fitting sense. No
  sense-in-context guessing; the sentence is never sent anywhere.
- **Persistence (Q5):** one-off lookup. No vocabulary list, no permanent
  mark in the text. The online cache is technical, not user-facing.
- **Formats (Q6):** EPUB Reader only in v1. PDF unchanged.
- **Panel (Q8):** bottom sheet (max ~60% height, scrollable), not the small
  selection popover. Close via ×, tap-outside, or Android Back (layer-exit
  stack like other sheets).
- **Follow (Q9):** opening the sheet pauses narration if playing; closing
  does not auto-resume. The lookup runs on a snapshot (word + sentence)
  captured at tap time.

## Architecture seams (test surface)

1. **Core dictionary module** (`core/src/dictionary*`, rusqlite — already a
   core dependency): the deep module. Interface: open the bundled DB copy,
   `lookup(word)` → outcome; online fetch behind an internal seam so tests
   use a fixture fetcher. Catches: normalisation, morphology, Simple-first
   merge, POS grouping, online fallback + cache, offline-miss reason.
2. **Bundle build script** (`scripts/build-dictionary-db.py`): pinned
   upstream downloads (OEWN 2025 zip, Kaikki simple extract) → normalised
   SQLite + manifest in `.scratch/word-lookup/bundle/`, re-vendored like the
   align bundle. Catches: parse correctness on real data (counts + sample
   words verified at build time).
3. **Platform wire contract** (`src/platform/types.ts` + Tauri adapter +
   browser mock): `defineWord(word)` returning the outcome shape both
   adapters share. The mock carries fixture entries so Playwright e2e runs
   without a device or network.
4. **Reader UI** (`SelectionPopover`, new `DefinePanel`, EpubReader wiring):
   Define enable/disable by single-word rule, snapshot capture, pause on
   open, sheet states (loading / found / not-found / offline).
5. **Android staging**: `scripts/stage-dictionary-android-assets.sh` +
   pin check in `android-build.sh`, mirroring the align bundle
   (asset → app-private copy on first use, SHA-256 verified).

## Out of scope

PDF reader; tap-on-word; vocabulary list/flashcards; permanent marking of
looked-up words; audio pronunciation; Hebrew glosses or translation;
sense-in-context disambiguation; downloadable dictionary pack (the separate
app-size audit may revisit delivery of all packs).

## Release gate

Build a test APK, hand it to the owner, **wait for on-device testing before
pushing or releasing** (owner instruction 2026-12-11). `./scripts/check.sh`
must pass (baseline Playwright `/tmp` cache failure is environmental — see
issue 05).
