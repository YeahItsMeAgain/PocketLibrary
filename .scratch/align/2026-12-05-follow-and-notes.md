# Two causes of "Follow shows the wrong sentence"

Date: 2026-12-05. Branch `feat/audiobooks`. Real Book: the user's own EPUB
(590,160 bytes) and 15.7 h MP3, the same pair the phone holds. Measured against
the acoustic model's own greedy decode with per-word times (ground truth), not
against the map itself.

## The map was accurate: median error 0.05 s

Before this change, the first window's map agreed with the voice to a median of
0.05 s. The wrong sentence was therefore not the aligner in the ordinary case.

## Cause 1: a delayed scroll from Follow's own jump switched Follow off

The phone diagnostics show:

```
20:45:00Z INFO align.follow: book 2 on: toggled at 1:15
20:45:04Z INFO align.follow: book 2 off: scrolled at 1:17
```

Four seconds after the listener switched Follow on, it reported `off: scrolled`.
The listener did not scroll. Follow's own page jump raises a container scroll
event; on a phone a reflow or a suspended WebView can deliver it after the
fixed 600 ms guard, so the guard read its own jump as a takeover and stopped
Follow. The page then froze on the sentence from before the jump while the
voice kept going, which is exactly "it shows the wrong sentence".

Fix: the guard now asks whether the sentence Follow painted is still on screen.
Our jump leaves it there; a real takeover moves the page off it. Only the
second stops Follow. `sentenceIsOnScreen` in `src/reader/followDom.ts`.

Two regression tests: a late scroll that leaves the sentence on screen keeps
Follow on; a scroll that moves the page off it still stops Follow.

## Cause 2: footnote bodies were extracted at the end of the section

The EPUB stores each note body at the end of the spine document, linked from
the inline marker (`*`, `†`, `‡`, `§`). The narrator reads them inline where
the marker is. The forced aligner places text monotonically, so a body 135
sentences from its marker stretched the local map.

| text | before map | voice | before err | after map | after err |
|---|---|---|---|---|---|
| `* Halliday is dancing, too…` | 297.85 | 311.84 | −13.99 | 311.84 | +0.00 |
| `The younger Halliday gazes down…` | 416.76 | 432.00 | −15.24 | 429.09 | −2.91 |
| `§ Halliday snaps his fingers…` | 441.55 | 451.66 | −10.11 | 451.65 | −0.01 |
| `He opens it with a flourish…` | 448.29 | 456.25 | −7.96 | 456.24 | −0.01 |

Fix: `html_text` moves a referred note body to the anchor that reads it, but
only when a forward link from running prose ends a sentence and the body opens
with the marker that link prints. Bullets, contents lists and mid-sentence
citation links move nothing.

## Whole window, first ten minutes

| | kept | median \|err\| | p90 | max | >3 s | confident runs |
|---|---|---|---|---|---|---|
| before | 70 | 0.05 | 0.02 | 15.24 | 5 | 3 (holes at the notes) |
| after | 79 | 0.00 | 0.02 | 3.04 | 1 | 1, 13–600 s |

Mean entry confidence 0.913 → 0.923; text support 0.752 → 0.832.

The one remaining >3 s is `Everyone my age remembers…` (−3.04 s), identical
before and after: the greedy ground-truth list splits it as `EVERY` / `ONE`, so
that is the measurement anchoring on "one", not the map.

## Consequences

- The sentence list changes, so `BookText::hash` changes and the Book re-aligns
  once from the playhead. `ALIGN_SCHEMA` stays 2, `ALIGN_PROBE_VERSION` stays 5.
- Books without note links extract byte-identically: the clean fixture
  (`mini.epub`) is unchanged and its hash does not move.
- Cannot fix a narrator who reads notes in a different order than the file
  stores them, skips them, or whose marker is mid-sentence.
