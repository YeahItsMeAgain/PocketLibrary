# The page and the voice keep their own place; the map carries the text's section

The reading surface had three failures that looked unrelated and shared one
cause: a single `reading_state.locator` held either the reader's CFI or
`audio:<ms>`, so whichever side moved last erased the other. Listening to a
Book destroyed the page, opening the reader destroyed the voice's exact
millisecond, and pressing Read after listening opened at the beginning. A single
`progress` fraction was then used to move the voice to the page, which is only
true for a complete alignment and was wrong for every partial one.

**The two places are separate.** Schema 15 adds `audio_position_ms`; `locator`
is the reader's document and only the reader writes it, while a listening tick
writes only the millisecond and the shelf-visible `progress`. Neither can erase
the other. The shared fraction is a display value now, not a way to seek: Read
never moves the voice to `progress * duration`. A Book that has only ever been
listened to opens the reader at the sentence the map places at the voice, and
that is the only translation between the timelines we trust.

**A saved position is a range CFI.** foliate reports the visible range; the
reader used to collapse it with `Range.collapse(true)` (the *end*) and save the
point. This vendored EPUB CFI parser cannot resolve the resulting point CFI, so
every reopen threw in `resolveCFI`, and the quote fallback ignored the
`subitems` where a whole-book search puts its CFI. Positions now save the range
CFI unchanged and the fallback reads `subitems`; `samePlace` compares the
range's start, because two visits to a page can end on different characters.

**The artifact carries the sentence's spine section.** A window entry records
where each kept sentence sits in the book (`section`, `textIndex`, from
`BookText`'s per-sentence spine tags). Follow searches that section instead of
the whole book, which places a repeated line correctly and avoids walking a
fifteen-hour book for every new sentence. The fields are additive and optional,
so maps written before them still load and fall back to a whole-book search;
there is no forced re-alignment.

Two smaller rules follow from the same evidence. A completed window is
followable from its first confident sentence to its audio end; the unkept tail
is held by the last sentence rather than turning Follow off while the queue
re-covers it. And a Follow jump cancels any pending settings/reflow restore, so
a timer from the reader's opening cannot drag the page back after the voice has
moved it — the observed "Follow jumps, then jumps back" failure.

The costs are a schema migration, an extra column on each sentence, and a
whole-book text search for sentences in maps written before the section field.
The alternative — deriving the page from a `progress` fraction — is the fiction
this ADR removes: two differently paced timelines do not share a percentage,
and pretending they do is how the page and the voice kept losing each other.
