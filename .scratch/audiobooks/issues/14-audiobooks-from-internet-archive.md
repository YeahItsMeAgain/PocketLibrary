# 14: Audiobooks from the Internet Archive

**What to build:** Search can be narrowed to audio, a result downloads directly
with resume and failover, and what lands is scanned and paired like any other
narration — never a second Book for a title already on the shelf.

**Blocked by:** 06

**Status:** done

- [x] Search can be filtered to audio, and results say they are audio with size and duration.
- [x] A chosen result downloads directly with range/resume, visible progress, cancel, and retry with mirror failover.
- [x] The finished file is placed in the library folder, scanned like any import, and appears as an Audiobook — or pairs with its text Book.
- [x] A downloaded narration follows the same pairing rule and never creates a second Book for a title already present.
- [x] Failures report a reason the person can act on.

## Comments

Implemented on `feat/audiobooks`. `SearchQuery` gains `media` (`books | audio |
both`); `format = "audio"` is also accepted as a shorthand. `ArchiveProvider`
uses `advancedsearch.php` then `/metadata/<id>`, preferring a single `.m4b`/`.m4a`
and otherwise taking MP3 chapters in `track` order. The download queue resolves
that metadata itself, so a row carries a working `ia:<identifier>` key. A single
MP3 lands at the root; a chapter set lands in one folder; both become one Book
and one narration, with duration read from the landed files. `land_audio_download`
applies the scan's pairing rule before inserting, so a matching EPUB takes the
narration instead of a second shelf row. Progress is aggregate across parts,
cancel for a set removes its partial files, and a failed part keeps the completed
ones for a retry. Tests: `core/tests/audio_acquisition.rs` (local stubs only).
