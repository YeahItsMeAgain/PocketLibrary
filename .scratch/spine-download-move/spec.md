# Download spines and stable book size

**Status:** fixed, unreleased

## Problems

1. A book that finished downloading did not always get an automatic spine
   job. The book appeared on the shelf in its plain face and stayed there.
2. Moving a book changed the book's physical appearance: its spine width,
   height, lean, palette and type size all changed with its new slot.

## Root causes

### The first download poll swallowed in-flight completions

`src/App.tsx` polls `listDownloads()` and announced every row from the first
snapshot, including `queued` and `running` rows. When one of those downloads
completed later, its id was already in `announcedDownloads`, so the completion
was not treated as fresh and no `spineEnqueue` call was made. This hits a
download that was already in flight when the poller started, such as one
resumed after the app was backgrounded or the WebView reloaded.

The download worker itself never queued a spine; the only automatic enqueue
path was that UI poll.

### Placement was part of the spine's visual seed

`shelfSpineStyle()` hashed `book.slotIndex` together with the book identity.
The same book therefore produced a different style after a move, and the shelf
visibly resized and recoloured it. This was not a deliberate "different copy"
effect; a book should keep its physical appearance when it is reshelved.

## Fix

- The first poll now records only terminal rows (`completed`, `cancelled`,
  `failed`) as already seen. In-flight rows stay unseen, so their later
  completion is announced normally (`src/downloads/tracking.ts`).
- `DownloadSink` gained a `completed(book_id)` hook. The shell's sink queues
  that book's spine immediately when the download lands
  (`core/src/download.rs`, `src-tauri/src/lib.rs`). The UI poller remains for
  focus/refresh, and the queue dedupes the two paths.
- `shelfSpineStyle()` now hashes only the book identity. Width, height, lean,
  palette and font size survive a move (`src/library/spine.ts`).

## Verification

- `tests/e2e/ui-helpers.spec.ts` asserts that a running download is not marked
  announced, that its later completion is fresh, and that a book's spine style
  is identical at different shelf positions.
- `core/tests/downloads.rs` asserts that a landing calls the sink's completion
  hook exactly once with the landed book id.
- `tests/e2e/spine-queue.spec.ts` keeps the end-to-end "completed download is
  queued for preparation" check passing.
- `npm run build`, `cargo test -p pocketlibrary_core --test downloads` and the
  download/spine e2e checks pass.

## Files

- `src/App.tsx`
- `src/downloads/tracking.ts`
- `src/library/spine.ts`
- `core/src/download.rs`
- `core/tests/downloads.rs`
- `src-tauri/src/lib.rs`
- `tests/e2e/ui-helpers.spec.ts`
