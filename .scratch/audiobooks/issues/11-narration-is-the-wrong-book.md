# 11: When the narration is the wrong book

**What to build:** A pair that cannot be aligned is reported as exactly that —
this narration does not match this text — instead of following approximately,
with Unpair offered and a re-pair giving a fresh attempt.

**Blocked by:** 10, 06

**Status:** ready-for-agent

- [x] Below the confidence threshold the alignment is reported as a mismatch in the Flip and never used for Follow.
- [x] Unpair is offered from the mismatch state and stops text-following for that pair.
- [x] The mismatch is not offered as approximate following, and is not retried silently.
- [x] Diagnostics record stage, model bundle and confidence for a failed alignment, and never the transcript.
- [x] Re-pairing the same narration starts a fresh alignment attempt.

## Comments

Landed on `feat/audiobooks`. The aligner now runs a pairing probe over the
opening minute before forced alignment. It is a greedy transcript from the same
CTC model rather than a second whisper-tiny bundle, so a phone still downloads
one 95 MB model and the probe answers the same question: how much of the book's
text does the narration actually say? The artifact records
`pairingConfidence` and `pairing`; the core verdict is pending until complete,
mismatch on a failed probe or a whole-book confidence below 0.45, and matched
otherwise. `align.mismatch` / `align.verdict` log stage, bundle id, confidence
and counts only — never the transcript. The queue drops the Book's remaining
chapters after a mismatch; unpair removes the artifact, so re-pairing starts
fresh. Device work still needed: re-calibrate the 0.45 threshold against the
`neg` fixture and measure the probe's extra minute on the target SoC.
