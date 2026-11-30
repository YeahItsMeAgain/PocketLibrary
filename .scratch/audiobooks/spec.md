# PocketLibrary — Audiobooks: a narration alongside the book

Status: implemented on feat/audiobooks; blocked on the user's local manual
testing before any PR. No merge to master without their sign-off. — design settled 2026-11-29 by interview; no open
questions that block a first ticket
Tracker: local `.scratch/audiobooks/` — tickets in
[`issues/`](issues/), ownership in [`ownership.md`](ownership.md)
Decisions: [`docs/adr/0007-narration-belongs-to-a-book.md`](../../docs/adr/0007-narration-belongs-to-a-book.md) ·
[`docs/adr/0008-native-playback-service.md`](../../docs/adr/0008-native-playback-service.md) ·
[`docs/adr/0009-on-device-alignment.md`](../../docs/adr/0009-on-device-alignment.md)
Prototype: [`prototype/design/listen-lab.html`](../../prototype/design/listen-lab.html) ·
notes in [`prototype/design/listen-lab.NOTES.md`](../../prototype/design/listen-lab.NOTES.md) ·
verdict **A — the listening room**
Glossary: `Narration`, `Audiobook`, `Position`, `Follow`, `Alignment` in
[`GLOSSARY.md`](../../GLOSSARY.md)
Sources: [`docs/sources/audiobooks.md`](../../docs/sources/audiobooks.md)

## Problem Statement

The library only holds words on paper. `Book` means "one EPUB or PDF", so a
person who owns the audiobook of a title they already have on the shelf has
nowhere to put it: a second row would become a second spine with its own slot
and status, and nothing would record that the two are the same book. There is
also no way to listen at all — the app cannot play a file with the screen off,
cannot survive the app being backgrounded, and has no lock-screen controls.

The result is that half a library sits outside the app, in a different app, with
a different idea of where the listener is in the book. "Audio alongside the
book" is not a nice-to-have on top of the reader; it is the missing second half
of one position.

## Solution

A Book carries a **reading file**, a **narration**, or both, and never more than
one of each. It keeps one spine, one shelf slot, one reading status and one
**Position** — a single place in the book, shown as a place in the text and a
time in the audio.

A narration is discovered by the same scan as everything else (or acquired), and
pairs with its Book by co-location or an exact title-and-authors match, with a
visible **Pair narration** action when it cannot be certain. Playing happens in a
native service, so it continues with the screen off and answers the lock screen.
The reader gains **Follow**: the page chases the voice, lighting the sentence
being spoken, and tapping a sentence moves the voice there. Scrolling never
moves the audio — it is the reader moving the page, not the listener changing
place.

Follow is driven by an **Alignment** the device computes from the audio and the
text themselves. Alignment runs in listening order, so the chapter in front of
you is ready in minutes; until a book has one, Follow is off and the reader says
so. When the pair cannot align, the app says the narration does not match the
text rather than following approximately.

Listening lives in a **Listen view** of its own, reached from inside the
reading experience (the quiet mini-bar and the room; a paired Book also has a
quiet Listen aside in the Flip), with the same mini-bar over the shelf while it
plays.

## User Stories

1. As a listener, I want a book I own as both EPUB and audiobook to appear once
   on the shelf, so that the library describes my books and not my files.
2. As a listener, I want an audiobook with no text at all to be a normal Book —
   spine, jacket, slot, labels, status — so that it lives where my other books
   live.
3. As a listener, I want the scan to find `.m4b`, `.m4a` and `.mp3` files in my
   library folder, so that I do not import them by hand.
4. As a listener, I want a folder of chapter MP3s to be one narration with one
   duration and one chapter list, so that a 200-file book is not 200 books.
5. As a listener, I want my narration paired to the right Book automatically
   when it is obvious, so that dropping the file in the folder is enough.
6. As a listener, I want a **Pair narration** action when the app cannot be
   sure, and an **Unpair** to undo it, so that a wrong match is visible and
   reversible.
7. As a listener, I want a Book with both files to continue from one place:
   **Continue reading** opens the reader at the shared Position, and the
   narration is part of that reading. *(Owner, 2026-11-30: this replaces A's
   Read/Listen siblings. One primary action; Listen stays in the reading
   experience — the mini-bar and the room — and only an audio-only Book offers
   Listen in the Flip.)*
8. As a listener, I want to start a narration from inside the reading
   experience, so that listening never becomes a second way into the Book.
9. As a listener, I want playback to continue with the screen off and the app in
   the background, so that I can put the phone in my pocket.
10. As a listener, I want lock-screen and notification controls — play, pause,
    skip back and forward — so that I never unlock the phone to pause.
