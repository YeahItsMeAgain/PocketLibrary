# Shelves are fixed physical boards with manual placement

A shelf is furniture: a named board holding an order of books the user sets, within a width budget the reader can change per shelf. The library is a wall of many such shelves, scrolled as a finite space. New books go to the lowest shelf with free space, and from then on only the user moves a book. A shelf is full when its spines and the gaps between them have spent its width; it refuses another book rather than squeezing one, and the reader can add a shelf, which appends at the end of the wall.

There is no automatic sorting and no endless scrolling row. Sorting was considered but rejected for now: the user wants to place books deliberately, and automatic reflow would move books they had positioned. This constrains the shelf view to finite, bounded scenes, which also helps WebView performance.
