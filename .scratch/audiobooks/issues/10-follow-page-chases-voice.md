# 10: Follow — the page chases the voice

**What to build:** In the reader of a paired Book, the sentence being spoken is
lit and kept in view; scrolling stops the chasing without moving the audio;
tapping a sentence moves the voice to it.

**Blocked by:** 09, 03

**Status:** ready-for-agent

- [x] With an alignment, the reader lights the spoken sentence and keeps it in view as playback advances.
- [x] Scrolling turns Follow off and stops the page chasing; it never seeks the audio.
- [x] Tapping a sentence seeks the audio to that sentence's start and turns Follow back on.
- [x] A seek or chapter jump from the Listen view is reflected in the lit sentence while the reader is open.
- [x] Before an alignment exists, Follow is off with a plain explanation and the job's state.
- [x] Follow's state is per Book and survives leaving and returning to the reader.

## Comments

Landed on `feat/audiobooks`. The reader reads the cached map through
`useAlignActivity`, lights the sentence with foliate's overlay, and chases it
with a guarded `goTo`. A user scroll (the renderer's own scroll event, because
foliate drops the relocate reason) turns Follow off without touching playback;
a centre-zone tap on a sentence maps the caret to the map's text, seeks and
re-enables. The preference is stored per Book. `tests/unit/follow.test.ts` pins
the transitions; `tests/e2e/follow.spec.ts` covers light, keep-in-view, scroll,
tap and the pre-alignment explanation. Device re-check still stands: overlay
sharpness, scroll-vs-chase on a real touch screen, and the 600 ms programmatic
scroll guard.