11. As a listener, I want my position to survive the app being killed, so that I
    resume where I stopped rather than at the start of the chapter.
12. As a listener, I want to change speed, so that a slow narrator is bearable
    and a favourite chapter can be re-read faster.
13. As a listener, I want a sleep timer, so that a chapter does not play all
    night.
14. As a listener, I want to jump between chapters from the Listen view, so that
    a 40-chapter book is navigable.
15. As a listener, I want skip-back and skip-forward by a fixed interval, so
    that missing a sentence costs one tap.
16. As a listener, I want the mini-bar over the shelf and the reader, so that I
    can keep browsing while it plays and bring the player back in one tap.
17. As a reader, I want the page to follow the voice and light the sentence
    being spoken, so that I can read along with my ears.
18. As a reader, I want the page to stop chasing me the moment I scroll, so that
    I can read ahead without a fight.
19. As a reader, I want tapping a sentence to move the voice there, so that the
    one place in the book can be set from either side.
20. As a reader, I want Follow to be off and explained until the book has been
    aligned, so that the app does not pretend to know where the voice is.
21. As a reader, I want the chapter I am in to align first, so that following
    starts in minutes rather than after the whole book.
22. As a reader, I want a narration that does not match the text to be reported
    as such, so that I can unpair it instead of distrusting the app.
23. As a listener, I want the reading status to be shared, so that finishing the
    audiobook marks the Book finished.
24. As a listener, I want a narration that has gone missing from the folder to
    leave the Book in place with the narration marked missing, so that a moved
    file is not a lost book.
25. As a listener, I want deleting a Book to delete its narration files too,
    after the same explicit confirmation as any other delete.
26. As a listener, I want labels and filters to work on a Book regardless of the
    shape of its files, so that "to read" and "to listen" are not two systems.
27. As a listener, I want the backup archive to carry narrations and positions,
    so that restoring on a new phone does not lose where I am.
28. As a listener, I want the alignment job to be visible and stoppable, so that
    I know why the phone is warm and can make it stop.
29. As a listener, I want alignment to pause while I am listening, so that the
    player never stutters because the phone is transcribing.
30. As a listener, I want the alignment model downloaded once, verified and
    cancellable, exactly like the spine bundle, so that the app does not grow a
    quiet 80 MB surprise.
31. As a listener, I want to search for an audiobook and download it, so that
    acquisition reaches the same shelf as everything else.
32. As a listener, I want a download to know it is fetching a multi-file
    narration, so that progress means "chapter 4 of 87", not a stuck bar.
33. As a listener, I want a downloaded narration to follow the same pairing
    rules as a scanned one, so that acquisition cannot create duplicates.
34. As a listener, I want DRM-protected audio to be refused with a clear
    sentence rather than half-imported, so that an Audible file does not become
    a broken Book.
35. As a user, I want the same diagnostics log to cover playback and alignment
    failures, so that a bug report carries evidence.

## Implementation Decisions

### Domain and storage

- `Book` keeps `format`, gaining `audio` for a title whose only file is a
  narration. A paired title keeps its reading file's format.
- A narration is a child record of the Book: identity (whole-file hash for one
  file, ordered hash of the set plus total size for a folder), shape
  (`m4b`/`m4a`/`mp3-set`), duration, chapter list, and where it came from
  (scan or acquisition source).
- Exactly one narration per Book; pairing a second is a replace, confirmed.
- Migration 9 adds the narration table and the `audio` format, and rebuilds the
  format check constraint. Existing rows are untouched.
- Position is one `reading_state` row per Book. `progress` is the shared
  scalar (position over duration); `locator` holds the side-specific place —
  the reader's document, or `audio:<ms>` when listening moved last — and
  `last_opened_at` says when. The millisecond stays in the locator because a
  set's exact place cannot be reconstructed from a fraction alone. Until an
  alignment derives a text locator, a listen-only Position opens the reader at
  its start; the voice stays at the shared time.
- Narrations are read from the library folder in place, like books; nothing is
  copied into app storage.

### Scan, pairing, deletion

- Scan recognises audio extensions, hashes them, groups a folder of chapter
  files into one narration, and creates a Book when no reading file matches.
- Pairing rule: same folder, or normalised title plus identical author list,
  and only when exactly one unpaired candidate remains. Otherwise nothing
  pairs, and the Flip offers the action.
- Pairing two existing rows moves the narration onto the chosen Book and removes
  the now-empty audio row; the target Book's slot, labels and status win. The
  action is confirmed when the source row carries its own labels or position.
- A narration whose files disappear leaves the Book and is marked missing. A
  Book losing both files becomes Finished, per the glossary.
