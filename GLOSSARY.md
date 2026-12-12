# PocketLibrary

A personal, offline-first Android library that looks and behaves like a Victorian reading room.

## Language

**Library**:
The user's whole collection: every known book plus the shelves those books sit on.
_Avoid_: catalog, database

**Book**:
One title in the library, carried by a reading file (an EPUB or a PDF), a narration, or both, and never more than one of each. It carries the metadata, cover, reading status, labels, and position on a shelf; a title held as two files is still one Book.
_Avoid_: item, document, title

**Library folder**:
The single folder the user grants the app read/write access to. The only place books are read from and written to.
_Avoid_: storage, root, downloads

**Library layout**:
The deterministic tree inside the library folder: one folder per Book under its first author, `Author/Title/` or `Author/Series/Title/`, with a paired narration and an MP3 set in that same Book folder. Names inside are kept; collisions get ` (2)`, never an overwrite. It is the shape new downloads write and the one-off tidy moves existing files into. See [`docs/adr/0011-library-layout.md`](docs/adr/0011-library-layout.md).
_Avoid_: directory scheme, naming convention

**Tidy**:
The explicit Settings action that moves catalogue-known files into the library layout. It is resumable, never moves an unrecognised file, and never deletes or overwrites one. New downloads do not need it; they land in the layout directly.
_Avoid_: migration, reorganise, clean up

**Shelf**:
A physical board holding an order of books the user chose, within a width budget set by the reader. It is furniture, not a query, and it is never reordered automatically. A shelf is full when its spines and the gaps between them have spent its width; it refuses another book rather than squeezing one.
_Avoid_: collection, category, list

**Placement**:
Putting a book on a shelf. New books go to the lowest shelf that still has room; after that, only the user moves them. The reader can also add a shelf, which appends at the end of the wall. Placement is *where* a book sits — its shelf and its order there — and is separate from its pose.
_Avoid_: sorting, filing, position, pose

**Pose**:
How a book sits once it is placed: its lean and its foot offset. Pose is a choice the reader makes by hand — a lean from the ±10° control, a foot slid along the board by a drag on the spine's foot — and one book holds it through a re-scan, a metadata refresh and a move to another shelf. The row clamps a pose to the room it really has and refuses the rest with the numbers. Lean is stored per book in `book_pose` (`lean_deg`, `foot_offset`); wear is derived from the binding identity and is never stored, and neither pose changes placement.
_Avoid_: placement, position, style

**Foot offset**:
How far a book's foot is slid from its slot's natural edge, in scene pixels: positive slides right, negative left, and `0` is flush. The reader sets it by dragging the bottom sliver of a spine sideways; the drag commits one value when the finger lifts, so it is pose, not placement — it never reorders, never changes a slot, and never changes a book's declared width. A book that leans has already spent its seam, so a leaning book refuses a foot nudge rather than stacking the two poses. The offset is applied after the lean planner, in the same paint transform, never as a margin, because the planner clears the margins on every re-plan. It is stored beside the lean in `book_pose` and survives a reload.
_Avoid_: margin, padding, shift, nudge

**Room**:
How much of a shelf's width budget is spent or free, in CSS pixels: the sum of its spines plus one gap between each pair. The reader-facing word for what is left is "room", never a slot count.
_Avoid_: capacity, slot, space

**Label**:
A reusable, named, coloured tag attached to any number of books. It is rendered as a sticker on the spine and acts as a filter.
_Avoid_: tag, category, folder

**Reading status**:
Whether a book is unread, being read, or finished. Set by the user or derived from reading progress, and shown on the spine by a shared status mark: reading is an oxblood head ribbon, finished is a gold head ribbon, unread has neither.
_Avoid_: progress, state

**Finished**:
A reading status meaning the user has finished the book. It is also applied when a book's file disappears from the library folder, because the user chose never to drop a known book from the library.
_Avoid_: read, complete

**Delete**:
Remove a book from the library and delete its file from the library folder, after explicit confirmation. Different from a file disappearing on its own, which keeps the book as finished.
_Avoid_: remove, forget

**Flip**:
The book-detail interaction: a book comes off the shelf, opens, and turns to reveal its blurb, metadata, labels, status, and actions.
_Avoid_: detail view, modal

**Cover**:
The cover image a book wears on the shelf, in the Flip and in the reader: the file's own cover, a generated plate, or one chosen from Open Library or from the device (`cover_path`, `cover_source` in the data layer).
_Avoid_: jacket, artwork, thumbnail, image

**Cover chooser**:
The sheet that changes a book's cover. It shows the cover in use once, offers find covers, choose from device, and use original, and lists found covers as a grid of thumbnails. It is the only place a real file cover may be replaced, and a cover it applies is marked manual so automatic enrichment never replaces it.
_Avoid_: cover picker, gallery, carousel

**Acquisition**:
Finding a book through Libgen or Anna's Archive and downloading it into the library folder, after which it is placed like any other import.
_Avoid_: download, purchase

