/**
 * Audio search rows for the browser mock.
 *
 * Kept out of `fixtures.ts` so the shared fixture module stays inside its
 * size budget; `fixtures.ts` imports these for `mockSearch`.
 */
import type { AudioPreview, LibgenResult } from "../types";

/**
 * One AudiobookBay torrent row. The audio desk is three catalogues, and the
 * browser mock has to answer from all three so the source strip has something
 * to filter. The hash is the live Dune page's, so the row is queueable in the
 * same shape the core builds.
 */
export const MOCK_BAY_RESULT: LibgenResult = {
  md5: "torrent:061850ead3eb6f1c5c6d8420211b4bbf2d4ee3e2",
  title: "Ready Player One",
  authors: ["Ernest Cline"],
  publisher: null,
  year: 2011,
  language: "English",
  pages: null,
  sizeText: "1.12 GBs",
  sizeBytes: 1_202_590_843,
  extension: "m4b",
  fileId: null,
  coverUrl: "https://m.media-amazon.com/images/I/71-1WBgjGoL._SL1500_.jpg",
  source: "audiobookbay.lu",
  mirrors: [
    {
      label: "itorrents.net",
      url: "https://itorrents.net/torrent/061850ead3eb6f1c5c6d8420211b4bbf2d4ee3e2.torrent",
    },
    {
      label: "Magnet (built from the page hash)",
      url: "magnet:?xt=urn:btih:061850EAD3EB6F1C5C6D8420211B4BBF2D4EE3E2&dn=Ready+Player+One",
    },
  ],
  media: "torrent",
  durationSeconds: null,
  bitrateKbps: 125,
  parts: [],
  infohash: "061850EAD3EB6F1C5C6D8420211B4BBF2D4EE3E2",
  trackers: ["udp://tracker.opentrackr.org:1337/announce"],
  narrator: "Wil Wheaton",
};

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
    coverUrl:
      "https://archive.org/services/img/ready-player-one-audiobook",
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
    coverUrl:
      "https://goldenaudiobooks.com/wp-content/uploads/2020/09/51bE6SBNroL._SX318_BO1204203200.jpg",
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

/** The preview window the mock hands back, clamped like the core does. */
export const MOCK_PREVIEW_SECONDS = 45;

let mockPreviewTone: string | null = null;

/** A short, deterministic WAV so browser tests need no audio network. */
function previewToneDataUrl(): string {
  if (mockPreviewTone) return mockPreviewTone;
  const rate = 8_000;
  const samples = Math.round(rate * 1.5);
  const buffer = new ArrayBuffer(44 + samples);
  const view = new DataView(buffer);
  const ascii = (offset: number, text: string) => {
    for (let index = 0; index < text.length; index += 1) {
      view.setUint8(offset + index, text.charCodeAt(index));
    }
  };
  ascii(0, "RIFF");
  view.setUint32(4, 36 + samples, true);
  ascii(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  ascii(36, "data");
  view.setUint32(40, samples, true);
  for (let index = 0; index < samples; index += 1) {
    const value = Math.sin((2 * Math.PI * 440 * index) / rate);
    view.setUint8(44 + index, 128 + Math.round(value * 32));
  }
  const bytes = new Uint8Array(buffer);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  mockPreviewTone = `data:audio/wav;base64,${btoa(binary)}`;
  return mockPreviewTone;
}

/** Answer a preview the way a source would: a ranged clip or an honest no. */
export async function mockAudioPreview(
  result: LibgenResult,
  seconds: number,
  options: { delayMs?: number; fail?: string } = {},
): Promise<AudioPreview> {
  const window = Math.min(60, Math.max(30, Math.round(seconds)));
  if (options.delayMs) {
    await new Promise((resolve) => setTimeout(resolve, options.delayMs));
  }
  if (options.fail) {
    return { state: "unavailable", reason: options.fail };
  }
  const torrent =
    Boolean(result.infohash) ||
    result.media === "torrent" ||
    result.md5.startsWith("torrent:");
  if (torrent) {
    // The mock cannot join a swarm; it returns the same deterministic tone so
    // the sheet's preparing/playing/failed states are exercised without audio
    // from the network.
    return {
      state: "ready",
      dataUrl: previewToneDataUrl(),
      mimeType: "audio/wav",
      seconds: window,
    };
  }
  if ((result.media ?? "book") === "book") {
    return {
      state: "unavailable",
      reason: "This row is a reading file, not a recording.",
    };
  }
  const playable =
    result.parts?.find((part) => part.url)?.url ??
    result.mirrors.find((link) => /\.(mp3|m4a|m4b|ogg|opus)(\?|$)/i.test(link.url))
      ?.url;
  if (!playable) {
    return {
      state: "unavailable",
      reason: "This source listed no playable part for a preview.",
    };
  }
  return {
    state: "ready",
    dataUrl: previewToneDataUrl(),
    mimeType: "audio/wav",
    seconds: window,
  };
}
