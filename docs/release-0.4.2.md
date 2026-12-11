# PocketLibrary 0.4.2 release notes

This update fixes PocketLibrary closing straight away when you update from
0.3.x. Your library is kept safe and brought up to date, so you can open
the app normally again.

## What you'll see

- **Updates from 0.3.x open normally.** If the app closed on launch after
  updating to 0.4.0 or 0.4.1, this update repairs the upgrade and opens
  your library as it was.
- **Nothing is lost.** Your books, shelves, labels and reading progress
  stay exactly as they are; the update only finishes bringing the library
  up to date.
- **Your place is kept.** Folder access and settings are untouched, so
  there is nothing to set up again.

## Before you update

It installs over 0.4.0 or 0.4.1 with the same signing key. If the app
would not open, install this update over the top; you do not need to
uninstall or clear anything. If you are coming from 0.4.0, this also
includes the word lookup added in 0.4.1.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying which version
you updated from.

## Why it happened

A released 0.3.x library sits at schema 15 with no shelf tables, but the
0.4.0 upgrade steps only created `book_pose` below schema 9 and
`shelf_object` below schema 11, then altered and rebuilt them from
schema 17 onward. Every upgrade from a released build died inside that
upgrade on a missing table, so the app closed on launch before anything
could be drawn. This update instead looks at what tables and columns are
actually there: it creates what is missing, fills in what is missing,
and leaves the rest alone, converging on the same schema 20 with no
schema bump. Books, shelves, labels, reading state and shelf styling are
preserved, including partially upgraded libraries. The change was
verified on an affected 0.3.x phone: the library moved from schema 15
to 20 with its data intact.

## Numbers

- Version 0.4.2 (versionCode 4002), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.4.2.apk` · 159,893,709 bytes
- SHA-256 `4bb7255c5829eff5eddfb7840662241f5edb74557ac42365963c1cf7c35af516`
