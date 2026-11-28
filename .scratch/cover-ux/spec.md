# PocketLibrary — Change-cover flow, and the "Find covers" failure

Status: approved (Direction A) — implemented on `feat/cover-ux`
Tracker: local `.scratch/cover-ux/`
Worktree: `../PocketLibrary-cover-ux` (`feat/cover-ux`, from `f49a6b6`)
Decision: [`docs/adr/0006-cover-chooser-lookup.md`](../../docs/adr/0006-cover-chooser-lookup.md)
Prototype: [`prototype/design/cover-chooser.html`](../../prototype/design/cover-chooser.html) ·
notes in [`prototype/design/cover-chooser.NOTES.md`](../../prototype/design/cover-chooser.NOTES.md)
Evidence: `.scratch/cover-ux/evidence/`

## Problem Statement

Two things are wrong with the same corner of the app.

**1. "Find covers" finds nothing for a book Open Library has jackets for.** The
reported book is *Everyone in My Family Has Killed Someone* by Benjamin
Stevenson. Its US and UK jackets differ, and Open Library lists
`covers.openlibrary.org` ids `13260574`, `13260309`, `14652554`, `15264016`,
`15105195` and `14831655` for it. The sheet answered "No online cover matched
this edition."

**2. The sheet is hard to read.** The jacket chosen at the top was repeated as
the first tile of a "Current" group, so the same image appeared twice. The
sheet was a long stack of four groups, each a horizontal scroller, with the
actions scattered inside the groups and the commit bar at the bottom. Nothing
said whether a search had found nothing, been refused, or found jackets it could
not use. The only way in was Edit → Cover; tapping the jacket on the Flip did
nothing, even though the affordance was styled for it.

## Root cause (Task A)

Reproduced end-to-end against the live Open Library through the real
`OpenLibraryProvider` and the real `EnrichmentService` (see
`evidence/search-probe-prefix.txt` and `evidence/search-probe-postfix.txt`).

The chooser's request is fine for six of the seven books on the shelf; the
seventh fails in **query construction**, and two more books fail in the same
layer for a different reason:

| Book | Provider answer before the fix | What dropped it |
|---|---|---|
| Everyone in My Family… (plain title) | 2 works, covers ok | — (works) |
| Everyone in My Family… `: The most gripping, twisty…` | 0 docs | the subtitle went into `title:` |
| Everyone in My Family… `(…, #1)` | 0 docs | the series parenthetical went into `title:` |
| Everyone in My Family… with an ISBN Open Library does not hold | `Unavailable { code: not_found }` | the ISBN was the only key tried |
| The Whisper Man / The Shadow Friend | 0 docs | `author:Alex North`; Open Library files him as Steve Mosby |
| The Collector, Needful Things, I Am Pilgrim, Ready Player One | covers ok | — |

Three separate defects, all in the same layer:

1. **The raw display title was sent to Open Library's `title:` search field.**
   `normalise_title` already knew how to drop a subtitle and articles, but it is
   only used for confidence matching. A retailer subtitle (the UK jacket's
   "The most gripping, twisty murder mystery thriller of the year") or a series
   parenthetical ("(Everyone in My Family Has Killed Someone, #1)") makes the
   field match zero documents. This is the reported failure.
2. **An ISBN miss ended the search.** The provider tried `/isbn/{isbn}.json`,
   and a 404 became `Unavailable { code: "not_found" }` — even though the same
   book is findable by title and author under another edition. One key is not
   the book.
3. **The author was a hard requirement for the query.** Open Library indexes
   Alex North's two books under Steve Mosby; `title:… author:Alex North`
   matches nothing.

Two further honesty defects made the failure undiagnosable from the UI:

4. **A rejected jacket looked like no jacket.** `lookup_cover_candidates` did
   `let Ok(fetched) = … else { continue }`, then answered `NoMatch { reason:
   "no_cover" }` whenever nothing survived. "Open Library knows this book but
   lists no jacket" and "three jackets came back and none was usable" are
   different sentences the reader deserves.
5. **A cancelled search said nothing at all.** `CoverLookupOutcome::Cancelled`
   has no branch in the old `findCovers`, so when an automatic enrichment
   lookup (started 520 ms after the Flip opens whenever the book has a gap)
   bumped the shared generation counter mid-request, the spinner stopped and
   *nothing* happened — no jackets, no notice, no error. This is book-specific
   in practice: this book's only jacket is 223 × 346, below the strict
   `validate_online` gate (300 × 450), so automatic enrichment can never fill
   its gap and re-runs on every open.

