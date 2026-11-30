# PocketLibrary 0.1.29 release notes

Searching for a book now starts with the book, not with whichever translation
was uploaded first. A title search for *Dune* opens on Frank Herbert's novel in
English instead of French and Italian editions and unrelated files.

## What you'll see

- A title or author search leads with that book's editions. The original work
  comes before translations, sequels and books whose title merely contains the
  same word.
- The language, format and year filters now narrow the right set of editions.
- An ISBN or MD5 search is unchanged. If the matching service cannot answer, the
  desk falls back to the old search instead of failing.

## Before you update

It installs over 0.1.28 with the same signing key. Your library, labels,
reading progress and folder access stay. There is no spine rebuild this time.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, and include the words you
searched plus the language and format you chose. A search that still opens on
the wrong book is the most useful report.

## Why it happened

Libgen's search has no relevance order. `req=Dune` returns every row containing
the word in the database's own sequence, so the first page was French and
Italian translations and unrelated matches such as *Phra Ajaan Dune Atulo*. No
server-side sort value fixes that.

The desk now asks Open Library for the matching work and its edition ISBNs,
then asks Libgen for those ISBNs in one request (up to 50, OR-joined under
`columns[]=i`). It ranks the rows by title, author and the chosen language. If
Open Library is unreachable or the ISBN batch has no files, the old text search
runs.

## Numbers

- Version 0.1.29 (versionCode 1029), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.29.apk` · 68,329,469 bytes
- SHA-256 `b0c38fc87ef32dabf0eed5fd2443a7225fe9956f606a8ec63ba85f3becb8862b`
- Spine pipeline 7 and schema 8 unchanged; no spine rebuild
