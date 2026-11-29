# 17: Goldenaudiobooks and HDAudiobooks as a provider

**What to build:** Search for a modern title and get it: the provider returns the
book with its part count, total size and bitrate, and downloading fetches every
part directly as one narration with its parts in order.

**Blocked by:** 07, 01

**Status:** done

- [x] Search returns title, part count, total bytes and implied bitrate for a query.
- [x] A result can be downloaded part by part with range/resume, per-part failover, and cancel that removes the partial files.
- [x] The parts land as one narration in page order, with duration taken from the files.
- [x] The result shows its bitrate before the download starts, so a low-bitrate copy is a choice rather than a surprise.
- [x] The narration follows the same pairing rule as any other import.

## Comments

Implemented on `feat/audiobooks`. `IpaudioProvider` searches
`goldenaudiobooks.com` and `hdaudiobooks.com` through `wp/v2/search`, reads the
top hits' `wp/v2/posts/<id>?_fields=content`, and extracts the distinct
`ipaudio*.mp3` parts in natural order (the HD host's SEO-only posts are skipped,
not returned as empty books). Each part gets one `Range: bytes=0-2047` probe:
`Content-Range` gives the exact byte count and the first MPEG frame gives the
bitrate, so a row carries `partCount`, `sizeBytes`, `durationSeconds` and
`bitrateKbps` before anything is downloaded. `mirrors` has one entry per part so
the existing result → `DownloadRequest` path carries the whole set.

The queue treats the row as a set: it resolves sizes, fetches parts in order
with Range/resume, retries a failed part without restarting completed ones, and
removes the `.parts` directory on cancel. Landing writes `Folder/NN.mp3` through
the sink and inserts one narration whose chapter list is the parts in order with
durations read from the files. `land_audio_download` applies the same pairing
rule as the scan. Tests use local JSON and MP3 stubs only.
