# PocketLibrary 0.4.1 release notes

You can now check what a word means without leaving the page you are
reading. Select one unfamiliar word, tap Define, and the meaning opens
right there, with the sentence it came from still in view.

## What you'll see

- **Look a word up in place.** Long-press one word while reading and
  choose Define. You get a plain English description of the word, its
  different meanings grouped by how it is used, and examples where there
  are any. It is a description, never a one-word translation.
- **It works with no connection.** A dictionary is built into the app, so
  lookups work in airplane mode. A word it has never seen is looked up
  online when you are connected, then remembered for next time.
- **The sentence stays with you.** The sheet shows the sentence the word
  came from, so you can pick the meaning that fits. Only the single word
  is ever sent anywhere; your book's text stays on your phone.
- **Listening waits for you.** Opening a definition pauses the narration
  if it is playing. Close the sheet and press play when you are ready;
  nothing resumes on its own.

## Before you update

It installs over 0.4.0 with the same signing key. Your library, shelves,
labels, reading progress and folder access stay exactly as they are.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying which book and
word you looked up and whether you were listening at the time.

## Why it happened

An unknown word used to mean leaving the book, finding a dictionary
somewhere else, and then finding your place again. The app now carries a
compact English dictionary built from Open English WordNet and Simple
English Wiktionary, so the common case answers instantly and offline.
Words the built-in dictionary does not contain are fetched from an online
dictionary and saved, which keeps the app small while still covering
rare and modern words. Selecting a phrase leaves Define unavailable, so
the answer is always about the one word you tapped.

## Numbers

- Version 0.4.1 (versionCode 4001), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.4.1.apk` · 159,306,985 bytes
- SHA-256 `5ef9afc8275439ef901adfc50b9e8337e574842bc58381d9cab849a2e72eaf8f`
