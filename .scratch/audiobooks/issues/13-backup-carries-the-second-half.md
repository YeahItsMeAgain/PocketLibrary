# 13: The backup carries the second half

**What to build:** The metadata archive gains narrations and Positions, so
restoring on a new phone keeps what you were listening to and where you were,
with the same merge-by-default and replace behaviour as today.

**Blocked by:** 01, 03

**Status:** ready-for-agent

- [ ] The archive carries narrations (identity, shape, duration, chapters) and Positions.
- [ ] Restore on a fresh install re-pairs by the same rule and keeps Positions.
- [ ] Merge-by-default and replace behave as they do today, and an older archive still restores.
- [ ] The archive schema version is bumped, and a newer archive is refused with the existing message.
