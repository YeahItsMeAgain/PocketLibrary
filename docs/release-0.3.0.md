# PocketLibrary 0.3.0 release notes

Follow is in. Pair an EPUB with its recording, press play, and open the book:
the page moves to the sentence being spoken and lights it while it is spoken.
Underneath, MP3 seeking is fixed at the root — resuming and skipping now land
where the player's clock says they do.

## What you'll see

- **Follow.** The reading page follows the voice. Turning Follow off in the
  listen bar gives you the page back and puts the light out; scrolling the
  page yourself does the same, and tapping a sentence asks the voice to meet
  you there.
- **The alignment model installs itself.** It ships inside the app and is
  copied over on first use. No download, no settings step.
- **MP3 seeks land on the heard sentence.** Some MP3 files carry a header
  table that does not describe the audio that follows it, and the player used
  to trust it — seeks could land tens of seconds from the clock. The player
  now measures the file's own frames and seeks by those instead.

## Before you update

It installs over 0.2.0 with the same signing key. Your library, labels,
reading progress and folder access stay. The first time Follow aligns a book
it writes about 95 MB of model into the app's own storage, once.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying whether you were
listening or reading. For a narration, include the Book's title.

## Numbers

- Version 0.3.0 (versionCode 3000), Android 8.0+, arm64-v8a
