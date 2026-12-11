# 02: Shelf objects with a reachable depth control

**Status:** resolved — merged as `feat/shelf-scenes-02` (schema 11)
**Blocked by:** 06 (room), landed. Ticket 01 owns the spine gesture; this ticket owns the object layer, so they proceed in parallel.

## What to build

Objects standing on the shelf — plant, candle, frame, skull, car — with the depth
mechanism from variant B, whose **usability defects are fixed** rather than
copied.

## Corrections from the code (2026-12-06)

- **Nothing about shelf objects exists in the app.** No model, no component, no
  CSS, no assets: they live only in `.scratch/shelf-alive/prototype/ordered.html`
  (`objectSVG` builders ~:823, sizes ~:808-815, `<symbol id="skullArt">` ~:643).
  So this ticket is "build objects from scratch, using B's mechanism", not
  "fix B's control".
- **The insertion point is a new layer inside `.v4-cavity`**, a sibling of
  `ul.spines.v4-books` (`src/library/Shelf.tsx:531-559`). Existing z-order there:
  `.v4-back` 0, `.v4-pil`/`.v4-lamp` 1, `.v4-books` 2, plate/full badge 3.
  `.v4-cavity` is `overflow: hidden` (`wall.css:198`), which clips both leaning
  spines and any object art that leaves the case — the prototype's front objects
  have to live inside that clip or the case has to change deliberately.
- **The art style is already written down**: read
  `docs/agents/shelf-object-art.md` before drawing anything. The case's
  luminance is 22–42 and a near-black body at ~20 is invisible; the form lives in
  speculars, a drag lift is a `drop-shadow` and never an outline.
- **Units:** the ticket's "560 scene px" is the prototype's board. The real strip
  is `strip.clientWidth` (~352 css px at the 390 viewport) and a spine is 27–34
  css px. Objects must take width from that budget, not from scene units.
- **`on-top` stays disabled**, as the ticket says, until ticket 03 exists. Do not
  ship a dead option that silently becomes `front` — that was B's measured defect
  (a 147 px trip to a control that did nothing).
- **A board object spends room**, so it needs ticket 06's width budget. If 06 has
  not landed when you start, use the shelf's measured `strip.clientWidth` and
  leave a single clearly-marked seam for the room check.

## The mechanism to keep (B's)

- An object has a `depth`: `behind` / `board` / `front`.
- A `front` object is anchored to a group (a run) and carries an `x` offset, so
  it overlaps that run without taking width from the row.
- A `behind` object is likewise anchored and sits behind the run.
- One object per anchor per depth. Attaching a second bumps the first out to its
  own board position rather than silently replacing it.
- Objects on the board take real width. Objects in front take none.

## The defects to fix (measured on the prototype, do not copy B)

The prototype's depth control is "still not perfect and a bit hard to use". These
are the measurements, taken at 390 viewport on `ordered.html` by dragging the
candle (a front object on a 6-book run):

**1. The control is far from the finger.** The control sits in the strip above
the case; the grabbed candle is inside it. Travel from the grab point to the
nearest edge of each option:

| Option | Box | Travel from grab |
|---|---|---|
| Behind | 76.7 × 24 at 13,298 | **127.7 px** |
| In front | 76.7 × 24 at 93,298 | **127.4 px** |
| On top | 76.7 × 24 at 172,298 | **147.4 px** |

A quarter of the phone's width, held one-handed, over a control 24px tall. The
options are also only **76.7 × 24** — under the 44px minimum on one axis.

**2. The choice can be silently ignored.** "On top" renders with
`text-decoration: line-through` and `.off{opacity:.28}` when the anchor is a run
rather than a stack — but the reader can still travel to it and tap. Measured: a
full drag to the disabled "On top" option leaves the plan at
`attach/front`, and the drop commits **front** with no toast, no hint, and no
explanation. The reader's last deliberate action did nothing and said nothing.
The control was `147px` away, so this is a long trip to a dead end.

**3. The target group can change while travelling.** While the finger is over
the shelf the plan looks only at what is under it (`targetGid g104, run`). The
control's keep-alive corridor keeps the *chosen group* alive, but not the choice:
the plan's `x` moved from `24` at the grab to `75` at the control, so the
object's eventual horizontal position is decided at the far end of the trip
rather than where it was picked up.

What is already right and must be kept: no option's box overlaps a book (measured
0 overlaps across all three), and choosing an enabled option commits what it says
("Behind" → `back=true`, front cleared).

Requirements for the replacement:

- Reachable without the finger leaving the case: every option within the travel
  the hand already has while holding the object. Treat ~60px as the budget, not
  127px.
- Each option's touch target at least 44 × 44 px at phone scale.
- **Never offer an option that cannot be honoured.** If `on-top` needs a stack and
  the anchor is a run, do not draw a struck-through dead option to travel to;
  either omit it or show why inline, once, where the reader already is.
- It must never cover the anchor it is describing. If it must overlay the shelf,
  show the target some other way (its outline, a reserved strip) rather than
  covering it.
- The preview and the drop must agree, including the horizontal position: what
  the reader saw at pickup should not be re-decided by a trip to a control.

## Persistence (schema 11)

An object's depth and position are choices the reader made, so they must survive
a restart. Schema 11, after 06's `width_px` (9) and 05's `book_pose` (10):

```sql
CREATE TABLE IF NOT EXISTS shelf_object (
    id          INTEGER PRIMARY KEY,
    shelf_id    INTEGER NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('plant','candle','frame','skull','car')),
    depth       TEXT NOT NULL CHECK (depth IN ('behind','board','front')),
    x_px        REAL NOT NULL DEFAULT 0,
    anchor_book INTEGER REFERENCES books(id) ON DELETE SET NULL,  -- front/behind
    width_px    INTEGER NOT NULL CHECK (width_px > 0),
    height_px   INTEGER NOT NULL CHECK (height_px > 0),
    updated_at  INTEGER NOT NULL
);
```

Follow `core/src/service/pose.rs` (ticket 05's side table) for the api/service/
command wiring — it is the pattern that just merged and it works. Round-trip the
table through `core/src/backup.rs` and add the commands to the handler list in
`src-tauri/src/lib.rs`.

## Constraints

- Do not invent a new data model for depth beyond what B proves.
- `on-top` stays **disabled** until ticket 03 (stacks) exists. Do not ship a
  'top' option that silently becomes 'front'.
- Objects never take the row past 560 scene px when on the board; when the board
  is full the honest answers are "refuse" or "put it in front", and the reader
  must see which one happened.

## Verification

- E2E: for each depth, the control's option is reachable by a real CDP touch from
  the shelf; measure the distance from the grab point to the nearest option edge
  and assert it is under the reach budget the ticket records.
- E2E: with the control open, no option's box intersects the anchor's box.
- E2E: the preview layer matches the committed layer for all three depths.
- Refusal: a board object on a full shelf refuses with a reason and does not
  silently become a front object.

## Notes

The prototype's `.obj-glow` on the candle is `pointer-events: none` and must stay
so: a glow that takes pointer events extends the hit target invisibly.
