# 15: Multi-file narrations from a download

**What to build:** An eighty-seven-part set downloads as one narration with
part-by-part progress and per-part failover, and lands as one Book with a
chapter list in order.

**Blocked by:** 14, 07

**Status:** done

- [x] A multi-file result downloads as a set, with progress by part rather than a stuck bar.
- [x] A failed part retries on the next mirror without restarting completed parts.
- [x] Cancelling removes the partial files; resuming continues from completed parts.
- [x] The completed set is scanned as one narration with chapters in order.

## Comments

Implemented on `feat/audiobooks`. Ticket 14's Internet Archive path and ticket
17's ipaudio path already share `fetch_audio_and_land`; this ticket closes the
gaps that made the shared machinery fall short of a real set.

A download row now carries `partNumber` and `partCount` (schema 13), and the
queue records the part before it starts it. The delivery hatch shows
`Part 4 of 87 · Downloading … of …`, while the bar keeps counting aggregate
bytes, so one part cannot look like a finished book. A set with no declared
sizes still names the part it is on.

Each planned part carries its own mirror list. For IA, `/metadata/<id>` now
also supplies the item's node servers (`server`, `d1`, `d2` with `dir`), so one
part can fail over to `ia….us.archive.org/…` while the completed parts stay on
disk. A wrong-magic response is a bad mirror, not a bad set: the part is tried
on the next URL. Nothing before the failing part is re-requested.

Resume is honest about whole parts. When the planned size is known and the
`.parts` file already matches it, no request is made (asking from the end would
answer 416). When the size is unknown, a 416 whose `Content-Range: bytes
*/N` matches the local length is accepted; anything else drops the poisoned
partial and restarts it. Cancel still removes the whole `.parts` directory, and
a retry keeps it.

Landing is unchanged in shape — write every part through the sink, then
`land_audio_download` inserts one narration with the parts in order and the
scan's pairing rule. The set test now rebuilds the landed folder as a scan
source and asserts a rescan adds no Book and keeps the chapter order.

Tests: `core/tests/audio_acquisition.rs` (local HTTP stubs only) covers live
part progress, per-part failover to the item server, a resumed set with one
whole and one partial part, cancel, both IA and ipaudio landing through the
same queue, and the scan after landing. `tests/unit/download-format.test.ts`
covers the part wording.
