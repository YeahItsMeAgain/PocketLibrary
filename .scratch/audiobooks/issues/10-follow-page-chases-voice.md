# 10: Follow — the page chases the voice

**What to build:** In the reader of a paired Book, the sentence being spoken is
lit and kept in view; scrolling stops the chasing without moving the audio;
tapping a sentence moves the voice to it.

**Blocked by:** 09, 03

**Status:** ready-for-agent

- [ ] With an alignment, the reader lights the spoken sentence and keeps it in view as playback advances.
- [ ] Scrolling turns Follow off and stops the page chasing; it never seeks the audio.
- [ ] Tapping a sentence seeks the audio to that sentence's start and turns Follow back on.
- [ ] A seek or chapter jump from the Listen view is reflected in the lit sentence while the reader is open.
- [ ] Before an alignment exists, Follow is off with a plain explanation and the job's state.
- [ ] Follow's state is per Book and survives leaving and returning to the reader.
