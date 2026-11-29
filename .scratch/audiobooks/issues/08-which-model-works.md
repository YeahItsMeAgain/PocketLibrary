# 08: Which model actually works

**What to build:** The benchmark gate, with no product code: the fixtures, the
measurements, and the verdict that names one model — or a two-stage combination
— and its bundle id, recorded in ADR 0009. This runs in parallel from day one
and blocks the aligner.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Fixtures exist: a few minutes of narration with hand-marked sentence starts as ground truth; a negative fixture (a narration of a different book); a Dickens chapter; a commercial sample with a music bed; and an MP3 set.
- [ ] Every candidate runs on the same fixtures and reports speed as a multiple of realtime on the target device, median and 95th-percentile sentence-start error in seconds, peak memory and download size. Host numbers are reported separately as a sanity check.
- [ ] The negative fixture returns low confidence for every candidate; a candidate that is confidently wrong is struck out.
- [ ] Resuming after the job is killed mid-book is demonstrated, with the checkpoint interval stated.
- [ ] The report names the winner, its runtime and bundle id, and states the phone/host gap.
- [ ] ADR 0009 is updated with the named model and bundle id; the aligner seam is unchanged by the result.
