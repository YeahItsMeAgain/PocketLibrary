# 12: A narration that leaves the folder

**What to build:** A narration whose files vanish leaves the Book in place and
says so; putting the files back fixes it by itself; deleting a Book removes every
file of its narration set after the usual confirmation.

**Blocked by:** 01

**Status:** ready-for-agent

- [x] A narration whose files disappear leaves the Book on the shelf, marked missing, with Listen disabled and a plain sentence explaining why.
- [x] The Book becomes finished only when its reading file is gone too, per the glossary.
- [x] Returning the files clears the missing state without a manual step.
- [x] Delete removes every file of the narration set after the same confirmation as a book, leaving no orphan rows.
- [x] Deleting a Book with both files removes both.

## Comments

Implemented on `feat/audiobooks`. The scan already reconciled narrations
separately from books; it now guarantees the missing rule: a recording whose
files are absent leaves its Book where it is with `narrations.missing = 1`, and
a rescan that finds them again clears the flag by identity. A paired Book is
only marked finished when its EPUB disappears as well; an audiobook whose only
file is the recording is finished on that loss, per the glossary. The Flip
disables Listen and explains that the files are missing. `Service::book_files`
returns the reading file and every chapter path of a set, and Android Delete
removes each one before the catalogue row; `ON DELETE CASCADE` removes the
narration and child rows with it.

Tests: `cargo test --test scan` (28 pass) — `a_missing_narration_leaves_the_book_and_clears_when_it_returns`,
`deleting_a_paired_book_lists_every_file_and_leaves_no_orphan_rows`, and
`deleting_a_single_file_narration_lists_its_one_file`.
