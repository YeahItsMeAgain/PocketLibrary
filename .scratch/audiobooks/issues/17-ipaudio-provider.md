# 17: Goldenaudiobooks and HDAudiobooks as a provider

**What to build:** Search for a modern title and get it: the provider returns the
book with its part count, total size and bitrate, and downloading fetches every
part directly as one narration with its parts in order.

**Blocked by:** 07, 01

**Status:** ready-for-agent

- [ ] Search returns title, part count, total bytes and implied bitrate for a query.
- [ ] A result can be downloaded part by part with range/resume, per-part failover, and cancel that removes the partial files.
- [ ] The parts land as one narration in page order, with duration taken from the files.
- [ ] The result shows its bitrate before the download starts, so a low-bitrate copy is a choice rather than a surprise.
- [ ] The narration follows the same pairing rule as any other import.
