# PocketLibrary 0.2.0 release notes

PocketLibrary reads audiobooks now. Pair an EPUB with its recording and the
shelf, the Flip and the reading page all know they belong together: you can
listen from the Flip, jump between reading and listening, and your place is one
place rather than two.

One part of it is not in this release: **Follow**, which moves the reading page
to keep up with the voice. It is built, tested and switched off. Why, further
down.

## What you'll see

- **Listen to a Book.** A Book with a paired recording gets a Listen button in
  the Flip and a player that keeps playing with the screen off, through a
  notification, and across app restarts.
- **One Place.** Your reading position and your listening position are the same
  thing, so opening the reader where you stopped listening puts you on the right
  page, and vice versa.
- **Pair a recording with a Book.** A folder of MP3s, a single MP3, or an M4B is
  one narration; its chapters, speed and sleep timer work as you would expect.
  A moved or renamed recording can be relinked without pairing it again.
- **Find a recording you don't own.** Search AudiobookBay from the Front Desk,
  pick a result, and watch the download in a first-class Downloads manager, with
  the torrent kept alive while the screen is off.
- **Chapters, speed (0.5×–3×) and a sleep timer**, in the listening room and on
  the notification.

## Not in this release: Follow

Follow is the feature where the reading page scrolls itself to the sentence
being spoken. It works in the harness and it is not reliable enough on a phone:
the page does not consistently move to the sentence being said, in both
directions, and I could not reproduce the cause on a host. A page that lights
the wrong sentence actively misleads you about what you are hearing, and it is
worse than a page that does not move at all, so 0.2.0 ships without it.

What is gated is the page-following only. Listening, pairing, chapters, speed,
the sleep timer, the one Place, downloads and search are all live, and the
alignment map that Follow would use is simply not produced — there is no point
burning the phone's battery transcribing ten-minute windows for a feature you
cannot see.

The code, the tests and the measurements are all still here; a later version
turns it back on once the page genuinely tracks the voice.

## Before you update

It installs over 0.1.31 with the same signing key. Your library, labels, reading
progress and folder access stay. Books get a one-off metadata pass the first time
they are opened; no spine rebuild.

A Book that was paired while Follow existed keeps its map on disk. It is not used
by 0.2.0 and it costs nothing.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, and say what you were doing —
listening, reading, or switching between them. For anything about a narration,
the Book's title is the most useful thing to include.

## Numbers

- Version 0.2.0 (versionCode 2000000), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.2.0.apk` · 148,393,180 bytes
- SHA-256 `df70119020f9cb5f2bda595d37b8c6a49fd77172bacd30b8d27cea6e3a194874`
