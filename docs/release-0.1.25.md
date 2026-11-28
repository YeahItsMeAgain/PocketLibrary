# PocketLibrary 0.1.25 release notes

Books now stay exactly as they look. Reshelve one and it keeps its width,
colour and lettering, and on a touchscreen you can drag it straight to another
shelf without circling first.

## What you'll see

- Move a book and nothing changes: same spine, colour and lettering. Before, a
  move could make it taller, thinner or a different shade.
- Drag a book straight down onto the shelf below on a phone. Before, the lift
  only worked if you moved sideways first; a plain downward drag scrolled the
  wall and dropped it back.
- Narrow and short titles are readable again instead of shrinking beside their
  neighbours. *Found*, *The Asylum* and *The Whisper Man* grow to the shelf's
  rhythm; *Dune* stays tight and centred.
- **Settings → Sources** has a new switch, **Also search Memory of the World**.
  It is off until you turn it on; then search asks that catalogue too.
- Books downloaded from Memory of the World now land as books instead of an
  ads-page error.

## Before you update

The first launch may settle every book into its final binding once, because the
look is now tied to the book rather than its slot. After that, moving changes
nothing. Your library, labels, progress and folder access are untouched, with
no spine rebuild.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, or screenshot the book and
its shelf. A move that still changes a book's appearance is the most useful
report.

## Why it happened

Each book's binding was chosen by hashing the book together with its slot
number. That was meant to vary the shelf, but it also meant the hash changed
whenever the book moved, so width, height, lean, palette and type size all
followed the new slot. The slot is no longer part of the hash.

The touch lift added `touch-action: none` after the long press, but a browser
fixes a touch gesture's `touch-action` when the finger goes down. A straight
downward drag was therefore treated as a page scroll and cancelled; a sideways
spin escaped it. A non-passive `touchmove` now stops the scroll only after the
lift, so a normal swipe still scrolls the wall.

Narrow spines used to cap type at 34% of the width with a 7px floor, and a
title under half the run never grew. Type now uses 44% of the width with a
9.6px floor, and a short title grows to the shelf's glyph size without spreading
its letters.

## Numbers

- Version 0.1.25 (versionCode 1025), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.25.apk` · 68,318,985 bytes
- SHA-256 `03300e950ee7ce970c1f1bb616d6699657275dfec3e2882d85d7534028184905`
- Spine pipeline 5 and schema 8 unchanged, so no spine rebuild on update
