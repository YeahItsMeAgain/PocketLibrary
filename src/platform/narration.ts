/** How a narration is stored: one MP4 container, or a folder of MP3s. */
export type NarrationShape = "m4b" | "m4a" | "mp3-set";

/** One chapter of a narration, in listening order. */
export interface NarrationChapter {
  title: string;
  startMs: number;
  durationMs: number;
}

/** Mirrors `pocketlibrary_core::Narration`. */
export interface Narration {
  bookId: number;
  shape: NarrationShape;
  /** Whole-file duration from the container, when it declares one. */
  durationMs: number | null;
  missing: boolean;
  /**
   * File names the recording expected when it went missing, in listening
   * order. Empty while every file is present.
   */
  missingFiles: string[];
  /** Chapters in listening order; a folder set has one per file. */
  chapters: NarrationChapter[];
}

/** An audio-only Book the Flip may offer as this Book's narration. */
export interface NarrationCandidate {
  bookId: number;
  title: string;
  authors: string[];
  durationMs: number | null;
  /** The audio Book's files are missing from the library folder. */
  missing: boolean;
  /** Pairing would discard labels or a position on the audio row. */
  needsConfirmation: boolean;
}

/** A text Book an audio-only Book may give its narration to. */
export interface TextCandidate {
  bookId: number;
  title: string;
  authors: string[];
}

/** Mirrors `pocketlibrary_core::PairNarrationOutcome`. */
export type PairNarrationOutcome =
  | { state: "paired"; bookId: number }
  | {
      state: "needsConfirmation";
      narrationBookId: number;
      labels: number;
      hasPosition: boolean;
    };

/** Why a narration's files could not be found. */
export type NarrationIssueReason = "missing" | "ambiguous";

/** Mirrors `pocketlibrary_core::NarrationIssue`. */
export interface NarrationIssue {
  bookId: number;
  /** File names only; never a full path. */
  files: string[];
  reason: NarrationIssueReason;
}
