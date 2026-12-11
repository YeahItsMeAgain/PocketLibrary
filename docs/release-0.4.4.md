# PocketLibrary 0.4.4 release notes

This update fixes custom framed photos that would not go onto any shelf. A
picture you had moved or cropped in the editor can now be placed, including
in front of or behind books on a shelf that is already full.

## What you'll see

- **Your framed photos place again.** A photo you dragged into position or
  trimmed in the editor can now be put down on a shelf.
- **A full shelf still takes a photo in front or behind a book.** Standing
  in front or behind needs no extra shelf room, so a nearly full shelf
  accepts it there.
- **The board keeps its room rules.** A photo on the board itself still
  needs room there, and on top still needs a pile. When there is no room,
  the message now names the right piece and its size.

## Before you update

It installs over 0.4.0, 0.4.1 or 0.4.2 — or over a 0.4.3 test build if you
tried one — with the same signing key. You do not need to uninstall or
clear anything; your books, shelves and framed photos stay as they are.

## If something looks wrong

Open **Settings → Diagnostics** and share the log, saying where you tried
to put the photo: in front, behind, on the board, or on top.

## Why it happened

Two faults could each stop a framed photo. First, the photo itself:
dragging the picture in the editor could leave fractional position
percentages behind, and the stored values are whole numbers, so placement
was turned away before the shelf was even asked — leaving only a generic
notice. A detailed picture shrunk for a shelf could also come out too
large to store at the usual quality. The editor, the app connection and
the offline copy now round positions to whole numbers, and shrinking now
steps the quality, then the size, down until the picture fits.

Second, the shelf: a photo in front or behind a book was refused as if it
needed board room, and the message blamed the photo's own width even when
the real blocker was the piece already standing there being pushed onto
a full board. That refusal is now answered first and names the piece it
would bump and its size, in whole pixels. Front and behind spend no board
width; on the board and on top keep their room and pile rules. The fix
was tried on a phone before release: framed photos placed again, in front
and behind books on a full shelf.

## Numbers

- Version 0.4.4 (versionCode 4004), Android 8.0+, arm64-v8a
- APK: `PocketLibrary-0.4.4.apk` · 159,899,181 bytes
- SHA-256 `8c8c7b742cb0624ed02832dcfd0b62c57cf9871d73d28c8989c2627b55037a88`
