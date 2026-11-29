# Listen lab — throwaway prototype notes

**Question:** when a narration and the text share one position, where does the
transport live, and what does an audiobook with no text open as?

Three structurally different answers, switchable in place.

Open `prototype/design/listen-lab.html` directly (double-click works, tested over
`file://`) or serve the worktree:

```
python3 -m http.server 8772
http://127.0.0.1:8772/prototype/design/listen-lab.html?variant=A&scene=shelf
```

The same lab is published as a Kettu artifact — `art_01M8K36549K69C61NK10RJJEHM` —
which is the version to review, since it carries its own copies of the jackets.

The pill at the bottom is prototype chrome. It cycles variants (`‹ A ›`, also
← and →), jumps between scenes (`Shelf / Flip / Play / Read`), plays and pauses
(Space), and prints the whole state: variant, scene, audio clock, sentence
index, and that the demo runs at ~20×.

URL parameters: `variant=A|B|C`, `scene=shelf|flip|play|read`, `follow=0|1`,
`theme=paper|night`, `t=<sentence index 0..35>`.

## The three answers

| | Transport lives in | Shelf | Audio-only book opens as |
|---|---|---|---|
| **A — listening room** | its own view + an ambient mini-bar everywhere | mini-bar with cover thumb, chapter and speed | the same listening room |
| **B — turntable dock** | one bottom dock that lifts into a sheet | dock with felt edge and a **Lift** button | the lifted sheet |
| **C — immersion first** | the page itself: a ribbon at the bottom | no ambient control; a quiet "listening" chip | a cover-forward page with a chapter ribbon |

They disagree about structure, not colour: A adds a second surface, B replaces
surfaces with one dock, C removes ambient chrome entirely and makes the reader
the player.

## What to look at

- **The shelf in all three.** The same six titles; three carry a narration
  (♪ in the head band, left of the status ribbon), one of them is playing
  (hairline along the foot, and in C the spine is pulled forward). Does a spine
  need the mark at all, or is the Flip enough? The head band is already
  reserved by the status ribbon, so the mark is the riskiest thing on the shelf.
- **The Flip.** A offers Read and Listen as siblings. B offers a lever and one
  way in. C offers only "Open where the voice is".
- **Autoscroll and the highlight.** Every scene's Read view is the same
  mechanic: the current sentence is lit, past sentences recede, the page follows
  the voice. Tap any sentence to resync — that is the gesture the spec assumes
  when the estimate drifts. Toggle **Follow** off and the page stops chasing you.
- **Bottom of the reader.** A keeps the mini-bar over the text; B keeps the
  dock; C keeps a paper ribbon with the play control in it. The bench overlaps
  the last line on purpose — it is not part of any design.

## What the lab does not prove

- The narration is simulated: one sentence every 1.8 s of demo time, with the
  audio clock derived from the sentence index (one sentence = 9m 30s of audio,
  six sentences = 57m, thirty-six = 5h 42m). So the clock and the highlight stay
  honest to each other, but nothing here says how a real alignment would feel
  when it is wrong.
- Fonts are the local serif; no webfonts, no network. The Android WebView will
  differ, as it does for the reader itself.
- Covers are the app's existing public-domain plates; the jackets carry their
  own lettering, which is why the C page sets its title on a panel rather than
  over the art.

## Verdict

**A — the listening room.** Chosen. The audio-only page (C) and the dock (B) are
kept only as the record of what was rejected.

Two details still open at the time of writing: whether the ♪ belongs on the
spine's head band, and whether alignment runs in listening order (current
chapter first) or from the start of the book.
