# PocketLibrary 0.3.1 release notes

Some books could not be found by searching for them, even though they were
there to be found. Searching for Mimic by Daniel Cole, for example, offered a
different book in French instead of the English one you asked for. That is
fixed in this release.

## What you'll see

- **Search finds the book you named.** If the first results that come back are
  a different edition, a translation say, PocketLibrary now keeps looking and
  offers the book whose title and author you actually typed.
- Nothing else changes. Your library, labels and settings stay as they are.

## Before you update

It installs over 0.3.0 with the same signing key.

## If something looks wrong

Search for the book again, then open **Settings → Diagnostics** and share the
log, saying which title and author you asked for.

## Why it happened

PocketLibrary first asks Open Library for a book's ISBN numbers, then asks
Libgen for files carrying those numbers. Libgen's French edition of Mimic,
called Pietà, also lists the English book's ISBN numbers, so its French files
answered first and the search stopped there. Now a page of results only counts
when one of them actually is the book you named. If none is, PocketLibrary asks
Libgen directly for the title and author, which finds the English files.

## Numbers

- Version 0.3.1 (versionCode 3001), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.3.1.apk` · 148,758,900 bytes
- SHA-256 `193156461259732bb5b3d03b96728b0bf8ffc411a61aa002762b43a37903f407`
