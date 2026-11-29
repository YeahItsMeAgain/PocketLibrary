# 01: An audiobook becomes a Book on the shelf

**What to build:** Put an `.m4b` (or `.m4a`) in the library folder, rescan, and it
appears as a Book with a spine, jacket, shelf slot, labels and status — an
Audiobook that can be shelved, filtered and labelled like anything else. Audio
the app cannot read, including DRM'd containers, is refused with a reason
instead of becoming a broken Book.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] A rescan finds `.m4b` and `.m4a` files and creates an Audiobook for each unseen narration, reported as `format` `audio`.
- [ ] The narration is stored as a child of the Book with its own identity, shape and duration; a second file for the same title does not create a second Book.
- [ ] An Audiobook takes a shelf slot, a jacket (file jacket or generated plate), labels and a reading status, and appears with a spine like any Book.
- [ ] A DRM'd container, or a file the app cannot read, is refused with a specific reason (not a generic unreadable) and does not become a Book.
- [ ] Migration adds the audio format and the narration child without touching existing books, shelves, labels or positions.
