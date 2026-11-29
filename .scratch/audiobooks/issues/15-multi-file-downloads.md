# 15: Multi-file narrations from a download

**What to build:** An eighty-seven-part set downloads as one narration with
part-by-part progress and per-part failover, and lands as one Book with a
chapter list in order.

**Blocked by:** 14, 07

**Status:** ready-for-agent

- [ ] A multi-file result downloads as a set, with progress by part rather than a stuck bar.
- [ ] A failed part retries on the next mirror without restarting completed parts.
- [ ] Cancelling removes the partial files; resuming continues from completed parts.
- [ ] The completed set is scanned as one narration with chapters in order.
