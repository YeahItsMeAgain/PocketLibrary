/**
 * Audio search rows for the browser mock.
 *
 * Kept out of `fixtures.ts` so the shared fixture module stays inside its
 * size budget; `fixtures.ts` imports these for `mockSearch`.
 */
import type { LibgenResult } from "../types";

/** One Internet Archive item and one ipaudio post with ordered parts. */
export const MOCK_AUDIO_RESULTS: LibgenResult[] = [
  {
    md5: "ia:ready-player-one-audiobook",
    title: "Ready Player One",
    authors: ["Ernest Cline"],
    publisher: null,
    year: 2011,
    language: "English",
    pages: null,
    sizeText: "898 MB",
    sizeBytes: 941_900_000,
    extension: "audio",
    fileId: null,
    coverUrl: null,
    source: "archive.org",
    mirrors: [
      {
        label: "Internet Archive",
        url: "https://archive.org/metadata/ready-player-one-audiobook",
      },
    ],
    media: "file",
    durationSeconds: 58_920,
    bitrateKbps: 128,
    parts: [
      {
        url: "https://archive.org/download/ready-player-one-audiobook/ready-player-one.m4b",
        mirrors: [],
        bytes: 941_900_000,
        durationMs: 58_920_000,
        title: "Ready Player One",
      },
    ],
    infohash: null,
    trackers: [],
    narrator: "Wil Wheaton",
  },
  {
    md5: "ipaudio:goldenaudiobooks.com:1947",
    title: "The Whisper Man",
    authors: ["Alex North"],
    publisher: null,
    year: 2019,
    language: "English",
    pages: null,
    sizeText: "536 MB",
    sizeBytes: 562_000_000,
    extension: "mp3",
    fileId: null,
    coverUrl: null,
    source: "goldenaudiobooks.com",
    mirrors: [
      {
        label: "Part 1",
        url: "https://ipaudio.club/goln/the-whisper-man/01.mp3",
      },
      {
        label: "Part 2",
        url: "https://ipaudio.club/goln/the-whisper-man/02.mp3",
      },
    ],
    media: "set",
    durationSeconds: 34_200,
    bitrateKbps: 64,
    parts: [
      {
        url: "https://ipaudio.club/goln/the-whisper-man/01.mp3",
        mirrors: [],
        bytes: 281_000_000,
        durationMs: 17_100_000,
        title: "Part 1",
      },
      {
        url: "https://ipaudio.club/goln/the-whisper-man/02.mp3",
        mirrors: [],
        bytes: 281_000_000,
        durationMs: 17_100_000,
        title: "Part 2",
      },
    ],
    infohash: null,
    trackers: [],
    narrator: "Christopher Eccleston",
  },
];
