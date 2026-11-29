# A narration belongs to a Book, it is not a book of its own

The library's noun was "one EPUB or PDF file", and identity is a BLAKE3 hash of
that file. An audiobook breaks that: it is a second file for a title the library
may already hold, and the person listening wants one spine, one shelf slot, one
reading status and one place in the book — not a duplicate title that happens to
be audio.

Three shapes were on the table. **A fourth file format** (`format = audio`, one
file per row) is by far the cheapest: scan, rescan, delete, unreadable and
placement all keep working, and no migration touches identity. But the first
title owned as both EPUB and audiobook becomes two spines, two slots and two
statuses, and nothing records that they are the same title. **A separate
medium** — audiobooks as their own entity with an optional link — keeps Book
untouched at the cost of two libraries, two placement rules and a link to
maintain. **A narration attached to the Book** was chosen: the Book is the title
on the shelf and carries a reading file, a narration, or both.

The cost is real and lands in the schema. `books.format` gains `audio`, so an
audio-only title is still a Book and still takes a slot, a jacket and a status.
A narration is a child of the Book carrying its own identity (a whole-file hash
for one `.m4b`, an ordered hash of the set for a folder of chapter MP3s), its
duration, its chapter marks and the shape it arrived in. Placement, labels and
reading status stay on the Book, which is why a paired title never shows twice
on a shelf.

Two consequences are deliberate. **One narration per Book**, because two
recordings of one title would make "the position" ambiguous, which is the one
thing this model exists to keep singular. **A PDF never pairs with a
narration**: it has fixed pages and no reflowable text to follow, so a narration
beside a PDF is a separate audio Book rather than a silent second-class pair.

Pairing has its own rule rather than a guess: co-location in the library folder
or an exact normalised title-and-authors match, and only when exactly one
candidate remains. Anything else is a visible **Pair narration** action in the
Flip, never a silent merge. When the narration and the text arrived as two
separate rows, pairing moves the narration onto the chosen Book and removes the
empty audio row; it is a merge with an explicit target, not a heuristic that
decides which of the two keeps the shelf slot.

Rejected: extending `content_hash` identity to cover "a title" instead of "a
file". It is the more honest model, and it would have cost a rewrite of scan,
rescan, delete and the fingerprinting that survives renames — for a shape that a
child row carries just as well.
