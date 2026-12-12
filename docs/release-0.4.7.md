# PocketLibrary 0.4.7 release notes

You can now resize the little things on your shelves, put several on
one pile of books, and framed pictures on piles finally sit properly
on the book instead of looking pasted on.

## What you'll see

- **Resize any decoration.** In Edit mode, drag a selected piece's
  corner, or use the Size slider below the shelf. It keeps its shape,
  the size is remembered, and a piece that no longer fits is refused
  with the measurements rather than squeezed in.
- **Piles carry several pieces.** A frame and a candle can share the
  top of one pile, side by side, as long as they fit without overlap.
- **Pictures stand properly.** A framed photo on a pile now sits on
  the top book's cover, turned with it, grounded by a small shadow.

## Before you update

Install as usual; your library is untouched and everything starts at
its current size. A picture already on a pile settles a little further
back onto the top book, where it now stands.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying which piece
would not resize or sit right.

## Why it happened

Shelf pieces were drawn at one fixed size each, with no way to change
it, and a pile's top surface was only ever offered to a single piece.
A framed picture placed there was painted as a flat, upright rectangle
while the book beneath it lies at an angle, and its base rested on the
book's front edge rather than on the cover, so it read as floating in
front of the pile. Pieces now carry their own size, a pile top can
hold several pieces that fit side by side, and anything resting on a
pile is seated on the top book's own surface, turned with it.

## Numbers

- Version 0.4.7 (versionCode 4007), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.4.7.apk` · 36,270,991 bytes
- SHA-256 `cb2091db059f6e2868e9ff0d73b6d2cacd679fcebf0f53fe7a3b9fd73159b3f3`
