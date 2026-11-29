# PocketLibrary 0.1.30 release notes

Memory of the World is now part of every search. The desk asks both it and
Libgen at once, so a book that only one of them carries still appears in the
same list, and there is no longer a switch to find or remember.

## What you'll see

- Results include Memory of the World editions without turning anything on.
  The ledger says it searched both catalogues.
- The old switch is gone from **Settings → Sources**. That page now just
  explains the second catalogue and shows the discovered Libgen domains.
- If Memory of the World is down, Libgen results still appear with a short
  note. ISBN and MD5 searches still go to Libgen only.
- The library shelf stays upright when you turn the phone to landscape.
- The shelf stays upright when you turn the phone to landscape.

## Before you update

It installs over 0.1.29 with the same signing key. Your library, labels,
reading progress and folder access stay. There is no spine rebuild this time.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, and mention the words you
searched. A search where Memory of the World's rows are missing is the most
useful report.

## Why it happened

Memory of the World used to be an opt-in switch, stored as a setting and read
on every search. That made the second catalogue invisible to anyone who never
opened Settings → Sources, and it left two search paths to keep in step.

The switch, its setting and the platform commands behind it are gone. Every
title or author search now runs both catalogues together, and the per-source
report still says which one answered. Identifier searches skip the second
catalogue because it has no ISBN or MD5 route.

## Numbers

- Version 0.1.30 (versionCode 1030), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.30.apk` · 68,325,501 bytes
- SHA-256 `15423d5c9641888f6ae7db1231354abeba40f22e269d912f2d5ac4ba6e3eafcc`
- Spine pipeline 7 and schema 8 unchanged; no spine rebuild
