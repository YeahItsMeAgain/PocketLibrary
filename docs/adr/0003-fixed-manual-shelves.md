# Shelves are fixed physical boards with manual placement

A shelf is furniture: a named board holding an order of books the user sets, within a width budget the reader can change per shelf. The library is a wall of many such shelves, scrolled as a finite space. New books go to the lowest shelf with free space, and from then on only the user moves a book. A shelf is full when its spines and the gaps between them have spent its width; it refuses another book rather than squeezing one, and the reader can add a shelf, which appends at the end of the wall.

There is no automatic sorting and no endless scrolling row. Sorting was considered but rejected for now: the user wants to place books deliberately, and automatic reflow would move books they had positioned. This constrains the shelf view to finite, bounded scenes, which also helps WebView performance.

## Pose is reader-set and stored; placement is not pose

A book's **pose** is how it sits once placed: its lean and its foot offset. Both are choices the reader makes by hand, both live in the `book_pose` side table keyed by book id (with `ON DELETE CASCADE`), and both survive a re-scan, a metadata refresh and a move to another shelf. The row clamps a pose to the room it really has and refuses the rest with the numbers. Wear is derived from the binding identity and is stored nowhere.

This supersedes the 2026-11 "upright and flush" stopgap: leans shipped on 2026-11-30 (`91c46b4`, `cefad30`, `7dd8ed7`, `3c65779`) and a reader can now set a lean and a foot offset per book. Any note claiming the shelf cannot lean is stale. Pose never changes placement — a lean or a foot drag never reorders a book, never changes its slot, and never narrows its declared spine width.
