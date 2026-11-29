# 07: A folder of MP3s is one narration

**What to build:** A two-hundred-file chapter set becomes one narration with one
Book, one duration and one chapter list in order, and survives the files or the
folder being renamed.

**Blocked by:** 01

**Status:** ready-for-agent

- [x] A folder of numbered MP3s becomes one narration with one Book, one duration and chapters in file order.
- [x] The set's identity is stable across renames of the files and of the folder.
- [x] Adding or removing a file in an existing set updates duration and chapters without creating a Book.
- [x] A folder with no audio, or with mixed unsupported files, is refused with a specific reason.
- [x] The shelf and the Listen view treat the set exactly like a single-file narration.

## Comments

Implemented on `feat/audiobooks`. The scan groups a folder's direct MP3s into
one narration (`shape = mp3-set`) with one Book, a summed duration and a chapter
list in natural order (`1 < 2 < 10`). Identity is a domain-separated BLAKE3 hash
of the ordered per-file hashes and sizes, so renaming files or the folder keeps
the same Book; a set quick key keeps an unchanged rescan from reading any bytes.
Adding or removing a chapter changes the set hash, so reconciliation falls back
to the narration's folder path, updates the same Book, duration and chapters,
and never shelves a second copy. Unsupported audio in a set refuses the folder
as `mixed_unsupported`; an empty folder is `no_audio`; an unsupported audio file
elsewhere is `unsupported_audio`. Migration 11 adds the persisted chapter list,
and the narration wire model now carries chapters. An MP3 set beside an EPUB
pairs by folder like a single recording. Playback of an `mp3-set` still answers
`unsupported` in the shell until the Listen view owns multi-file playback.

Tests: `cargo test --manifest-path core/Cargo.toml --test scan` covers natural
order (1, 2, 10), rename stability, add/remove on one Book, refusal reasons,
rescan idempotence with zero whole-file reads, and MP3-set pairing. The full
core suite, `check-structure.mjs` and `./scripts/check.sh` were run.
