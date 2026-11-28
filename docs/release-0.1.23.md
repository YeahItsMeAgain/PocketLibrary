# PocketLibrary 0.1.23 release notes

Ready Player One's spine is clean now. The big orange letter outline stuck in
the artwork is gone.

## What you'll see

- Ready Player One shows plain artwork under the title, no ghost letters.
- Dune, It, 1984 and Emma read normally again. The last release stopped them
  spreading out, but it also made some longer titles stop filling the spine;
  that is fixed too.
- The first launch after updating says **Preparing spines** and rebuilds each
  book once.

## Before you update

It installs straight over 0.1.22. Same signing key, same database, your library
keeps everything.

## If something looks wrong

Open the book, then **Edit → Spine**. It tells you what the engine did with that
cover. Screenshot that and the spine, and send both.

## Why it happened

Your copy is the US movie-tie-in paperback, not the UK jacket the earlier fix
was tested on. On that cover the letter detector could not see the word `ONE`:
it scored 1–2% where `READY` and `PLAYER` scored 17–23%. So two thirds of the
title got cleaned and the rest got a window cropped straight through it. The
final check could not tell that leftover was text either, which is why it
reported everything as fine.

The fix runs one extra detection pass on the colour channel and applies it only
inside the area being repaired, so the words go and the artwork around them
stays.

## Numbers

- Version 0.1.23 (versionCode 1023), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.1.23.apk` · 68,222,757 bytes
- SHA-256 `80d2d9ca96f2a43f09691e4df49ec31e43402c29202c6782d70f6b4dfde531cd`
- Spine pipeline version 5, so every cached spine is rebuilt once
