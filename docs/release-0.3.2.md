# PocketLibrary 0.3.2 release notes

Search at the front desk is working properly again. Libgen had started turning
the app away before it ever saw a results page, so books that are plainly
there, Mimic by Daniel Cole for instance, could not be found. This release
fixes that.

## What you'll see

- **Libgen answers again.** Searching by title and author brings back the
  books Libgen holds, English editions included. The desk should feel the way
  it used to feel.
- Nothing else changes. Your library, labels and settings stay as they are.

## Before you update

It installs over 0.3.1 with the same signing key.

## If something looks wrong

Search for the book again, then open **Settings → Diagnostics** and share the
log, saying which title and author you asked for.

## Why it happened

PocketLibrary asks Libgen with requests dressed up as a Chrome browser.
Libgen's front door had started turning away the browser identity the app was
sending, answering with a placeholder page instead of search results. The app
read that as every mirror failing and carried on without Libgen. The app now
presents itself as Chrome on Windows, which Libgen accepts, and the results
come back.

## Numbers

- Version 0.3.2 (versionCode 3002), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.3.2.apk` · 148,764,352 bytes
- SHA-256 `3fa1e034636b0b63946e123c636904026a0e770d74e254b37627e09cbd8912a4`
