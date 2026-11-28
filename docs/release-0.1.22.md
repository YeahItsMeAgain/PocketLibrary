# PocketLibrary 0.1.22 release notes

Android-only, arm64-v8a, package `app.pocketlibrary`, version `0.1.22`
(versionCode `1022`), Android 8.0+ (API 24, targets API 36).

0.1.22 adds honest download phases and a stricter spine-window pre-ranker on
0.1.21. The database schema moves to **8**; the migration adds the nullable
`downloads.phase` column and keeps every existing row. Signing is unchanged, so
this installs over 0.1.x.

## Downloads

- **The download row now names its phase.** A running download shows
  *Finding a mirror*, *Connecting*, *Downloading 12.4 MB of 46.1 MB*,
  *Checking the file*, *Adding to your library* (and *Preparing the spine*)
  instead of a frozen `Downloading 0%`.
- **Why it sat at 0%.** The percent needs `totalBytes`, but the old code only
  wrote the total after response headers arrived. Mirror resolution and the
  wait for headers were invisible, and a host that accepted the connection but
  never sent headers held the row until the 120 s client timeout. The row had no
  phase field at all, so the UI could only say 0%. The old UI also showed 100%
  while the file was still being hashed and written; completed is now the only
  100% state.
- **Measured:** a 284 KB EPUB showed `Downloading 0%` for 5.7 s; a 36.5 MiB PDF
  showed it for 25.2 s and then succeeded. After the fix the same 37 MB book
  completed end to end; a stalled attempt is reminted after 12 s and the worst
  case is bounded (12 s per header attempt × 5 hosts × 2 passes, 30 s mid-body
  stall), instead of 120 s × 5 × 3.
- **Honest failover.** A stalled mirror shows *Trying another mirror…* and ends
  in a typed reason (`truncated_file`, `mirror_failed`, `offline`) within a
  bounded walk, not after 240 s.

## Spine

- **Chroma-ring window pre-ranker.** Among the 24 repair candidates, score the
  CIELAB chroma standard deviation in a 5 px ring around the removal mask. This
  is a cheap CPU feature: no extra model run. On 0.1.21 the UK *Ready Player One*
  picked the crane column with the orange MI-GAN blob; the pre-ranker puts the
  clean bus/container column first and the blob is gone.
- **The rule is deliberately conservative.** The old spread gate
  (`median − min > 1.5`) alone is not evidence of a better window. A switch now
  also requires: the winner beats the incumbent by at least **2.0** ring-chroma
  std; the winner's ring is at most **5.0** (the clean RPO windows measure
  4.34–4.77, the blob windows 6.76–7.20); the candidate spread is at most
  **5.0** (a wild outlier is not representative); and the incumbent is at least
  **0.9 × median** (it is not already in the low tail). On the 30-jacket
  calibration the spread gate fired on 6 and the full rule re-ranked **one**:
  Ready Player One UK. That is the honest outcome; the mechanism is a safe
  window prior, not a general fix.
- **Typographic / paper board.** A jacket with almost no art behind the letters
  now gets a printed-paper board in its own dominant colour instead of a flat
  slab or a MI-GAN blob. Two measured gates: `all-type` (window coverage >
  0.60 and unmasked luma std < 30) for the US red *Ready Player One*, and `slab`
  (coverage > 0.25 and unmasked luma std < 15) for *Sapiens* and *Atomic
  Habits*. The board adds a 4.5% head-to-tail ramp, low-frequency mottle, a 5%
  vignette and fine grain, costs under 10 ms and skips MI-GAN entirely.
- **1984 is not a board.** Our integrated crop keeps structured border/chair
  art (strip luma std 54.9, edge 0.29, unmasked luma std 53.4); replacing it
  with a board would discard art. The popular-ten preview expected a slab, but
  the 0.1.22 engine does not produce one for this window.

## Calibration (30 jackets, host)

| Outcome | Count |
|---|---:|
| Spread gate fired | 6 / 30 |
| Strict rule re-ranked | 1 / 30 (Ready Player One UK) |
| Paper board | 2 / 30 (Ready Player One US red, Sapiens) |
| Residual OCR on final strip | 0 / 30 |
| Cloth fallback caused by the new rule | 0 |

The six trigger cases were To Kill a Mockingbird (17.89 spread), Project Hail
Mary (15.65), Normal People (8.29), It (2.55), Ready Player One UK (2.47) and
The Girl with the Dragon Tattoo (1.98). Only RPO UK passed the full margin,
good-winner, spread-cap and incumbent tests; the others stayed on the incumbent
window. The Shadow Friend (spread 0.04) was the known regression case and did
not move.

Popular ten (research set, same engine):

| Book | 0.1.22 | Note |
|---|---|---|
| Dune | crop / pass | clean |
| The Hobbit | crop / pass | clean |
| 1984 | inpaint / review | structured border/chair art kept; no board |
| The Great Gatsby | crop / pass | clean |
| Harry Potter and the Philosopher's Stone | crop / pass | clean |
| Project Hail Mary | inpaint / pass | spread gate fired; strict rule did **not** switch |
| Sapiens | inpaint / review | `slab` paper board |
| Atomic Habits | inpaint / review | `slab` paper board |
| Normal People | inpaint / pass | clean |
| The Midnight Library | inpaint / pass | spread gate fired; strict rule did **not** switch |

No popular-ten strip regressed visually and no readable cover text remained.
The cost of the pre-ranker is 0.04–0.13 s host per inpaint book (24 windows,
one Lab pass and a ring pass); the paper board removes a MI-GAN run for the slab
class. Full tables: `.scratch/spine-rerank/calibration.csv` and
`popular10.csv`.

## Regeneration

The spine pipeline and policy versions are now **4**. Every cached spine
artifact is ignored once, so the first launch after updating shows
**Preparing spines** and rebuilds each book once. No user action is needed; the
queue is pausable from the progress chip. Schema 8 migrates in place.

## Verification

| Check | Result |
|---|---|
| Spine crate `cargo test` | TBD |
| Core `cargo test` | TBD |
| `npm run build` / `check:contract` / `check:docs` / `check:structure` | TBD |
| `./scripts/check.sh` (fast gate) | TBD |
| Full Playwright suite (2 workers) | TBD |
| `./scripts/release-check.sh` | TBD |

APK: `PocketLibrary-0.1.22.apk` · TBD bytes · SHA-256 `TBD`.
