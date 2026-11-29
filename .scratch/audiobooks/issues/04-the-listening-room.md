# 04: The listening room

**What to build:** The prototype's chosen shape: a Listen view of its own —
jacket, title, transport, scrubber, elapsed and remaining — reached from the
Flip, and a quiet mini-bar over the shelf and the reader while it plays.

**Blocked by:** 02

**Status:** ready-for-agent

- [x] A Book with a narration offers Listen in its Flip; the Listen view shows jacket, title, authors, transport and a scrubber with elapsed and remaining time.
- [x] A mini-bar shows over the shelf and over the reader while playing: jacket thumb, chapter, time and play/pause.
- [x] The mini-bar is absent inside the Listen view and returns on leaving it.
- [x] Both surfaces follow the service across play, pause, seek, end of book and the app returning from the background.
- [x] The reader's text keeps clear of the mini-bar, so no line is permanently covered.

## Comments

Implemented on `feat/audiobooks`. One `PlaybackProvider` owns the page's only
subscription to `playback://state`; the Flip's Listen action opens a lazy
`ListenView` (jacket, title, authors, chapter, scrubber with elapsed and
remaining, −30 s / play-pause / +30 s, a "Finished" state and Replay), and the
global `MiniBar` floats over the shelf, the Flip and the reader with a jacket
thumb, chapter, time, status and play/pause. The bar hides while the room is
open and steps aside for a reading desk. `reader.css` reserves the bar's height
in `--reader-mini-h`, so the stage ends above it; a Playwright check measures
the stage against the bar.

All numbers come from the service, never a page timer. On a suspended WebView
the provider re-reads `playbackState()` on `visibilitychange`, `focus` and
`pageshow`. The mock gains a driven clock (`__POCKETLIBRARY_PLAYBACK__`),
per-Book positions in `localStorage`, silent advance and end marking; the seven
new Playwright tests in `tests/e2e/listen.spec.ts` cover the room, the bar over
the shelf and reader, seek/end/background and the adjacent-book case. The Play
transport moved from the Flip to the room, so `playback.spec.ts` now drives the
room's transport. Desktop still answers idle: the bar never appears there.