**Reader**:
The in-app view that renders an EPUB or PDF and tracks reading position.
_Avoid_: viewer, renderer

**Narration**:
The audio recording of a book: one or more audio files in the library folder, with a duration and chapters, hung off its Book rather than standing as a book of its own. The Book keeps one spine, one shelf slot and one reading status. Parts that name a number — `… Part 1`, `…Part2`, `CD2` — are one narration even before they share a folder; a part with no sibling is a Book of its own.
_Avoid_: audiobook, audio file, track, recording

**Audiobook**:
The everyday name for a Book whose only file is a narration. It is a Book, not a separate kind of thing.
_Avoid_: audio title, audio library

**Position**:
Where you are in a Book, one place shared by reading and listening and expressed both as a place in the text and as a time in the narration. Reading ahead and listening behind are not two positions; they are the same Position viewed from two sides. Each side keeps its own exact place — the reader a document locator, the voice a millisecond — and the alignment map translates between them; a shared fraction is only what the shelf displays.
_Avoid_: bookmark, progress, offset, cursor

**Follow**:
The reader state in which the page chases the narration, lighting the sentence being spoken. It is the only thing that moves the page on its own; a scroll or a tap is the reader moving it, and only a tap moves the narration.
_Avoid_: autoscroll, sync mode, karaoke

**Alignment**:
The map from a narration's timings to the places in its Book's text, produced on the device from the audio and the text themselves. It is what makes Follow possible; a narration without one still plays, it just cannot pull the text along.
_Avoid_: sync, timing file, transcript

**Word lookup**:
Checking the meaning of one unfamiliar word selected in the Reader. It gives a description of the word in English — never a translation — with the sentence the word was found in kept in view so the fitting sense can be chosen. A lookup is one-off: it does not mark the word in the Book and does not build a vocabulary list.
_Avoid_: translate, search, vocabulary

**Dictionary**:
The English dictionary bundled with the app, so a word lookup works with no connection. A word the bundled dictionary does not contain is looked up online and remembered, so the next lookup of it is offline again. Proper nouns and very new words are the usual misses.
_Avoid_: thesaurus, translator, online dictionary

**Spine**:
The narrow strip a book shows when it sits on a shelf: either the generated spine or the typographic fallback.
_Avoid_: side, edge

**Lean**:
A tilt of a spine in the shelf's own plane. A reader can set one per book (a signed angle, positive tips right, at most ±10°), and the row keeps it: the whole row is clamped by one common factor until the wedges fit, so a stored preset never overflows the case. An unposed book still tips onto an adjacent neighbour at least 8px taller (4–8°, right on a tie); a reader's angle is an override, not a new default. Either way a lean pivots on its foot corner, keeps its declared layout width, and reserves `ceil(height × sin(angle))` as a one-sided margin, so its head rests without crossing the neighbour. Two adjacent books leaning toward each other are legal: both heads share one gap, which then holds both wedges. A lean the row cannot afford is refused with the room it needs and the room it has, never silently shrunk. The wedge under the lifted foot is the lean's space. Lean is a stored pose (`book_pose.lean_deg`), changes no book's width, height, order or drag behaviour, and a posed book keeps its lean when moved to another shelf.
_Avoid_: tilt, rotation, slant, skew

**Wear**:
The age a binding shows on the shelf: a pale dust cap and grit on its head, dirt clumped at its foot, trails, two foxing spots, sun-fade, gold rules that dull with age, and a chipped head corner on the more faded books. It is decoration only: hidden from assistive technology, it takes no pointer events and never moves or covers the title, author or status mark. Wear comes from the book's binding identity (`contentHash`, else title and authors), never from its slot, so the same book ages the same way wherever it sits and the drag ghost carries the same value. It changes no book's width, height, place or hit area.
_Avoid_: grime, texture, dirt effect

**Shelf dressing**:
The two decorative layers a shelf applies to the row it has actually laid out: Lean and Wear. The shelf plans both before paint, from the measured spines and from each binding's identity. Poses the reader set — the lean and the foot offset — are the stored inputs (`book_pose`, keyed by book id, `ON DELETE CASCADE`); the row then clamps them. Wear is derived and stored nowhere. Shelf dressing never changes a book's binding, width, height, order or hit area.
_Avoid_: decoration, flourish, ornament

**Shelf object**:
A small flat-vector thing that stands on a shelf beside the books — a plant, candle, car, skull or frame — and gives the case a lived-in scene. An object is furniture, not a book: it has no jacket, no spine and no reading state, and it is never counted as a book. It has a **depth**: `behind` or `front` of the one book it is anchored to and spends no row width, `board`, where it is a row item and spends its own width like a spine, or `top`, where it rests on the painted top face of a stack and spends no width. It is stored in `shelf_object`, scoped to its shelf, so it survives a restart, a move and a backup. A board object that does not fit the shelf's room is refused with the px that were short, never silently placed in front. One object per anchor per depth for `behind`, `front` and `board`: attaching over an occupied depth bumps the earlier object onto the board. A stack top is the exception: it may hold several objects of any kind side by side, never overlapping, and a full top refuses another with the numbers rather than bumping an occupant. Art rules are in [`docs/agents/shelf-object-art.md`](docs/agents/shelf-object-art.md).
_Avoid_: decoration, ornament, prop, knick-knack