### Measured result for the reported book

`Everyone in My Family Has Killed Someone`, no ISBN, title as a retailer would
name the UK edition
(`…: The most gripping, twisty murder mystery thriller of the year`). Before:
`NoMatch { reason: "no_cover" }`. After, four jackets from the live service:

| # | Cover id | Jacket | Warning |
|---|---|---|---|
| 1 | `13260574` | US Mariner (the work cover) | 223 × 346, soft |
| 2 | `15105195` | German Ullstein | — |
| 3 | `14652554` | UK HarperCollins | — |
| 4 | `13260309` | US alternate | 223 × 346, soft |

`15264016` (UK Penguin) and `14831655` (Portuguese ASA) sit beyond the
four-jacket cap. The same four come back for the plain title, the series
parenthetical and an ISBN Open Library does not hold
(`evidence/search-probe-postfix.txt`). The 223 × 346 work jacket is below the
automatic gate (300 × 450), which is why this book never filled its cover gap by
itself.

## Solution

### Rust (Task A)

- `provider.rs::search_title` cuts a subtitle after `:`/`：`/`—` and a series
  parenthetical, only when what remains is still a title (mirrors
  `normalise_title`), and is used for the `title:` field only. The candidate's
  own title is untouched.
- An ISBN or edition-key 404 now falls through to the title-and-author search.
  If there is no title to fall back on, the key's own miss is still reported.
- If `title + author` returns nothing, retry `title` alone and keep only records
  whose title still agrees (`title_similarity >= 0.7`), so a pen name does not
  fill the grid with other books that share a word. Automatic enrichment is
  unaffected: confidence still requires an author match, so a title-only
  fallback can never auto-apply a jacket.
- The chooser also asks for the matched work's *edition* jackets
  (`/works/…/editions.json`, one request), so the UK and US jackets of the same
  novel are both on the table instead of just the work cover. This is behind
  `LookupRequest::include_edition_covers`, which only the chooser sets:
  automatic enrichment must not swap in another edition's jacket. The four-cover
  cap still bounds the download work.
- The chooser now reports *which* nothing: `no_result` (no records),
  `no_cover` (records, no cover keys), `covers_rejected` (fetched and unusable),
  `covers_unavailable` (listed, none downloaded). Rejections are logged.
- The chooser has its own generation counter (`cover_generations`), so an
  automatic lookup cannot cancel the reader's explicit search. `cancel()` still
  bumps both, so closing the sheet drops its work.
- Cover candidate `detail` is now edition-first (`year · publisher · authors`),
  because that is what tells two jackets of the same book apart in the grid.

### Web (Task B)

One sheet, one jacket, one grid. Recommended direction A of the prototype
(see the notes for direction B and why it loses).

- **Entry points:** the jacket on the Flip (a real button, `detail-change-cover`)
  and Edit → Cover (`edit-change-cover`, plus the jacket art). Both mount the
  same `CoverChooser`.
- **Hero:** exactly one large jacket — the selected one, or the current one with
  a "Current jacket" label. When the selection differs, a 28 px "Now" thumbnail
  of the current jacket appears beside the edition line: a deliberate
  before/after pair, not a second preview. The warning for a low-resolution or
  landscape jacket sits with the hero, not in the footer.
- **Actions:** `Find covers` (primary until results exist, then quiet
  `Find more jackets`), `From device`, `Original`/`Generated plate` (disabled
  when the original is already in use).
- **Results:** "From Open Library · 4 found", a grid of jacket thumbnails —
  three across at 390, two at ≤359 — each with its edition line, a "Current"
  badge when the found bytes are the jacket in use, and a "Soft on a large
  screen" flag. No horizontal scrolling at 390, 360 or 320.
- **States:** loading skeleton; `no_result` / `no_cover` / `covers_rejected` /
  `covers_unavailable` each with their own sentence; offline / rate-limited /
  timeout with the provider's message; interrupted search; every failure has
  `Try again`.
- **Commit:** the footer appears only when a jacket other than the current one
  is selected. It carries the acknowledgement checkbox when needed and disables
  `Use this jacket` until it is ticked. `Cancel` clears the selection and
  returns the hero to the current jacket.