- Delete removes every file of the narration set after the usual confirmation.

### Playback

- A Tauri mobile plugin (`AudioPlugin`) plus a `MediaSessionService` Kotlin
  service, Media3 `ExoPlayer`, foreground-service type `mediaPlayback`, shipped
  through `scripts/android-patches/overlay` and registered the way the update
  installer is. Media3 posts the media notification; media sessions are exempt
  from the notification permission prompt.
- The service owns the position, writes it as it goes, and pushes state to Rust
  by JNI: position, playing, buffering, finished, sleep-timer expiry. Rust
  persists and the UI subscribes through the platform seam.
- Chapters are parsed in Rust from the container (`.m4b` chapter atoms, an
  `.m4a`), or derived from the file set's ordering and per-file durations for
  MP3 sets; Media3 is given only seeks.
- Sleep timer, speed and the skip interval live in the service, not in the page.
- Seek requests from the UI are idempotent and coalesced; a seek during
  alignment never blocks the player.

### Position and Follow

- Follow is the only thing that moves the page on its own. A user scroll turns
  it off; turning it back on moves the text to the voice, never the reverse.
- Tapping a sentence, choosing a chapter, or "play from here" seeks the audio to
  that sentence's start.
- Scrolling never seeks.
- Reading ahead and listening behind are not two positions; the stored Position
  is one, with the audio time carrying the moving side.

### Alignment

- Narrow seam: `align(audio, text) -> Alignment`, where an `Alignment` is
  sentence entries with start, end and confidence, plus whole-book confidence.
  The model choice is behind this trait and is not named in this spec.
- Artifact keyed by text content hash, narration identity and model bundle id;
  written atomically beside the existing spine cache; capped and evicted like
  it; invalidated honestly when any key part changes.
- Queue: one worker, FIFO by chapter in listening order (current chapter, then
  ahead, then the rest), pauses while the player is running, resumes from the
  last completed chapter after a kill, and shows a quiet global chip with a real
  stage (preparing, transcribing, matching).
- Low whole-book confidence is a pairing verdict, surfaced in the Flip as "this
  narration does not match this text", with Unpair offered.
- Before alignment exists, Follow is off and the reader shows a short
  explanation with the job's state.
- The model bundle is downloaded on first use like the spine bundle: resumable,
  SHA-256 verified against compiled-in hashes, installed atomically, visible and
  cancellable, with a storage guard.
- **Benchmark gate.** No model ships until a benchmark over the same fixtures
  reports: speed as × realtime on the target device, median and 95th-percentile
  sentence-start error against hand-marked ground truth, peak memory, download
  size, and a negative fixture (a narration of a different book) that must
  return low confidence. Candidates span both families — transcribe-then-align
  (Whisper tiny/base, Moonshine, Parakeet, Zipformer/Paraformer) and
  align-the-known-text (a wav2vec2/HuBERT CTC model) — and the winner keeps the
  seam above. Host numbers are a sanity check only.

Measured 2026-11-29 (ticket 08, `bench/Report.md`): `wav2vec2-base-960h` int8
CTC, bundle `align-wav2vec2-base960h-int8-en-v1`, median 0.28 s / p95 0.88 s
sentence-start error at 0.97× realtime on the clean fixture, ahead of
whisper-tiny.en and whisper-base.en. Pairing confidence is a greedy transcript
probe from the same CTC encoder, because a forced aligner scores highly on the
wrong book; the separate whisper-tiny download was not shipped. One fixture,
model-derived reference: the device pass still decides.

### Acquisition

Three routes, in the order they were proven on titles from this library
(evidence in [`sources-probe.md`](sources-probe.md), decision in ADR 0010):

- **Internet Archive** — search, metadata, then a direct file with real range
  requests. Carries *Ready Player One* as one 1.4 GB MP3 and the LibriVox
  classics as chapter sets.
- **The ipaudio network** through `goldenaudiobooks.com` and
  `hdaudiobooks.com` — search returns the book, the page embeds direct
  `ipaudio.club` MP3 parts with no login and no challenge. Roughly 80 kbps and
  no chapter marks: the result must show its bitrate before the download, so
  the trade is chosen rather than discovered.
- **AudiobookBay** — via the infohash on the post page and a `.torrent` fetched
  by hash, or a hash the person pastes. Downloaded by an in-process client with
  upload disabled, staged in app-private storage, landed through the same sink.
  The app never logs in and never seeds.

`SearchQuery` gains a media filter; a result declares whether it is a single
audio file, a multi-file set, or a torrent, with part sizes, durations and — for
a torrent — the infohash. The download queue handles a narration as a set:
progress is parts, failover is per part, and a cancelled set removes its partial
files. A downloaded narration follows the scan's pairing rule and never creates
a second Book for a title already present.