**Object scale**:
A reader-set uniform size for one shelf object — a percentage of its catalogue size, its proportions always kept. Like a book's pose it is a choice the reader makes by hand (a corner dragged in Edit mode, or the depth-bar slider) and it changes placement never: not its shelf, anchor, order or depth. A `board` object spends room at its scaled width and a scale the shelf cannot honour is refused with the numbers. The scale is stored with the object, so it survives a restart, a move and a backup.
_Avoid_: resize, dimensions, width override

**Stack**:
Books lying flat in a pile the reader made, occupying the row as **one item** as wide as the pile's footprint — the union of its bands' x-extents, never one band's box. It is ordered **bottom-first**: `position` 0 rests on the board, the last band is the top book whose cover is the surface an object rests on. It is stored in `stack_member` (`book_id`, `stack_id`, `position`, `yaw_deg`, `dx_px`, `dz_px`), so the order is a stored fact, never implied by DOM order. A pile is made only by a deliberate, reader-performed gesture — a vertical lift, then a drop onto a neighbouring book or an existing pile; a sideways drag only ever reorders and never stacks. A pile that would not fit the shelf's width, or paint past the case's head, is refused with the numbers rather than overflowing or squeezing. Lifting a band out stands it up; a pile left with one band dissolves. Deleting the base lowers the pile instead of erasing it.
_Avoid_: capacity, run, group

**Stack band**:
One book lying flat in a stack: the book's length is its standing height, its thickness its standing spine's width. Each band stores its own turn (`yaw_deg`) and sideways/depth nudge (`dx_px`, `dz_px`), so a pile reads as hand-placed rather than one slab. The pile is drawn with its own camera, pitched 10° above the board while the uprights stay at 0°; a band's default turns are 18° / −9° / 18°, cycling down the pile.
_Avoid_: layer, slab, row


**Depth fan**:
The control that moves a shelf object between depths while it is lifted. It is a cluster of 44×44 px options placed beside the object's anchor and within 60 px of the grab point, so the choice is at the hand rather than across the case. It only ever shows depths the shelf can honour, and it never covers the anchor it is describing. The anchor and the horizontal offset are fixed at pickup, so the landing preview and the drop agree.
_Avoid_: depth picker, layer menu, zone guide

**Spine engine**:
The on-device pipeline that generates a spine from a book's cover and text. It removes display type only inside the window the shelf paints, keeps the cover art elsewhere, pre-ranks the repair windows by a cheap chroma-ring score, and turns an all-lettering or heavy-type cover into a printed-paper board in its own colour. A typographic Cloth fallback is reserved for unreadable or broken input, never a quality retry. It runs locally and never touches the network.
_Avoid_: model, generator, spine service

**Spine artifact**:
The cached result for one book: the art, spine and fallback images plus route, verdict, mask coverage and run/QA data. It is complete only when its `artifact.json` has been written.
_Avoid_: output, image, cache file

**Spine style**:
How a generated spine is presented: `art`, `cloth` or `typography`. This is the per-book `Book.spineStyle` value (optional on the wire; absent means `art`, shown in the UI as **Art**). Art is S1 smoked leather: the cached strip full height under a warm near-black scrim, gold hairlines, and the full author over two lines above 4–5 letter label codes on the scrim's deepest 30% (no foot band); `cloth` is a textured woven board; `typography` is the original flat, untextured two-tone board. Only `art` paints generated art. It is not the generation route or the QA verdict.
_Avoid_: route, verdict, layout, theme

**Spine status mark**:
The per-book reading cue drawn on every spine style. Reading and finished wear the same 8×26px ribbon in the spine's reserved 28px head band, at `top: 0` and `right: 3px`, with a notched tail; reading is oxblood, finished is gold. They differ only by colour, the two are exclusive, and the title box never enters either.
_Avoid_: sticker, seal, medallion, badge

**Backfill**:
The one-time job that queues the existing library for spine generation when it has not been processed for the active model bundle.
_Avoid_: sync, import

**Bundle id**:
The version identifier of the spine model set (currently `spine-v1`). It is part of a spine cache key, so a new bundle id invalidates earlier artifacts.
_Avoid_: version, model name

**Pack**:
The downloadable, content-addressed archive of one model bundle, fetched once from the project's own releases and verified against its pinned hash before it becomes the installed bundle. A pack is not the bundle on disk: the bundle is the installed, verified set the pack unpacks to.
_Avoid_: bundle, download file

**Stage**:
One coarse step of spine generation for a single book: `art` (cover art), `text` (typographic spine) or `check` (QA verdict).
_Avoid_: step, phase, status