- **Reset:** `Original` writes immediately (as before), closes the sheet, and
  re-prepares the spine.
- **After applying:** `onChanged(detail)` updates the Flip, the spine queue gets
  the book, and Edit shows the new jacket plus "Cover chosen by you".
- **Accessibility:** `role="dialog" aria-modal="true"` labelled by its heading,
  focus moved to the close control on open, Tab trapped inside the sheet,
  Escape/scrim/visible close all use the one `useLayerExit` path, every control
  is at least 44 px, tiles are `aria-pressed` with descriptive labels, failures
  are `role="alert"`, empty states `role="status"`.

## Design directions

Prototyped before implementing, with real jackets of the reported book at 390
and 320 CSS px, DPR 2. Full notes and screenshot inventory:
[`prototype/design/cover-chooser.NOTES.md`](../../prototype/design/cover-chooser.NOTES.md).

| | A — one sheet (chosen) | B — stepped sheet |
|---|---|---|
| Shape | hero jacket + actions + grid in one scroll | current jacket → grid → full-bleed preview |
| Duplicate risk | none: the hero is the only preview; a 28 px "Now" thumb appears only while comparing | none |
| Found jackets | visible on open of the sheet after a search, count in the header | behind a `Find covers` tap that also means "ask again" |
| Taps to apply | 2 (tile, use) | 3 (find, tile, use) |
| Current jacket while browsing | stays in view | leaves the screen |
| States | skeletons and four distinct empty/error sentences in place | same copy, but split across two steps |
| Best for | four candidates and a one-off decision | a gallery of dozens |

Direction A was approved. Direction B remains in the lab for reference.

## Out of scope

- Cropping, filters, bulk cover replacement, writing bytes into the book file.
- More than four online candidates per search (`MAX_REVIEW_CANDIDATES`).
- Expanding *every* search result into its editions: only the first matched
  work is expanded, because each cover fetch is paced at three seconds and
  `MAX_REVIEW_CANDIDATES` is four. A second work's editions would push the sheet
  past half a minute.
- Per-cover edition metadata: an edition jacket is labelled with the matched
  work's edition line, because `ProviderCandidate` carries one publisher and
  year. The grid hides that line when all jackets share it, so four jackets of
  one work read as four jackets, not four copies of one record.

## Testing Decisions

- Provider seam (`core/tests/cover_lookup.rs`, fake HTTP server): subtitle and
  series-title queries, ISBN 404 fallback, title-only fallback with the
  noise filter, and edition-cover expansion (order, de-duplication, and a
  missing edition list leaving the work jacket).
- Service seam (`core/tests/enrichment.rs`, fake provider): `covers_rejected`,
  `no_cover`, `no_result`; an automatic lookup cannot cancel a cover search; a
  closed sheet still cancels its search.
- Web (`tests/e2e/metadata-gaps.spec.ts`): both entry points, no duplicate
  preview, the found count, state copy for each failure, the acknowledgement
  gate, the "current" badge, 44 px targets, and no horizontal overflow at 390,
  360 and 320.

## Test counts at approval

- `cargo test --manifest-path core/Cargo.toml` — all suites green; the two
  touched ones are `cover_lookup` (10 provider tests) and `enrichment`
  (34 service tests).
- `cargo clippy --all-targets -D warnings` and `cargo fmt --check` — clean.
- `npx tsc --noEmit`, `npm run build`, `node scripts/check-docs.mjs` — clean.
- `npx playwright test` (full) — 293 passed; the only failures in that run were
  this worktree's port numbers and one backup flake, all re-run green.
  `metadata-gaps` (21 tests, the cover sheet) passed on every re-run, as did the
  fast subset (51).

## Evidence

| File | What |
|---|---|
| `evidence/search-probe-prefix.txt` | Live Open Library, replica of the old provider logic, all seven books |
| `evidence/search-probe-postfix.txt` | Live Open Library, real provider through the real service path, after the fix |
| `evidence/a-390-*.png`, `evidence/a-320-*.png` | Direction A: loaded, selected, ack, same-jacket, loading, empty, rejected, offline |
| `evidence/b-step{1,2,3}-*.png` | Direction B: current jacket, grid, full-bleed preview |
| `evidence/app/*.png` | The shipped sheet in the real app via the platform mock, real jackets, 390 and 320 |
