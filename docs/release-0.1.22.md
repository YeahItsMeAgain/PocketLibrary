# PocketLibrary 0.1.22 release notes

Android-only, arm64-v8a, package `app.pocketlibrary`, version `0.1.22`
(versionCode `1022`), Android 8.0+ (API 24, targets API 36).

0.1.22 is a combined release: honest download phases, LibGen result jackets, a
fixed and redesigned change-cover flow, short-title spine tracking, and the
chroma-ring spine window prior with printed-paper boards. The database schema
moves to **8** (nullable `downloads.phase`, in-place migration). Signing is
unchanged, so this installs over 0.1.x.

## Downloads

- **The row names its phase.** *Finding a mirror*, *Connecting*, *Downloading
  12.4 MB of 46.1 MB*, *Checking the file*, *Adding to your library*,
  *Preparing the spine* replace a frozen `Downloading 0%`.
- **The measured cause.** The percent needs `totalBytes`, which the old code
  only wrote after response headers. Mirror resolution and the header wait were
  invisible, a host could hold the connection until the 120 s client timeout,
  and the row had no phase field. A 284 KB EPUB sat at 0% for 5.7 s; a 36.5 MiB
  PDF sat at 0% for 25.2 s and then succeeded. The old UI also showed 100%
  while hashing and writing; completed is now the only 100% state.
- **Bounded failover.** A stalled mirror is reminted after 12 s, a dead body
  fails after 30 s without a chunk, and the walk is two passes, not three. A
  42-second class of hang now says *Trying another mirror…* and ends in a typed
  reason within a bounded time.

## Cover search and change cover

- **The root cause of “Find covers” finding nothing** was query construction:
  a retailer subtitle or series parenthetical was sent to Open Library's
  `title:` field, an ISBN miss ended the search instead of falling back, and the
  author was a hard requirement (Alex North is filed as Steve Mosby).
- The chooser now searches the cleaned title, falls back from a missing ISBN or
  edition key to title+author, retries title alone with a title-similarity
  guard, and includes the matched work's edition jackets. It reports “the
  service lists no jacket” separately from “jackets came back and none was
  usable”, and a cancelled search no longer looks like silence.
- **Four jackets now come back for *Everyone in My Family Has Killed Someone***:
  US Mariner, German Ullstein, UK HarperCollins and a US alternate. The four
  are the same for the plain title, the series parenthetical and an ISBN Open
  Library does not hold.
- **Direction A redesign.** One hero jacket, one results grid, clear empty /
  loading / refused / no-match states, 44 px targets, a focus trap, and the
  current jacket is not repeated as a tile. Tapping the jacket on the Flip
  opens the chooser. LibGen results now show the fetched/validated/cached
  jacket thumbnail in the result row and the sheet, with a sticky Download
  button and mirrors collapsed.

## Spine

- **Short titles no longer track out into letters.** `Dune` was painted at
  2.20em tracking and `It` at 4.64em; both are now 0.012em. A single column is
  only tracked out when its natural run covers at least 75% of the title box,
  and near-fill titles obey the 0.12em cap. Art centres the short run; Cloth and
  Typography keep the title at the head.
- **Chroma-ring window prior.** The 24 repair candidates are scored by CIELAB
  chroma std in a 5 px ring around the removal mask (no extra model run). A
  switch needs all of: a 2.0 margin over the incumbent, a winner ring <= 5.0, a
  spread <= 5.0 and an incumbent >= 0.9 x median. On the 30-jacket calibration
  the spread gate fired 6 times and the full rule switched **one**: Ready Player
  One UK, whose orange blob is gone. Project Hail Mary and The Midnight Library
  keep their incumbent window.
- **Printed-paper board.** All-type (coverage > 0.60, unmasked luma std < 30)
  and slab (coverage > 0.25, unmasked luma std < 15) jackets get a board in the
  jacket's own colour with a gentle ramp, mottle, vignette and grain. The US red
  Ready Player One, Sapiens and Atomic Habits are board; 1984 keeps its
  structured border/chair art rather than a board. No readable cover text
  remained on 30 calibrated jackets.
- **Not included in 0.1.22:** a general blob gate after MI-GAN (The Midnight
  Library's low-spread blue/orange oval remains; it is pre-existing), and a
  second MI-GAN pass or 24-window scan (both measured as smearing or far too
  slow).

## Regeneration

The spine pipeline and policy versions are now **4**. Every cached spine
artifact is ignored once, so the first launch after updating shows
**Preparing spines** and rebuilds each book once. That also regenerates the
short-title tracking and the new window/board choices. No user action is needed;
the queue is pausable from the progress chip. Schema 8 migrates in place.

## Verification

| Check | Result |
|---|---|
| Spine crate `cargo test` | 27 passed |
| Core `cargo test` | 254 passed, 1 ignored |
| `npm run build` / `check:contract` / `check:docs` / `check:structure` | pass |
| `./scripts/check.sh` (fast gate) | pass |
| Full Playwright suite (2 workers) | 319 passed (one schema-8 assertion fixed and re-run alone) |
| `./scripts/release-check.sh` | pass |

APK: `PocketLibrary-0.1.22.apk` · 68,213,989 bytes · SHA-256 `fa4fa0b88cae630c561a0e6efe9f9d90be81adb166c0870046603989ca10c8ed`.
