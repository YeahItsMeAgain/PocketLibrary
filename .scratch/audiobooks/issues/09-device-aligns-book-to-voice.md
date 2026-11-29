# 09: The device aligns the book to the voice

**What to build:** Once a narration is paired, the phone starts aligning it —
beginning at the chapter being listened to, then the ones ahead, then the rest —
and produces a per-sentence map with a confidence, cached and invalidated
honestly when the book, the narration or the model changes.

**Blocked by:** 08, 01

**Status:** ready-for-agent

- [x] Pairing a narration enqueues alignment at the listener's current chapter, then in play order.
- [x] The artifact holds per-sentence start, end and confidence plus a whole-book confidence, keyed by text hash, narration identity and model bundle id.
- [x] Alignment runs as one worker, pauses while the player is running, and resumes from the last completed chapter after a kill.
- [x] A quiet chip shows a real stage (preparing, transcribing, matching) and can be stopped, keeping completed chapters.
- [x] Changing the text file, the narration or the model bundle invalidates the artifact rather than reusing it.
- [x] The artifact cache is capped and evicted like the spine cache.
- [x] The model bundle downloads once, resumable, SHA-256 verified, cancellable, with a storage guard.

## Comments

Backend implemented on `feat/audiobooks` (commit `ticket 09`). The aligner
is real: `wav2vec2-base-960h` int8 ONNX, chunked encoder, CTC forced alignment
over the EPUB's own sentences, a 26 s probe that finds the book after a spoken
intro, and a windowed fallback when the global backpointer table would exceed
60 MB. `spine/tests/align_seam.rs` pins the positive and negative fixtures; the
CTC DP has synthetic-posterior unit tests; a local run on the bench `clean`
chapter gave 0.54 s median sentence-start error (windowed path) with confidence
0.83.

Artifact, queue and download are real: key = text hash + narration identity +
bundle id, atomic per-chapter writes, 64 MB LRU eviction, listening-order queue
with current-first persistence, playback pause, stop keeping completed
chapters, range-resumable SHA-256-verified download with a free-space guard.
Chapter audio decodes through symphonia over the SAF file descriptor.

The chip and the pairing probe followed in tickets 10 and 11. `AlignActivityChip`
reads the same `align://queue` snapshot and can stop or resume without losing
completed chapters. The pairing probe decodes the opening minute greedily with
the loaded CTC model and compares its tokens with the book text; a match below
0.45 is the mismatch verdict. This replaces the separate whisper-tiny bundle
(one download instead of two) and the device re-measures (speed, RSS, battery,
negative threshold, probe cost) still stand.