### Interface

- **Listen view** (prototype A): jacket, chapter list, scrubber, transport,
  speed, sleep timer, and a Follow indicator when the Book has text.
- **Mini-bar** over the shelf and the reader while playing; hidden inside the
  Listen view.
- **Flip** offers one primary action: Continue reading/Read for a Book with a
  reading file (paired or not), opening the reader at the shared Position, with
  the narration as a quiet aside; Listen is primary only for an audio-only
  Book. Pairing and mismatch states stay. *(Owner, 2026-11-30: a Book on the
  shelf is one Book; the listening is part of the reading.)*
- No new spine *status* mark in the first slice; the shelf tells the story
  through the mini-bar and one quiet brass frame on the current Book (the
  player, else the last opened `reading_state` row), never a glyph in the head
  band the status ribbon owns. *(Owner, 2026-11-30.)*

### Backup, diagnostics, limits

- The backup archive gains narrations and positions, with a schema version bump
  and merge-by-default restore.
- Playback and alignment failures go to the existing rolling log; a failed
  alignment logs stage, model bundle and confidence, never the transcript.
- DRM-protected or unsupported containers are refused at scan with a specific
  reason, not a generic unreadable.

## Testing Decisions

Three seams, in the order they should be preferred:

- **Platform seam (`src/platform/`)** for everything the app shows. Playwright
  drives the existing browser mock, so the shelf, Flip, mini-bar, Listen view and
  reader are testable without a phone: a fake audio clock advances, Follow lights
  sentences, a scroll turns Follow off, a tap seeks. The mock must mirror every
  new command, which `tsc` already enforces.
- **Core seam (`core/`)** for Book and Narration rows, migration 9, pairing
  rules, merge-on-pair, missing files, delete, position persistence, backup
  round-trip and the alignment artifact's cache key and eviction. Headless Rust
  tests in the style of the existing catalogue suites.
- **Aligner seam (`align(audio, text)`)** with fixture-driven tests: a
  hand-marked clip of a few minutes whose sentence starts are the ground truth, a
  negative fixture of a different book that must return low confidence, and a
  resume test that kills the job mid-book. The model is swappable behind the
  trait, so these tests survive the benchmark's verdict.

Good tests here assert observable behaviour — a pairing outcome, a position that
survives a restart, a Follow that stops when the page is scrolled — never the
internal shape of the aligner or the queue. Prior art: `tests/e2e/` against the
mock, `core/tests/` for the catalogue, and the spine prototype suite for
model-driven work.

The native player has no automated seam in this repo. It gets a device checklist
entry: screen off for ten minutes, lock-screen controls, kill-and-resume, a
notification while another app plays, and battery over half an hour.

## Out of Scope

- PDFs pairing with a narration (fixed pages; they stay separate).
- Word-level highlighting and karaoke-style following; sentence granularity is
  the promise.
- Text-to-speech, or generating a narration from a text file.
- More than one narration per Book.
- Cross-device sync of Position; the backup archive is the only transfer.
- DRM'd audio (Audible `.aax`, `.aa`).
- Editing chapters, splitting or joining narrations.
- Seeding. The app never uploads a piece; a torrent download runs with upload
  disabled, though it still announces to trackers and the DHT.
- The ipaudio network as an acquisition source (deferred in the survey).

## Further Notes

- The prototype's two rejected variants (the turntable dock, the cover-first
  audio page) are kept only as the record of what was rejected; the verdict is A.
- The ♪ spine mark is deliberately not in the first slice. If the shelf feels
  mute later, it is a design task with the status-ribbon band as a constraint,
  and the prototype's notes say why it is risky.
- The alignment model is the single largest unknown in the schedule. The
  benchmark ticket blocks the alignment implementation ticket, and its result
  goes into ADR 0009 as a named model and bundle id.
- The acquisition survey found no audio on the seven open-slum sites; Internet
  Archive is the only source where search, record and bytes are all direct. Its
  catalogue is LibriVox and uploads, so acquisition is a classics shelf rather
  than a way to find the audiobook of the book you just read. That is a product
  fact worth telling the user before the feature ships.
- Cross-check `docs/sources/audiobooks.md` and `sources-probe.md` against the
  last source commit before integrating them, per the project's source-work
  rule. Hosts change weekly; the probe is dated.
- Title-level evidence: `sources-probe.md` (six shelf titles, per-source paths).
  It overturns two lines of the earlier survey: AudiobookBay is reachable
  without an account via its public infohash, and the ipaudio network is a
  working route to modern titles rather than a deferred one.
