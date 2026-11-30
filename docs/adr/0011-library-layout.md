# One folder per Book under its author

Downloads used to land at the root of the library folder beside everything the
reader already had: `Download.m4b`, `ReadyPlayerOnePart1 ep6.mp3`, loose EPUBs
and loose PDFs. The catalogue knew which file belonged to which Book, but a
person browsing the folder could not see that.

The app now writes everything it stores into one deterministic tree:

```
Ernest Cline/
  Ready Player One/
    Ready Player One.epub
    Ready Player One.m4b
Frank Herbert/
  Dune/
    Dune Messiah/
      Dune Messiah.epub
Unknown author/
  Loose Book/
    Loose Book.pdf
```

The rules are shared by download landing, the scan and the one-off migration,
so the same Book always resolves to the same folder:

- **Author/title.** The first non-empty author is the top folder, the title is
  the leaf. A missing author is `Unknown author`; a missing title is `Untitled`.
- **Series.** When metadata names a series, it is one level below the author:
  `Author/Series/Title/`. A Book without a series is `Author/Title/`.
- **Names inside stay put.** The original file name is kept; only characters a
  document provider cannot accept (`/ \ : * ? " < > |`, control characters) are
  replaced with spaces. A name is never rewritten just because it is ugly.
- **A paired narration shares the Book's folder.** The EPUB and its `.m4b`, or
  the EPUB and its chapter MP3s, sit beside one another. That is the same
  co-location the pairing rule already reads.
- **An MP3 set is the Book folder itself.** Its parts live directly in that
  folder: `Author/Title/01.mp3`, `02.mp3`, … There is no extra set level, and
  the set's narration path is the Book folder.
- **Collisions are numbered, never overwritten.** A second Book with the same
  author/title gets `Title (2)`. A second file with the same name in one folder
  gets `name (2).ext`. The rule is case-insensitive so it also holds on storage
  that ignores case.

New downloads land in this tree automatically. An acquisition carries the
source's author and title, so a series that only the file's metadata knows about
can be added by a later tidy. The migration is **silent** and starts straight
after each scan, on its own guarded task, so the library files itself without a
button or prompt. A failure is a log line, not a dialog, and the next run
continues the journal. It also runs when the app is put away.

It never competes with listening: a run does not start while audio is playing,
it moves one file at a time with a pause between them, and the task runs in the
kernel's idle class. A move through a document provider is a copy and a delete,
so a burst of them is what used to make the Flip sit on its loading plate.

The tidy only considers paths already stored by the catalogue
(`books.path`, `narrations.path`, each narration chapter path) and only when the
path is library-relative. It never scans for stray files, never adopts one, and
never deletes one. Before the first move it writes a plan to `settings`; every
completed step updates the stored paths and marks that step done in one SQLite
transaction. A re-run continues the journal. If a step already happened before
the process stopped, the destination exists and the source does not, so the
re-run adopts the destination instead of copying again.

Provider moves go through the same SAF abstraction as downloads. A move is a
complete copy to a temporary name in the destination folder, a rename to the
real name, and only then removal of the old file. If the provider refuses any
part, the destination copy is removed, the catalogue rows keep their old paths,
and the run reports the file as left in place. A file with a destination-name
collision is skipped and reported, not silently re-pointed.

Rejected: putting a year in the folder, or a sanitised name in the file name.
The year is metadata, not identity, and the reader's own file names are part of
what they already own.

The owner overruled the original "explicit action only" decision on 2026-11-30:
the tidy now runs silently, in the background. The safety properties above are what
make that acceptable - it still only moves catalogue-known files, never adopts
or deletes an unrecognised one, and a reader who deliberately keeps a recognised
Book outside the tree will have it filed back. That is the cost of no button.
