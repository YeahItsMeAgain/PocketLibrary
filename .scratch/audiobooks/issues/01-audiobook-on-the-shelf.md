# 01: An audiobook becomes a Book on the shelf

**What to build:** Put an `.m4b` (or `.m4a`) in the library folder, rescan, and it
appears as a Book with a spine, cover, shelf slot, labels and status — an
Audiobook that can be shelved, filtered and labelled like anything else. Audio
the app cannot read, including DRM'd containers, is refused with a reason
instead of becoming a broken Book.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [x] A rescan finds `.m4b` and `.m4a` files and creates an Audiobook for each unseen narration, reported as `format` `audio`.
- [x] The narration is stored as a child of the Book with its own identity, shape and duration; a second file for the same title does not create a second Book.
- [x] An Audiobook takes a shelf slot, a cover (file cover or generated plate), labels and a reading status, and appears with a spine like any Book.
- [x] A DRM'd container, or a file the app cannot read, is refused with a specific reason (not a generic unreadable) and does not become a Book.
- [x] Migration adds the audio format and the narration child without touching existing books, shelves, labels or positions.

## Comments

Implemented on `feat/audiobooks`. `format` gains `audio`; migration 9 rebuilds
`books` for the new CHECK and adds `narrations` — one row per Book, cascading on
delete. The scan takes `.m4b` and `.m4a`, reads the duration from the container's
`mvhd`, refuses `.aax`/`.aa` and encrypted sample entries as `drm_protected`, and
refuses anything that is not ISO BMFF as `invalid_audio`. An Audiobook is
shelved, labelled and given a cover like any Book; the Flip hides Read until the
player lands in ticket 02. A folder of MP3s is still ticket 07.
