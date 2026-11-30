# 06: A narration meets its EPUB

**What to build:** Pairing as a person experiences it: a narration dropped beside
its reading file pairs itself; when the app cannot be certain the Flip offers
**Pair narration**; a wrong pair can be undone. A paired title appears once on
the shelf and offers both Read and Listen.

**Blocked by:** 01

**Status:** ready-for-agent

- [x] A narration in the same folder as a reading file pairs automatically.
- [x] Otherwise, a normalised title plus identical author list pairs only when exactly one unpaired candidate remains; a fuzzy or ambiguous match pairs nothing.
- [x] The Flip shows Read and Listen for a paired Book, and **Pair narration** when the narration is absent or the match is ambiguous.
- [x] **Unpair** reverses a pairing, leaves both files in place, and returns the narration to being its own Audiobook.
- [x] When narration and text arrived as two rows, pairing moves the narration onto the target Book and removes the emptied audio row, confirming first if it carried labels or a Position.
- [x] A paired Book shows once on the shelf, wearing the reading file's spine and jacket.

## Comments

Implemented on `feat/audiobooks`. The scan now reconciles reading files first
and narrations second, so either arrival order ends in the same one-row state:
same folder, or a normalised title with identical authors and exactly one
unpaired EPUB candidate. A narration's identity lives in
`narrations.content_hash` (and now its `quick_key`), so a rescan recognises a
paired recording instead of creating a fresh audio-only Book. A PDF never pairs.
The Flip offers Pair narration with a chooser when several audio Books exist,
asks before losing a source row's labels or position, and offers Unpair, Read
and Listen. Pairing moves the narration onto the chosen Book, deletes the
emptied audio row and compacts its shelf; Unpair creates a fresh audio Book on
the next free slot and marks the narration `auto_pair = 0` (migration 10) so the
next scan respects the choice. Read and Listen are both visible; Listen is
disabled until the player ticket lands.

Tests: `core/tests/pairing.rs` covers both arrival orders, rescan idempotence
(including the narration's own hash), cross-folder title matching, ambiguity,
PDF refusal, the confirmation merge, and unpair surviving a rescan.

2026-11-30, owner: the paired Flip no longer offers Read and Listen as
siblings. It offers one Continue reading/Read action at the Book's one
Position; Listen is a quiet aside there and the primary action only for an
audio-only Book. See `.scratch/audiobooks/spec.md` user story 7.
