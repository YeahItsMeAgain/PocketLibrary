# 05: Chapters, speed, sleep timer

**What to build:** The Listen view becomes usable for a forty-chapter book: a
chapter list with durations, tap to jump, skip by thirty seconds, speed control,
and a sleep timer that fires with the app in the background.

**Blocked by:** 04

**Status:** ready-for-agent

- [ ] Chapters are listed with durations, parsed from the container (or from an MP3 set's parts) and marked on the scrubber.
- [ ] Tapping a chapter seeks to its start and preserves playing state.
- [ ] Skip back and forward by thirty seconds work from the Listen view, the mini-bar, and the notification where it offers them.
- [ ] Speed can be changed while playing and persists across restarts.
- [ ] The sleep timer is owned by the service: it fires with the app backgrounded and the chosen duration persists.
