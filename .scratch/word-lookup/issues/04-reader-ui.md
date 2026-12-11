# 04 — Reader UI: Define button and result sheet

Status: ready-for-agent
Blocked by: 02

- `SelectionPopover`: add a **Define** button (`reader-define-selection`),
  enabled only when the selection normalises to a single word (pure helper
  in the reader, unit-tested: punctuation strip, lowercase, multiword →
  disabled).
- EpubReader: capture a sentence snapshot with the selection draft (the
  sentence containing the quote, from the range's paragraph text); on
  Define, pause playback if playing (Q9, no auto-resume), clear the
  selection draft, open the sheet in loading state, call
  `platform.defineWord(word)`.
- New `src/reader/DefinePanel.tsx`: bottom sheet (max ~60% height,
  scrollable) — headword + source tag, book sentence, Simple description,
  WordNet senses grouped by part of speech with examples, IPA if present,
  licence footer. States: loading ("Not in the offline dictionary —
  looking online…" only after an offline miss is known), found,
  `not_found`, `offline`, `unavailable`. Close via ×, backdrop tap, and
  the layer-exit/back stack like other sheets. `data-testid`s:
  `reader-define-sheet`, `reader-define-close`, `reader-define-sentence`,
  `reader-define-simple`, `reader-define-sense`.
- PDF reader untouched.

Acceptance: Playwright e2e (issue 05) drives select-word → Define →
sheet with the mock fixtures; multiword selection shows Define disabled;
opening the sheet while the mock narration plays pauses it and closing
leaves it paused.

## Comments

2026-12-11: done. `src/reader/define.ts` (unit-tested, 7 tests),
`DefinePanel.tsx` bottom sheet, Define button in `SelectionPopover`
(disabled for phrases), sentence snapshot at capture, pause-this-Book-only
on open with no auto-resume, layer-exit close. PDF untouched.
