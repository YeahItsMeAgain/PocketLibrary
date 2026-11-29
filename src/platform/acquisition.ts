/**
 * Wire types for acquisition: a search query, its rows and result covers.
 *
 * Split from `types.ts` when the audiobook media and part fields pushed that
 * module past its size budget; `types.ts` re-exports this module, so imports
 * from `../platform` are unchanged.
 */

/** What a search should return. Mirrors `pocketlibrary_core::MediaFilter`. */
export type MediaFilter = "books" | "audio" | "both";

/** What one result is. Mirrors `pocketlibrary_core::MediaKind`. */
export type MediaKind = "book" | "file" | "set" | "torrent";

/** Mirrors `pocketlibrary_core::SearchQuery`. */
export interface SearchQuery {
  query: string;
  title: string;
  author: string;
  yearFrom: number | null;
  yearTo: number | null;
  language: string;
  format: string;
  publisher: string;
  isbn: string;
  md5: string;
  /** Books, audio, or both. The core defaults to books when omitted. */
  media?: MediaFilter;
  page: number;
}

/** One part of a narration. Mirrors `pocketlibrary_core::AudioPart`. */
export interface AudioPart {
  url: string;
  mirrors: string[];
  bytes: number | null;
  durationMs: number | null;
  title: string | null;
}

/** Mirrors `pocketlibrary_core::MirrorLink`. */
export interface MirrorLink {
  label: string;
  url: string;
}

/** Mirrors `pocketlibrary_core::LibgenResult`. */
export interface LibgenResult {
  md5: string;
  title: string;
  authors: string[];
  publisher: string | null;
  year: number | null;
  language: string | null;
  pages: number | null;
  sizeText: string;
  sizeBytes: number | null;
  extension: string;
  fileId: number | null;
  /** Absolute jacket URL on the answering mirror; null when the row has none. */
  coverUrl: string | null;
  source: string;
  mirrors: MirrorLink[];
  /** Reading file or audio row; omitted by older fixtures means a book. */
  media?: MediaKind;
  /** Whole-narration duration when the source declares one. */
  durationSeconds?: number | null;
  /** Implied average bitrate for an audio row. */
  bitrateKbps?: number | null;
  /** Parts in listening order; empty for a single file or a book. */
  parts?: AudioPart[];
  /** The torrent's info hash, for a row that downloads by BitTorrent. */
  infohash?: string | null;
  /** Trackers the torrent metadata declares. */
  trackers?: string[];
  /** Reader name when the source prints one. */
  narrator?: string | null;
}

/**
 * The opening seconds of one audio row, fetched as a bounded byte range.
 * `ready` carries the bytes as a data URL; it is never stored as a book.
 */
export type AudioPreview =
  | {
      state: "ready";
      dataUrl: string;
      mimeType: string;
      /** Playback window the bytes were cut for, in seconds. */
      seconds: number;
    }
  | { state: "unavailable"; reason: string };

/** Mirrors `pocketlibrary_core::ResultCover`. */
export type ResultCover =
  | {
      state: "found";
      dataUrl: string;
      source: string;
      width: number;
      height: number;
    }
  | { state: "none" }
  | { state: "unavailable"; message: string };
