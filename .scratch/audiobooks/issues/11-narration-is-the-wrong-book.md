# 11: When the narration is the wrong book

**What to build:** A pair that cannot be aligned is reported as exactly that —
this narration does not match this text — instead of following approximately,
with Unpair offered and a re-pair giving a fresh attempt.

**Blocked by:** 10, 06

**Status:** ready-for-agent

- [ ] Below the confidence threshold the alignment is reported as a mismatch in the Flip and never used for Follow.
- [ ] Unpair is offered from the mismatch state and stops text-following for that pair.
- [ ] The mismatch is not offered as approximate following, and is not retried silently.
- [ ] Diagnostics record stage, model bundle and confidence for a failed alignment, and never the transcript.
- [ ] Re-pairing the same narration starts a fresh alignment attempt.
