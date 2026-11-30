# PocketLibrary 0.1.31 release notes

The shelf now looks lived-in. Some books tip onto taller neighbours, every
spine carries its own dust and age, and moving a book no longer makes the row
shake.

## What you'll see

- A few books lean onto a taller neighbour, at slightly different angles and in
  both directions. A book with nothing tall enough to rest on stays upright.
- Every spine has dust on its head, dirt where it meets the shelf, a dulled gold
  rule and a cover that has faded at its own rate. No two books look alike.
- Long-press a leaning book: it lifts upright under your finger, and the row
  parts and re-leans around the slot instead of straightening and shaking.
- A book keeps its width, colour and wear when you move it to another slot.
- The leans drop away on a narrow screen before any book is squeezed.

## Before you update

It installs over 0.1.30 with the same signing key. Your library, labels,
reading progress and folder access stay. There is no spine rebuild.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, and tell me how wide the
shelf looked on your phone. A screenshot of the row is the most useful report.

## Why it happened

The old shelf had a small lean seeded from each book's hash, and a leaned spine
could cross its neighbour, so the row was made fully upright. The upright row is
correct but flat.

The lean is now decided from the row as laid out: a book tips only onto a
neighbour at least 8px taller, at 4–8°, one lean per pair. The foot moves out by
the height times the sine of the angle, so the head rests on the neighbour
instead of crossing it. The space under the lifted foot is the lean's room.

Wear is derived from the binding, not the slot, so it never changes when a book
moves. The drag now animates with the Web Animations API: the old CSS transition
re-triggered on every preview and read as a shake.

## Numbers

- Version 0.1.31 (versionCode 1031), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.31.apk` · 68,331,149 bytes
- SHA-256 `8811d96e74b613a135e7a38d52424d58c352c169871bd1723f01731713d8fe98`
- Spine pipeline 7 and schema 8 unchanged; no spine rebuild
