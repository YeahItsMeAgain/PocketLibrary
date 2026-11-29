# 13: The backup carries the second half

**What to build:** The metadata archive gains narrations and Positions, so
restoring on a new phone keeps what you were listening to and where you were,
with the same merge-by-default and replace behaviour as today.

**Blocked by:** 01, 03

**Status:** ready-for-agent

- [x] The archive carries narrations (identity, shape, duration, chapters) and Positions.
- [x] Restore on a fresh install re-pairs by the same rule and keeps Positions.
- [x] Merge-by-default and replace behave as they do today, and an older archive still restores.
- [x] The archive schema version is bumped, and a newer archive is refused with the existing message.

## Comments

Implemented on `feat/audiobooks`. The manifest gains a `narrations` array keyed
by the Book's content hash: the recording's own content hash and quick key,
shape, duration, source, missing flag, chapter list with library-relative paths,
and whether the reader had unpaired it. Positions continue to travel in
`readingStates` (the Book's single Position row), so restoring beside a
narration keeps the reader's place.

The archive schema is now 2. A version 1 archive restores unchanged (the
missing narration array defaults empty); a newer version is refused with
`archive_unsupported_version` and the same user message as before. Merge fills
a narration only when the matched local Book has none, so a local recording is
never replaced; replace clears narrations with the catalogue and restores the
archive exactly. A restored narration keeps the same Book, and the next scan
matches both identities by content hash, so the pairing rule does not create a
second Book.

Positions are the same single `reading_state` row the reader uses; a listening
Position is the `audio:<ms>` locator, and it travels with the narration in
`readingStates`. The round-trip test restores a paired set with an
`audio:123456` Position and asserts it is still there.

Tests: `cargo test --test backup` (13 pass) —
`narrations_and_positions_round_trip_and_re_pair_on_a_fresh_install`,
`merge_fills_a_narration_and_position_on_a_matched_book`,
`an_older_archive_without_narrations_still_restores`, and
`a_newer_archive_is_refused_with_the_existing_message`.
