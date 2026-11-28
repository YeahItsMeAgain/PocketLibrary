# PocketLibrary 0.1.24 release notes

Spines read properly again, and the app now notices when a book address goes
dark instead of quietly leaning on it.

## What you'll see

- A medium title like *Rock Paper Scissors* fills the spine again instead of
  stopping halfway down it.
- Short titles stay tight and centred: *Dune*, *It*, *1984*, *Emma*.
- On cover-art spines the type grows just enough to match its neighbours;
  Cloth and Typography spines keep the centred block they had.
- Search keeps working when a book address dies: the app checks which Libgen
  addresses are alive, remembers them for a few hours, and shows them under
  **Settings → Sources**.
- If that check fails, or the service behind it is down, search still uses the
  addresses that ship with the app. Nothing to do, nothing to fix.

## Before you update

It installs straight over 0.1.23: same signing key, same library, no rebuild of
your spines this time.

## If something looks wrong

**Settings → Sources** shows when the app last checked and what it found. If
search looks stuck, screenshot that panel and the search result, and send both.

## Why it happened

Two separate faults.

The shelf: a title that was shorter than the spine had its letters tracked out
to fill the space, up to a limit. When the limit fell short, some titles
stopped well above the foot, and short ones got spread out like `D u n e`. The
fix measures the run and, on cover-art spines only, grows the type just enough
to reach the same rhythm as the book next to it.

Search: the app shipped a fixed list of Libgen addresses. Those addresses move
and die, so a dead one stayed in the list and slowed every search down until
the next release. The app now reads a public status feed for those addresses,
keeps only the ones that answer over HTTPS and are not behind a challenge,
and adds them to the built-in list. It never removes the built-in list, so a
bad or missing feed costs nothing.

## Numbers

- Version 0.1.24 (versionCode 1024), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.24.apk` · 68,257,717 bytes
- SHA-256 `c44f00ac632af577cdc1ffd384d5ee31ac4cf8ca386ba0ed74c40b6147ad9053`
- Spine pipeline 5 and schema 8 unchanged, so no spine rebuild on update
