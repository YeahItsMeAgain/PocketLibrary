# MP3 seeks land in the wrong place: the player's clock is not the voice's time

**Status: implemented on this branch** (`feat/mp3-index-seeking`, from
master `c59205e`), awaiting the owner's on-device acceptance test. A
second independent review of the final commits found one blocker (the
channel-mode byte, fixed in `f56b66c`) and behavioural notes recorded
under "Final review follow-ups" below. The
Follow Lab proved the mechanism and a working countermeasure (builds
2016–2019 on `feat/follow-redesign`); this branch ports it into the
shipped app's playback path behind a successful measurement. Full
evidence trail: `docs/research/follow-clock-drift.md` on
`feat/follow-redesign` (not on master — read it in that worktree).

## The bug

On the phone, seeking/resuming in some MP3 narrations lands the voice
tens of seconds from where the player's clock says it is. User-visible
as: the highlighted sentence is not the sentence being spoken, and the
saved resume position does not match what was heard.

Proven on *Ready Player One* (1.4 GB, no Xing consistency — torrent-assembled
VBR encode, every frame MPEG1 Layer III 44.1 kHz at 128–320 kbit/s):

- The file **does** carry a LAME Xing frame (byte 51,745; the ID3v2 size
  is a *syncsafe* integer, 51,735 bytes — misreading it as a plain integer
  cost one whole wrong theory).
- Media3 1.11.1 selects `XingSeeker`, which seeks by interpolating the
  header's 100-entry TOC. **That TOC does not describe this file**: behind
  the true frame layout at 79 of 100 percent nodes, ahead at 19.
  Opening-percent landings are always behind the clock (clock 118.272 s →
  content ≈94.4 s; error grows to −117 s at 1%, shrinks to −17 s at 2%),
  later bands flip sign (≈+65 s at 5%). One curve, wandering sign.
- The alignment map is correct (ASR-verified against the file); the paint
  faithfully followed the player's clock. The player was the liar.

## Why the obvious fixes don't work

- **A corrected TOC is still a TOC.** 256 levels over 15.7 h quantize to
  ~220 s of content per step. Rounding the entries to the true offsets
  halves the stored table's truncation error (simulated landing at clock
  118.272 s: +23 s corrected vs −24 s original) — better, never accurate.
  Any fix whose accuracy is bounded by the TOC's resolution is a
  mitigation, not a fix.
- **`FLAG_ENABLE_INDEX_SEEKING` alone changes nothing** for Xing files:
  `Mp3Extractor.computeSeeker` only falls back to `IndexSeeker` when the
  chosen seeker is *not* seekable, and a Xing seeker is seekable.
- **Registration timing**: the extractor snapshots its seeker (and TOC)
  once at prepare. A patch registered after playback starts is never
  read. Prepare-before-play ordering is part of correctness (lab build
  2016 failed exactly this way; 2017 fixed the order, 2018 fixed the
  mechanism).

## The fix (this branch)

Force Media3 onto its frame-accurate path, gated on a successful
measurement, with pass-through everywhere else:

1. **Measure once per file (Rust, `spine::audio::corrected_xing_toc`).**
   Two header-only passes over the file: true duration, then byte offset
   at each percent. Cached per file (path+size hash) in the app data dir.
   Any failure (not MP3, no Xing, multi-file narration) → no patch.
2. **Register before play (Rust shell).** The play path probes the cache
   and registers a verified hit immediately; on a miss it runs one deduped
   background walk and waits at most 4 s. Registration reaches the Kotlin
   plugin via `setCorrectedToc` *before* the play command, because the
   extractor snapshots its seeker at open. The explicit `audio_xing_toc`
   command remains for diagnostics and pre-warming. Called from the play
   path itself, not from any page.
3. **Make the table seeker unselectable (Kotlin data source).** When a
   patch is registered, `TocPatchDataSource` splices the corrected TOC
   bytes on read (evidence/harmless), **zeroes the Xing magic**, and
   **reports unknown stream length**. With neither magic nor length,
   `computeSeeker` cannot pick Xing or constant-bitrate, and with
   `FLAG_ENABLE_INDEX_SEEKING` set on the MP3 extractor it falls back to
   `IndexSeeker` — seek points every 100 ms of audio, landings accurate
   to ~0.1 s.
4. **No registration, no change.** The data source is a pass-through and
   the length is reported normally, so files the walk refuses (and every
   non-MP3 container) play exactly as before.

Costs, stated plainly: a seek far ahead of the indexed range scans
forward building the index (seconds on a 1.4 GB file, once per landing);
the player's duration is unset until EOF (the UI already falls back to
item metadata). The 2015 lab ear-calibration is *not* ported — it was a
diagnostic workaround for manual compensation, not product behaviour.

### Integration review (single-book lab → shipped player)

The lab only ever had one Book open, so the first shipped port passed its
checks while carrying three integration bugs an independent review caught:

1. **The patch was process-global and unbound.** A refused walk for Book B
   could leave Book A's table registered; B would then play with an
   unknown length and A's bytes spliced at A's offsets. Every preparation
   now clears first, the patch carries `bookId` + the exact item URI, and
   the data source applies it only on a URI match (`play()` also drops a
   patch from another Book at entry).
2. **First play could block on a two-pass walk.** Host warm walk ≈ 3.5 s;
   a phone over SAF is slower. The play tap now waits a bounded 4 s,
   deduped per Book; a miss plays unpatched this session and the walk's
   completion applies from the next load.
