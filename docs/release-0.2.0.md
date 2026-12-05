# PocketLibrary 0.2.0 release notes

PocketLibrary reads audiobooks now. Pair an EPUB with its recording and you can
listen from the Flip, jump between reading and listening, and keep one place
rather than two. Page-following is not in this release.

## What you'll see

- **Listen to a Book.** A paired Book gets a Listen button in the Flip and a
  player that keeps going with the screen off, through a notification, and
  across restarts.
- **One Place.** Reading position and listening position are the same thing, so
  opening either puts you where the other left off.
- **Pair a recording.** A folder of MP3s, a single MP3 or an M4B is one
  narration. A moved recording can be relinked without pairing again.
- **Find one you don't own.** Search AudiobookBay from the Front Desk; downloads
  have their own manager and survive the screen going off.
- **Chapters, speed (0.5×–3×) and a sleep timer**, in the room and on the
  notification.

## Not in this release: Follow

Follow scrolls the reading page to the sentence being spoken. It is built and
tested but not reliable enough on a phone — the page does not consistently move
to the sentence being said, in both directions — and a page that lights the wrong
sentence misleads you about what you are hearing. 0.2.0 ships without it.

Only page-following is withheld; everything above is live. The alignment map it
would use is not produced either — no point spending the battery on ten-minute
transcriptions for a feature you cannot see.

## Why it happened

Follow has been the hardest part of this work, and shipping it hopeful is how it
got this far. Two reports from a real session pinned it: the page 17 sentences
behind the voice in one place, and about 4 ahead in another. Both directions at
once rules out a simple clock error, and decoding the audio at the disputed
timestamps showed the alignment itself was correct — the reader's control of the
page is what fails.

The code, tests and measurements stay, and a later version turns it back on once
the page genuinely tracks the voice.

## Before you update

It installs over 0.1.31 with the same signing key. Your library, labels, reading
progress and folder access stay. No spine rebuild.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying whether you were
listening or reading. For a narration, include the Book's title.

## Numbers

- Version 0.2.0 (versionCode 2000000), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.2.0.apk` · 148,393,180 bytes
- SHA-256 `df70119020f9cb5f2bda595d37b8c6a49fd77172bacd30b8d27cea6e3a194874`
