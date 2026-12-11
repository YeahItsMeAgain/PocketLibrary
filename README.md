# PocketLibrary

[![Check](https://github.com/YeahItsMeAgain/PocketLibrary/actions/workflows/check.yml/badge.svg?branch=master)](https://github.com/YeahItsMeAgain/PocketLibrary/actions/workflows/check.yml)

An Android-only reading room for the EPUBs, PDFs and audiobooks you already own.
Point it at a folder, arrange the books on manual shelves, and read or listen in
place. No account, sync service, store or telemetry.

**Latest release 0.4.4** · `app.pocketlibrary` · Android 8.0+ (API 24, arm64-v8a)

## Features

- **Library in place.** Scans a chosen folder, extracts EPUB/PDF covers and
  metadata, and never copies the books into app storage.
- **Manual shelves.** Fixed furniture, hand-placed books, reusable coloured
  labels and unread/reading/finished cues. Filters dim books without moving them.
- **Reader.** EPUB with highlights, notes, bookmarks and position resume; PDF
  with fit-width, pinch zoom, outline and page jump.
- **Audiobooks.** Pair a recording with its EPUB: one shared position between
  reading and listening, chapters, speed, a sleep timer, and a player that keeps
  going with the screen off. Search and download recordings from the app.
- **Acquisition.** Libgen and Memory of the World search with a two-at-a-time
  download queue, progress, cancel, retry and mirror failover.
- **Backup.** Versioned metadata archive with merge-by-default restore and an
  explicit replace option.
- **Diagnostics.** Local rolling log and a one-tap share-sheet export.
- **Updates.** Signed APK updates from GitHub Releases, verified by SHA-256 and a
  version-bound minisign signature before Android's installer runs.

## Screenshots

<table>
  <tr>
    <td align="center" valign="top">
      <img src="docs/assets/wall.webp" width="180" alt="PocketLibrary wall with wooden shelves, spine labels and reading-status pips">
      <br><sub>The wall</sub>
    </td>
    <td align="center" valign="top">
      <img src="docs/assets/book-detail.webp" width="240" alt="Book detail sheet with cover, metadata and reading status">
      <br><sub>Book detail</sub>
    </td>
    <td align="center" valign="top">
      <img src="docs/assets/drawer.webp" width="240" alt="Navigation drawer open over the library wall">
      <br><sub>The drawer</sub>
    </td>
    <td align="center" valign="top">
      <img src="docs/assets/epub-reader.webp" width="240" alt="EPUB reader in the Paper theme">
      <br><sub>EPUB reader</sub>
    </td>
  </tr>
</table>

## Install

Download the signed APK from
[Releases](https://github.com/YeahItsMeAgain/PocketLibrary/releases/latest) and
sideload it:

```bash
adb install -r PocketLibrary-0.4.4.apk
```

The release is signed with `CN=PocketLibrary`. Installing over an earlier release
with the same key keeps the database, folder grant and settings. On first launch,
choose a normal subfolder such as `Documents/PocketLibrary`; Android will not
grant the storage root or `Download`.

APK: `PocketLibrary-0.4.4.apk` · 159,899,181 bytes · SHA-256
`8c8c7b742cb0624ed02832dcfd0b62c57cf9871d73d28c8989c2627b55037a88`.

## Development

Prerequisites and signing are in [`docs/build.md`](docs/build.md).

```bash
npm ci
cargo test --manifest-path core/Cargo.toml
npx tsc --noEmit
npm run build
npm run test:e2e

source scripts/android-env.sh
npm run tauri android build -- --apk --target aarch64 --ci
```

CI runs the fast gate (`./scripts/check.sh`); `./scripts/check.sh --help` lists
its stages. The full suite and APK build are opt-in (`./scripts/check.sh full`,
`./scripts/check.sh android`); the manual Android workflow builds an unsigned
debug APK when no release keystore is configured.

## Architecture

- **Tauri 2 + Rust shell** (`src-tauri/`) owns Android integration, thin
  commands and the WebView; **React 19 + Vite** (`src/`) renders the UI.
- **Headless Rust core** (`core/`) holds SQLite, scanning, metadata, covers,
  backup, downloads, diagnostics and update verification. It is testable without
  Tauri.
- **Spine engine** (`spine/`) renders shelf spine art on device and depends on
  neither the core nor the shell; see [`spine/README.md`](spine/README.md).
- **One platform seam.** `src/platform/` is the only native boundary: `types.ts`
  owns the wire contract, `tauri.ts` the real adapter and `mock/` the browser
  mock that Playwright and Vite dev run against.
- **Readers.** [foliate-js](src/vendor/foliate/) for EPUB, PDF.js for PDF.
- **Storage.** Books stay in the user-granted folder through the Android Storage
  Access Framework; BLAKE3 hashes identify them across rescans.

## Documentation

- [Release notes](docs/release-0.1.30.md) · [Diagnostics](docs/diagnostics.md) ·
  [Updates and signing](docs/updates.md) · [Build guide](docs/build.md)
- [Performance benchmark](docs/perf-shelf-benchmark.md) ·
  [Follow's highlight timing](docs/research/highlight-timing.md) ·
  [Architecture decisions](docs/adr/) · [Contributing](CONTRIBUTING.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

## Licence

MIT — see [`LICENSE`](LICENSE).