3. **The log could claim a correction that never governed playback.** The
   extractor snapshots its seeker at open, so a patch registered after
   that is inert. "audio toc corrected" is now logged only when
   registration completed before the play command; background completion
   says "applies from next load".

Should-fixes from the same review are in too: cache entries carry a
mechanism version and re-verify the Xing magic before reuse; the walker
refuses TOC-less frames, short reads and `MLLT`-headed tags instead of
guessing; a Book whose catalogue duration is 0 logs a warning. Known
remaining limits: a same-path, same-size replacement without Xing magic
at the old offset is re-walked (magic check), but one that keeps the magic
would need a content hash; and the walk cannot help a file whose ID3 tag
Media3 prefers `MLLT` for — those are refused, not patched.

### Final review follow-ups (second review, final six commits)

The second review verified the three blocker fixes in the final code and
found one new blocker: the walker read MP3 **channel mode** (which selects
the Xing side-information offset) from `header[2]` — the bitrate byte —
instead of `header[3]` (`MpegAudioUtil`'s `headerData >> 6`). Mono 128 kbps
and 320 kbps stereo files therefore looked 15 bytes away from the magic
and were refused; the correction silently never applied to a common class
of narration. Fixed in `f56b66c` with mono, 320k stereo and MPEG2/2.5
offset tests, and the ignored real-file walk now asserts the offsets
instead of only printing them.

Recorded, not fixed (behavioural, safe, none corrupts playback):

- **SAF resolution repeats on a cold first play.** `probe` resolves the
  folder token and path even when it must report `NeedsWalk`, so a cold
  play can walk the SAF tree up to three times (play-path probe,
  background walk, post-budget probe). The 4 s wait bounds the wait, not
  the resolution. Large libraries may therefore see the honest
  "playing unpatched this session" on the very first play; the second
  load is a cache hit. Follow-up: carry the play request's URI into
  preparation, or cache `path → uri` for the play attempt.
- **Two quick book switches share one patch slot.** A can be registered
  and logged "corrected" just before B's `play()` replaces the patch;
  A's stream then opens unpatched. URI binding keeps B safe; worst case
  is a safe wrong-seek session for A, never spliced bytes.
- **System-UI duration is unverified on a patched book.** The in-app
  clock falls back to the catalogue `durationMs`, but Media3's own
  duration is unset by design (unknown length is what forces
  `IndexSeeker`). The lock-screen/notification duration until EOF needs a
  device check.

## Lessons (the part that should outlive this bug)

1. **Container metadata is a claim, not a fact.** XOR duration, TOCs and
   ID3 sizes against the frames themselves before trusting any of them.
   Encoders and concatenators both produce headers that describe a
   different encode than the bytes that follow.
2. **Check a mechanism's resolution before building on it.** Error
   budgets first: a 256-step table over 15.7 h cannot express second
   accuracy, however correct its entries are.
3. **“Registered” ≠ “read.”** State snapshotted at prepare/init is
   frozen for that object's lifetime. Ordering (prepare before use)
   needs its own test at the seam where it can regress.
4. **Convert once, audit every consumer.** When a corrected value
   (voice time) replaced a raw one (player clock), every surface still
   reading the raw value became a split-brain bug: paint right, prompt
   wrong, clips cut at the wrong place.
5. **Derived agreement is not evidence.** `spoken == painted` compared
   two numbers from the same index and agreed happily while wrong.
   Record ground truth (actual lit text, the audio itself, both clocks)
   — independent of the logic under test.
6. **Your oracle must not share the suspect's assumptions.** ffprobe's
   packet timestamps are byte-CBR estimates in the same family as the
   bug. Decode-and-transcribe of the exact bytes was slower and decisive.
7. **Verify the artifact, not the source tree.** Generated Android
   Kotlin is overwritten from `scripts/android-patches/overlay/` on
   every build; a whole feature once shipped absent because the edit
   lived only in the generated copy. Grep the built APK.
8. **Persisted corrections expire with their mechanism.** Learned leads
   calibrated under the broken seeker would corrupt positions under a
   fixed one. Cache entries need a mechanism version, not just a key.
9. **A workaround that needs the user to compensate is a diagnostic,
   not a fix.** Ear-tapping measured the bug beautifully and must never
   ship as the answer.
10. **Get the export before the next theory.** Most of the loop's cost
    was guessing phone behaviour from host arithmetic. The export —
    with the audio itself in it — existed at almost every step.

## Acceptance (owner test)

Install the build from this branch and check, on the same book:

- Resume lands on the heard sentence (paint == voice within a sentence).
- ±15 s skips land where the clock says (±1 s).
- A far seek (e.g. to ~47 min) lands correctly after its one-time scan.
- Non-MP3 narration (m4b) and a multi-file MP3 set still play and seek
  as before (no patch registered; no regression).
- A mono narration (64/128 kbps) logs `audio toc corrected`, not a
  refusal: the first play may honestly say "playing unpatched this
  session" if the SAF walk exceeds the budget; the next load must be
  `cached true`.
- Book switch A → B → A: B never inherits A's patch; A is either
  patched or honestly logged unpatched.
- Lock screen during a patched book: note whether the notification shows
  a duration or 0 (system-UI duration is unset by design).
- Diagnostics export shows the correction prepared (log line
  `audio toc corrected … max shift … ms`) for the MP3 book.
