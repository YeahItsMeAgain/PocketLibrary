# PocketLibrary 0.4.6 release notes

This update fixes two things you may have run into: your own photos now
load into framed pictures, and no book hangs over the edge of its shelf
any more.

## What you'll see

- **Your photos work in frames.** Choosing one of your own pictures for
  a framed photo now works with the formats phones actually save,
  including HEIC, the format many cameras default to, instead of telling
  you the picture could not be read.
- **Books stay on the shelf.** A shelf your books had outgrown is tidied
  automatically: the books at the end move onto a new shelf right after
  it, in the same order, so nothing hangs past the shelf's edge or
  disappears off the side.
- **Restoring an older backup is safe again.** If you restore a backup
  made before this fix, the same tidying happens during the restore, so
  shelves cannot come back wider than the case.

## Before you update

Install over your current version as usual. Your library, progress and
settings are untouched. If a shelf was wider than the case, it becomes
two shelves in the same place, with the same books in the same order,
and decorations standing next to a moved book move with it. Nothing is
deleted.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying whether a
photo would not load (and what kind of photo it was) or which shelf a
book hangs over.

## Why it happened

The picture picker asked the screen itself to decode your photo, and
some phone screens simply refuse HEIC files, even though the phone
reads them everywhere else. The app now hands those files to the
phone's own photo decoders, which accept every format the gallery
holds, and shrinks the result before framing it.

Shelves were measured in the prototype's drawing units, about twice
the width of the real case, and new books were packed against that
larger measure. The tail of a full shelf therefore painted past the
frame and was clipped away. Shelves are now measured against the case
you actually see, and older shelves that are already too wide are
split where they stand: piles stay in one piece and decorations stay
next to their books.

## Numbers

- Version 0.4.6 (versionCode 4006), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.4.6.apk` · 36,233,239 bytes
- SHA-256 `ceee599665e7a9385894c8703ab653ace4088abe0931c2c4b93c15535352a08c`
