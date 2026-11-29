# 09: The device aligns the book to the voice

**What to build:** Once a narration is paired, the phone starts aligning it —
beginning at the chapter being listened to, then the ones ahead, then the rest —
and produces a per-sentence map with a confidence, cached and invalidated
honestly when the book, the narration or the model changes.

**Blocked by:** 08, 01

**Status:** ready-for-agent

- [ ] Pairing a narration enqueues alignment at the listener's current chapter, then in play order.
- [ ] The artifact holds per-sentence start, end and confidence plus a whole-book confidence, keyed by text hash, narration identity and model bundle id.
- [ ] Alignment runs as one worker, pauses while the player is running, and resumes from the last completed chapter after a kill.
- [ ] A quiet chip shows a real stage (preparing, transcribing, matching) and can be stopped, keeping completed chapters.
- [ ] Changing the text file, the narration or the model bundle invalidates the artifact rather than reusing it.
- [ ] The artifact cache is capped and evicted like the spine cache.
- [ ] The model bundle downloads once, resumable, SHA-256 verified, cancellable, with a storage guard.
