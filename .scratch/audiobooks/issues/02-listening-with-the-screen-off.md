# 02: Listening with the screen off

**What to build:** Press play on an Audiobook and hear it. It keeps playing with
the screen off and the app in the background, and the lock screen and
notification offer play, pause and skip. This is the ticket where the native
playback service lands.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] Play from the Flip starts audio; pause and resume respond within a beat.
- [ ] Audio continues with the screen off and with the app backgrounded, for at least ten minutes on a real device.
- [ ] The media notification and lock screen show jacket, title and author, and their play/pause and skip controls work.
- [ ] Audio focus is respected: another app taking focus pauses playback, and playback resumes when focus is given back.
- [ ] Force-stopping the app stops playback cleanly, and deleting the Book stops it too.
- [ ] A device checklist entry records the screen-off run, the lock-screen controls and battery over half an hour.
