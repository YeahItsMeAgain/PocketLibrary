# 03: The position survives the phone

**What to build:** Kill the app mid-chapter, reopen it, and it resumes within a
few seconds of where you stopped — because the service wrote the Position, not
the page. Reaching the end marks the Book finished, wearing the same gold head
ribbon as a text Book.

**Blocked by:** 02

**Status:** ready-for-agent

- [x] The service writes the Position as it plays, and what is stored is the listener's, not the page's.
- [x] Killing the app mid-chapter and reopening resumes within a few seconds of the last played moment.
- [x] Reaching the end marks the Book finished, shown by the gold head ribbon.
- [x] A Book stores one Position; whichever side moved last is the side that is remembered.
- [x] A seek immediately before a kill is not lost.

## Comments

Implemented on `feat/audiobooks`. The native service reports position once a
second by JNI; the shell writes it to the same `reading_state` row the reader
uses, tagged `audio:<ms>` so a restart can tell a listening position from a
reader's, and throttles the tick writes to one every two seconds. Pause, start
and seek write before the command answers, so a seek immediately before a kill
is durable. When the service reports `ended`, the shell sets the Book `finished`
through the same status a text Book wears; the wall's new `finished` signal
reloads the gold ribbon, and a WebView that was suspended catches up on
`visibilitychange` by asking the service rather than trusting the last event.

After a process kill `AudioService.latest` is idle, but `playback_state` falls
back to the last `audio:` row: the mini-bar reopens paused there, and Play asks
Kotlin whether it can resume before deciding, so a cold service is given a URI
and the stored millisecond rather than a bogus resume. Core gains
`audio_position`/`last_audio_position` and a host test
(`core/tests/playback_position.rs`, 2 pass). The browser mock persists the same
facts in `localStorage`; `tests/e2e/listen.spec.ts` reloads the page to prove
the seek survives, that the end is finished and wears the ribbon, and that each
Book keeps its own position.

`cargo check --release --target aarch64-linux-android` passes. Kill-and-reopen,
screen-off ticks and a real `ended` still need the device pass in
`docs/device-checklist.md`; the host has no emulator or attached device.
