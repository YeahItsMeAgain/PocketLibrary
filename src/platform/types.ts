/**
 * Wire and domain types for the platform seam.
 *
 * These mirror the Rust command API (`core/` and `src-tauri/`); keep them in
 * sync with the camelCase payloads those commands return.
 */
import { invoke } from "@tauri-apps/api/core";

import type {
  AlignProgressListener,
  AlignQueueListener,
  AlignStatus,
  AlignmentArtifact,
} from "./alignment";
import type {
  AudioPreview,
  LibgenResult,
  ResultCover,
  SearchQuery,
} from "./acquisition";
import type {
  Narration,
  NarrationCandidate,
  NarrationIssue,
  PairNarrationOutcome,
  TextCandidate,
} from "./narration";
export * from "./narration";

export * from "./alignment";
export * from "./acquisition";

export interface AppInfo {
  name: string;
  appVersion: string;
  schemaVersion: number;
}

export type DiagnosticLevel = "error" | "warn" | "info";

/** Mirrors `pocketlibrary_core::diagnostics::DiagnosticsSummary`. */
export interface DiagnosticsSummary {
  logBytes: number;
  logLines: number;
  errors: number;
  warnings: number;
  lastError: string | null;
  lastErrorAt: string | null;
}

/** Where the diagnostics zip went, without exposing a filesystem path. */
export interface DiagnosticsExport {
  fileName: string;
  bytes: number;
  method: "share" | "save";
  cancelled: boolean;
}

/** Mirrors `src-tauri/src/updates::UpdateCheck` (camelCase on the wire). */
export interface UpdateCheck {
  currentVersion: string;
  available: boolean;
  latestVersion?: string | null;
  notes?: string | null;
  pubDate?: string | null;
  size?: number | null;
  sha256?: string | null;
}

/** A downloaded and verified update waiting for the user to install it. */
export interface DownloadedUpdate {
  version: string;
  bytes: number;
  sha256: string;
}

/** What the Android package installer reported. */
export interface UpdateInstallResult {
  started: boolean;
}

/** Mirrors `src-tauri/src/updates::DownloadEvent`. */
export type UpdateDownloadEvent =
  | {
      event: "started";
      data: { contentLength: number | null; total: number };
    }
  | {
      event: "progress";
      data: {
        chunkLength: number;
        downloaded: number;
        contentLength: number | null;
      };
    }
  | { event: "finished"; data: { bytes: number } };
export type BookFormat = "epub" | "pdf" | "audio";
export type ReadingStatus = "unread" | "reading" | "finished";
export type ScanIssueReason =
  | "unreadable"
  | "invalid_epub"
  | "invalid_pdf"
  | "invalid_audio"
  | "drm_protected"
  | "unsupported_audio"
  | "mixed_unsupported"
  | "no_audio";

/** Mirrors `pocketlibrary_core::Book` (camelCase on the wire). */
export interface Book {
  id: number;
  contentHash: string;
  format: BookFormat;
  title: string;
  authors: string[];
  series: string | null;
  language: string | null;
  description: string | null;
  publisher: string | null;
  publishedDate: string | null;
  identifier: string | null;
  pageCount: number | null;
  addedAt: number;
  shelfId: number | null;
  slotIndex: number | null;
  readingStatus: ReadingStatus;
  /** When the reader/listener last opened it; the shelf's current-book marker. */
  lastOpenedAt?: number | null;
  labels: Label[];
  /**
   * The reader-set lean of this binding, in signed degrees; absent or `0` is
   * upright. Positive tips right. Stored in the `book_pose` side table and
   * applied by the row planner, never a column on the book.
   */
  leanDeg?: number;
  /** Persisted renderer style; absent means the default, Art. */
  spineStyle?: SpineStyle;
  /**
   * Signed foot offset in scene px, positive right. Its absence means 0.
   * Stored in the `book_pose` side table beside the lean and applied by the
   * shelf after the row plan, never a column on the book.
   */
  footOffset?: number;
  /**
   * Cached 52 x 236 strip delivered with the list payload, when one exists.
   * The shelf paints this immediately; live queue state can replace it.
   */
  spineDataUrl?: string | null;
}

/** Mirrors `pocketlibrary_core::BookDetail`. */
export interface BookDetail extends Book {
  coverDataUrl: string | null;
  enrichment: BookEnrichmentState;
}

/** What the native player is doing. */
export type PlaybackStatus =
  | "idle"
  | "buffering"
  | "playing"
  | "paused"
  | "ended"
  | "error";

/**
 * Mirrors the shell's `PlaybackState` (camelCase on the wire).
 *
 * The native service owns this state; the page only observes it. `positionMs`
 * keeps moving while the WebView is suspended, and `bookId` names the Book the
 * player is on even when the Flip that opened it is closed.
 */
export interface PlaybackState {
  bookId: number | null;
  status: PlaybackStatus;
  positionMs: number;
  durationMs: number;
  error: string | null;
  /** Playback rate; 1 is normal. Owned by the service. */
  speed: number;
  /** The armed sleep timer's chosen length in minutes; null when off. */
  sleepTimerMinutes: number | null;
  /** Milliseconds left on the armed timer; null when none is counting. */
  sleepTimerRemainingMs: number | null;
}

/** Register for playback state; resolves to an unsubscribe function. */
export type PlaybackListener = (state: PlaybackState) => void;

/**
 * Fields the Edit layer may change. Absent fields keep their current value;
 * `pageCount: null` clears the page count. Authors are trimmed and empty
 * entries are dropped at the edge.
 */
export interface BookEdit {
  title?: string;
  authors?: string[];
  pageCount?: number | null;
}

/* ------------------------------------------------------------- spine engine */

/** Which route the on-device pipeline took from the cover to text-free art. */
export type SpineRoute = "crop" | "inpaint" | "fallback";

/** The quality gate's verdict for a generated spine. */
export type SpineVerdict = "pass" | "review" | "fallback";

/** `final.crop_box_work` in art-image pixels, as the engine reports it. */
export interface SpineCropBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Mirrors the shell's `SpineArtifact` (camelCase on the wire). */
export interface SpineArtifact {
  bookId: number;
  /** Pipeline that produced this artifact; 0 means an old/stale entry. */
  pipelineVersion: number;
  route: SpineRoute;
  verdict: SpineVerdict;
  maskPercent: number;
  /** True when a missing page count forced the ~320-page width estimate. */
  pagesApproximate: boolean;
  cropBox: SpineCropBox | null;
  /** Text-free working art; `data:image/jpeg;base64,...`. */
  artDataUrl: string;
  /** 52 x 236 spine crop. */
  spineDataUrl: string;
  fallbackDataUrl: string;
  runJson: unknown;
  qaJson: unknown;
}

/** One shelf-ready strip projected from the on-disk cache. */
export interface SpineCachedStrip {
  bookId: number;
  verdict: SpineVerdict;
  /** 52 x 236 strip; `data:image/jpeg;base64,...`. */
  spineDataUrl: string;
}

/** Mirrors the shell's `SpineStatus`. */
export interface SpineStatus {
  models: "ready" | "bundled" | "missing" | "error";
  bundleId: string;
  bytes: number;
  /** Resolved model directory, or the expected directory when resolution failed. */
  modelPath: string | null;
  /** True when every required model file is present on disk. */
  modelPresent: boolean;
  error: string | null;
}

/* -------------------------------------------------- downloadable packs (ticket 05) */

/** The pinned downloadable packs, in catalog order (spine, align, dictionary). */
export type PackBundleId = "spine-v1" | "align-wav2vec2-base960h-int8-en-v1" | "dictionary-en-wordnet2025-simple-v1";
/** Mirrors the shell's `PackState` (camelCase on the wire). */
export type PackState = "missing" | "queued" | "waitingForWifi" | "waitingForNetwork" | "downloading" | "paused" | "failed" | "ready";
/** Mirrors the shell's `PackStatus` (camelCase on the wire). */
export interface PackStatus {
  bundleId: PackBundleId;
  title: string;
  state: PackState;
  receivedBytes: number;
  totalBytes: number;
  downloadBytes: number;
  error: string | null;
  online: boolean;
  metered: boolean;
}

/** One book whose automatic spine job failed and is waiting for a retry. */
export interface SpineQueueFailure {
  bookId: number;
  state: "needs-attention";
  code: string;
  error: string;
  attempts: number;
}

/** One row of the read-only Settings → Spine status table. */
export interface SpineBookDiagnostic {
  bookId: number;
  title: string;
  coverPresent: boolean;
  /** A readable artifact exists, even if it cannot paint. */
  artifactPresent: boolean;
  /** The artifact projects and its verdict is pass/review. */
  shelfStripPresent: boolean;
  /** The book's stored presentation style. */
  spineStyle: SpineStyle;
  /** True only when a usable strip exists and the style paints art. */
  paintsArt: boolean;
  /** The artifact's verdict, when readable. */
  verdict: SpineVerdict | null;
  /** Why an existing artifact cannot paint; null when it can. */
  shelfReason: string | null;
  lastError: string | null;
}

/** Mirrors the shell's `SpineDiagnostics` command payload. */
export interface SpineDiagnostics {
  status: SpineStatus;
  queue: SpineQueueState;
  /** Books whose projected strip can paint on the wall. */
  shelfReady: number;
  /** Books that actually paint: strip present and the style paints art. */
  paintable: number;
  /** Books with a readable artifact on disk. */
  artifactsPresent: number;
  books: SpineBookDiagnostic[];
}

/* ------------------------------------------------------- automatic queue */

/** The three renderer styles. Persisted per book in `books.spine_style`. */
export type SpineStyle = "art" | "cloth" | "typography";

/** A pipeline stage the queue reports while a book is being prepared. */
export type SpineStage = "art" | "text" | "check";

/** Mirrors the shell's `SpineQueueState` (camelCase on the wire). */
export interface SpineQueueState {
  running: boolean;
  paused: boolean;
  pending: number;
  completed: number;
  failed: number;
  currentBookId: number | null;
  stage: SpineStage | null;
  /**
   * True only while the existing library has never been queued for the
   * current model bundle; the shell clears it once the backfill has run.
   */
  backfillPending: boolean;
  /** Failed books that stay visible until Retry clears them. */
  attention: SpineQueueFailure[];
}

/** Payload of `spine://progress`, one per stage. */
export interface SpineProgress {
  bookId: number;
  stage: SpineStage;
  index: number;
  total: number;
}

/** Register for queue state transitions; resolves to an unsubscribe function. */
export type SpineQueueListener = (state: SpineQueueState) => void;
/** Register for per-stage progress; resolves to an unsubscribe function. */
export type SpineProgressListener = (progress: SpineProgress) => void;

export type EnrichmentMode = "off" | "ask" | "automatic";

export interface EnrichmentSettings {
  mode: EnrichmentMode;
  sourceLabel: string;
  sourceUrl: string;
  batchLimit: number;
}

export interface EnrichmentAttribution {
  label: string;
  url: string;
  fields: string[];
}

export interface EnrichmentCandidate {
  key: string;
  source: string;
  title: string;
  authors: string[];
  year: number | null;
  publisher: string | null;
  hasCover: boolean;
  coverDataUrl: string | null;
  sourceUrl: string;
}

export type EnrichmentOutcome =
  | {
      state: "applied";
      source: string;
      fields: string[];
      attribution: EnrichmentAttribution | null;
    }
  | {
      state: "needsReview";
      candidates: EnrichmentCandidate[];
      attribution: EnrichmentAttribution;
    }
  | { state: "noMatch"; source: string; reason: string }
  | {
      state: "unavailable";
      source: string;
      code: string;
      message: string;
      retryAfterSeconds?: number;
    }
  | { state: "cancelled" };

/** Mirrors `pocketlibrary_core::DefineSource`. */
export type DefineSource = "offline" | "online" | "none";
/** Mirrors `pocketlibrary_core::DefineMissReason`. */
export type DefineMissReason = "not_found" | "offline" | "unavailable";

/** Mirrors `pocketlibrary_core::DefineSense`. */
export interface DefineSense {
  partOfSpeech: string;
  gloss: string;
  example: string | null;
}

/** Mirrors `pocketlibrary_core::DefineOutcome`. */
export interface DefineOutcome {
  /** The normalised word that was asked for. */
  word: string;
  found: boolean;
  /** The lemma the senses belong to (`ran` → `run`). */
  headword: string | null;
  /** The plain-language description, when a bundled source has one. */
  simple: string | null;
  ipa: string | null;
  senses: DefineSense[];
  source: DefineSource;
  /** True for an answer served from the local online-hit cache. */
  cached: boolean;
  reason: DefineMissReason | null;
}

export interface BookEnrichmentState {
  hasFileCover: boolean;
  fileCoverSource: CoverSource | null;
  coverSource: CoverSource | null;
  coverManual: boolean;
  descriptionSource: string | null;
  descriptionUrl: string | null;
  coverUrl: string | null;
  hasGap: boolean;
  attribution: EnrichmentAttribution | null;
}

export type CoverSource =
  | "embedded"
  | "rendered"
  | "generated"
  | "open_library"
  | "internet_archive"
  | "device"
  | "audiobookbay";

export interface CoverOption {
  key: string;
  source: string;
  label: string;
  detail: string | null;
  previewDataUrl: string | null;
  isCurrent: boolean;
  isOriginal: boolean;
  candidateKey?: string;
  providerCoverKey?: string;
  sourceUrl?: string;
  warning?: string;
}

export interface CoverChoices {
  current: CoverOption | null;
  original: CoverOption;
  online: CoverOption[];
  sourceLabel: string;
}

export type CoverLookupOutcome =
  | {
      state: "found";
      candidates: CoverOption[];
      attribution: EnrichmentAttribution;
    }
  | {
      state: "unavailable";
      source: string;
      code: string;
      message: string;
      retryAfterSeconds?: number;
    }
  | { state: "noMatch"; source: string; reason: string }
  | { state: "cancelled" };

export interface DeviceCoverPreview {
  token: string;
  previewDataUrl: string;
  width: number;
  height: number;
  warning: string | null;
}

/** A reusable coloured label. */
export interface Label {
  id: number;
  name: string;
  colour: string;
  createdAt: number;
}

/** A label with the number of books wearing it. */
export interface LabelUsage extends Label {
  bookCount: number;
}

/** Mirrors `pocketlibrary_core::ReadingState`. */
export interface ReadingState {
  status: ReadingStatus;
  statusSource: "auto" | "manual";
  progress: number;
  locator: string | null;
  /** The narration's exact millisecond; `locator` is the reader's document. */
  audioPositionMs: number | null;
}

/** Mirrors `pocketlibrary_core::Bookmark` (a `kind='bookmark'` annotation). */
export interface Bookmark {
  id: number;
  bookId: number;
  locator: string;
  createdAt: number;
}

export type AnnotationKind = "highlight" | "note";

/** Mirrors `pocketlibrary_core::Annotation`. */
export interface Annotation {
  id: number;
  bookId: number;
  kind: AnnotationKind;
  colour: string | null;
  note: string | null;
  locator: string;
  createdAt: number;
  updatedAt: number;
}

/** Fields an edit or anchor repair may change; absent fields are kept. */
export interface AnnotationPatch {
  colour?: string;
  note?: string;
  locator?: string;
}

/** The fixed label palette; no free colour picker. */
export const LABEL_PALETTE: ReadonlyArray<{ name: string; colour: string }> = [
  { name: "Oxblood", colour: "#6e2630" },
  { name: "Forest", colour: "#294735" },
  { name: "Mustard", colour: "#6b4d18" },
  { name: "Ink blue", colour: "#26384f" },
  { name: "Sepia", colour: "#57402d" },
  { name: "Plum", colour: "#4a2a45" },
  { name: "Teal", colour: "#214d4c" },
  { name: "Charcoal", colour: "#333336" },
];

/** Mirrors `pocketlibrary_core::ScanIssue`. */
export interface ScanIssue {
  name: string;
  reason: ScanIssueReason;
}

/** Mirrors `pocketlibrary_core::Shelf`. */
export interface Shelf {
  id: number;
  ordinal: number;
  /** The board's width budget in CSS pixels; a shelf is full when it is spent. */
  widthPx: number;
}

/**
 * Where an object stands: `behind` or `front` of one book, `board` as a row
 * item, or `top` of a pile it names. `top` seats the object on the pile's
 * *painted* top face, not the base book's declared box.
 */
export type ShelfObjectDepth = "behind" | "board" | "front" | "top";

/** The little objects the reader may stand on a shelf. */
export type ShelfObjectKind = "plant" | "candle" | "frame" | "skull" | "car"
  | "lantern" | "hourglass" | "alarmclock" | "globe" | "owl" | "photo" | "dragon";

/** Which cat print a `frame` stands. */
export type ShelfPrintVariant = "current" | "profile" | "sleep";

/** The moulding a `photo` kind is framed in. */
export type ShelfPhotoFinish = "black" | "gilt" | "walnut" | "silver";

/** A styled kind's dressing, as sent to place/update (a frame reads
 * `printVariant`; a photo reads the rest). */
export interface ShelfObjectStyleInput {
  printVariant?: ShelfPrintVariant;
  finish?: ShelfPhotoFinish;
  mat?: boolean;
  cropZoom?: number;
  panX?: number;
  panY?: number;
  imageDataUrl?: string | null;
}

/** A framed photo's complete dressing, as the Edit picture page edits it. */
export interface ShelfPictureStyle {
  finish: ShelfPhotoFinish;
  mat: boolean;
  cropZoom: number;
  panX: number;
  panY: number;
  imageDataUrl: string | null;
}

/**
 * Mirrors `pocketlibrary_core::ShelfObject`.
 *
 * A `board` object spends row width; a `behind` or `front` one spends none and
 * overlaps `anchorBookId`. `x` is the horizontal offset of the object's left
 * edge from that book's left edge, in CSS pixels; on the board it is the free
 * offset from its seam seat (its flex slot), so the painted box is seat + `x`; on top it is measured at the pile's reference yaw so the object rides its host band's turn (see `topObjectLeftPx`).
 */
export interface ShelfObject {
  id: number;
  shelfId: number;
  kind: ShelfObjectKind;
  depth: ShelfObjectDepth;
  /**
   * The book this object describes; `null` only for a board object.
   *
   * On the wire this is `bookId`, because it mirrors
   * `pocketlibrary_core::ShelfObject::book_id` through serde's camelCase. The
   * platform seam's *methods* call the same value `anchorBookId`, which reads
   * better at the call site; that is a parameter name, not this field.
   */
  bookId: number | null;
  /**
   * A board object's row position: it stands immediately after this book.
   * `null` means after the whole row. Anchored depths (`behind`/`front`/`top`)
   * always carry `null` here; their `bookId` is the anchor.
   */
  afterBookId?: number | null;
  /** Left-edge offset from the anchor's left edge, in CSS pixels. */
  x: number;
  /**
   * The reader-set uniform size: percent of the catalogue box, 40–200,
   * proportions always kept. Absent on rows written before object
   * scale (schema 22) and on mock fixtures that never set it — read as
   * 100. Pose, not placement: it never changes shelf, depth or anchor.
   */
  scalePct?: number;
  /** Cat print / photo dressing (schema 20); concrete on stored rows. */
  printVariant?: ShelfPrintVariant;
  finish?: ShelfPhotoFinish;
  mat?: boolean;
  cropZoom?: number;
  panX?: number;
  panY?: number;
  imageDataUrl?: string | null;
}

/** One band of a pile: a book lying flat, bottom-first. */
export interface StackBand {
  bookId: number;
  /** Bottom-first: `0` rests on the shelf. */
  position: number;
  /** Turn in the shelf plane, signed degrees. */
  yawDeg: number;
  /** Sideways slide inside the pile, CSS pixels. */
  dxPx: number;
  /** Toward or away from the room, CSS pixels. */
  dzPx: number;
}

/**
 * Mirrors `pocketlibrary_core::ShelfStack`.
 *
 * A pile takes the row's width as one item; `stackId` is the bottom book's id,
 * so a pile is addressed by the book the reader put down.
 */
export interface ShelfStack {
  stackId: number;
  shelfId: number;
  /** Bands in `position` order, bottom first. */
  bands: StackBand[];
}

/** Mirrors `pocketlibrary_core::Room`. */
export interface Room {
  shelfId: number;
  /** The board's budget. */
  widthPx: number;
  /** What the books currently on it spend, gaps included. */
  usedPx: number;
  /** What is left of the budget, never negative. */
  freePx: number;
}

/** Mirrors `pocketlibrary_core::Placement`. */
export interface Placement {
  bookId: number;
  shelfId: number;
  shelfOrdinal: number;
  appendedShelf: boolean;
}

/** Mirrors `pocketlibrary_core::LibraryState`. */
export type LibraryState = "needsFolder" | "ready" | "disconnected";

/** Mirrors `pocketlibrary_core::LibraryStatus`. */
export interface LibraryStatus {
  state: LibraryState;
  folderName: string | null;
}

/** Mirrors `pocketlibrary_core::BackupPreview`. */
export interface BackupPreview {
  matched: number;
  new: number;
}

export type BackupMode = "merge" | "replace";

/** Mirrors `pocketlibrary_core::BackupReport`. */
export interface BackupReport {
  mode: BackupMode;
  matched: number;
  new: number;
  skipped: number;
  replaced: number;
}

/** What the shell wrote through the system save picker. */
export interface BackupExport {
  fileName: string;
  bytes: number;
  books: number;
}

/** An archive picked and inspected by the shell, kept behind an opaque token. */
export interface BackupSelection {
  token: string;
  fileName: string;
  preview: BackupPreview;
}

/** Mirrors `pocketlibrary_core::ScanReport`. */
export interface ScanReport {
  total: number;
  added: number;
  /** Known books whose local path was filled in or changed by this scan. */
  relinked: number;
  removed: number;
  duplicates: number;
  skipped: ScanIssue[];
  /** Narrations whose files could not be found, with the names expected. */
  narrationIssues: NarrationIssue[];
  placements: Placement[];
}

/** The naming pattern used until the user saves another one. */
export const DEFAULT_DOWNLOAD_NAMING = "{author} - {title} ({year})";

/** What an import changed, plus the rescan that re-linked imported books. */
export interface BackupImport {
  report: BackupReport;
  scan: ScanReport | null;
  scanError: string | null;
}

/** Mirrors `pocketlibrary_core::ApiError` (camelCase on the wire). */
export interface ApiError {
  code: string;
  message: string;
}

/** Mirrors `pocketlibrary_core::MirrorHealth`. */
export interface MirrorHealth {
  host: string;
  failures: number;
  coolingDown: boolean;
  lastSuccess: boolean;
}

/** Mirrors `pocketlibrary_core::SourceState`. */
export type SourceState =
  | "up"
  | "degraded"
  | "protected"
  | "down"
  | "unknown";

/** One domain in a SLUM snapshot. Mirrors `SourceDomainView`. */
export interface SourceDomainView {
  host: string;
  base: string;
  state: SourceState;
  protection: string | null;
  lastChecked: string | null;
  latencyMs: number | null;
  /** True when this domain is currently a Libgen search candidate. */
  adopted: boolean;
}

export interface SourceGroup {
  id: string;
  domains: SourceDomainView[];
}

/** Mirrors `pocketlibrary_core::SourceStatus`. */
export interface SourceStatus {
  generatedAt: string | null;
  /** Unix seconds. */
  refreshedAt: number | null;
  stale: boolean;
  lastError: string | null;
  /** Adopted Libgen base URLs. */
  active: string[];
  groups: SourceGroup[];
}

/** Mirrors `pocketlibrary_core::DownloadPhase`. */
export type DownloadPhase =
  | "queued"
  | "resolving"
  | "connecting"
  | "downloading"
  | "verifying"
  | "landing"
  | "preparing";

/** Mirrors `pocketlibrary_core::DownloadState`. */
export type DownloadState = "queued" | "running" | "completed" | "failed" | "cancelled";

/** Mirrors `pocketlibrary_core::Download`. */
export interface Download {
  id: number;
  md5: string;
  title: string;
  authors: string[];
  year: number | null;
  format: BookFormat;
  source: string;
  mirrorUrls: string[];
  state: DownloadState;
  /** Host currently serving, or last tried by, this download. */
  mirror: string | null;
  /** What the worker is doing right now; null on a terminal row. */
  phase: DownloadPhase | null;
  bytes: number;
  totalBytes: number | null;
  /** 1-based part in a multi-file set; null for a single file. */
  partNumber: number | null;
  /** How many parts the set has; null for a single file or a torrent. */
  partCount: number | null;
  error: string | null;
  errorCode: string | null;
  bookId: number | null;
  filename: string | null;
  createdAt: number;
  finishedAt: number | null;
}

/** Mirrors `pocketlibrary_core::DownloadRequest`. */
export interface DownloadRequest {
  md5: string;
  title: string;
  authors: string[];
  year: number | null;
  format: BookFormat;
  source: string;
  mirrorUrls: string[];
  /** The result's jacket, applied once when the download lands. */
  coverUrl?: string | null;
}

/** Mirrors `pocketlibrary_core::SourceReportState`. */
export type SourceReportState = "ok" | "failed" | "skipped";

/** Mirrors `pocketlibrary_core::SourceReport`. */
export interface SourceReport {
  id: string;
  label: string;
  state: SourceReportState;
  /** Rows this source produced on the page before client filters. */
  count: number;
  error: string | null;
  /** Fields the source cannot express itself; filtered on the page instead. */
  ignored: string[];
}

/** Mirrors `pocketlibrary_core::SearchPage`. */
export interface SearchPage {
  results: LibgenResult[];
  page: number;
  perPage: number;
  total: number;
  totalIsExact: boolean;
  onPageBeforeFilters: number;
  rowsReturned: number;
  unsupportedRows: number;
  filtersApplied: boolean;
  sourceMirror: string;
  health: MirrorHealth[];
  /** Per-catalogue answer for a merged search; empty for Libgen alone. */
  sources: SourceReport[];
}

/** Narrow an unknown rejection from `invoke` to the command API error shape. */
export function isApiError(error: unknown): error is ApiError {
  if (typeof error !== "object" || error === null) return false;
  const candidate = error as { code?: unknown; message?: unknown };
  return (
    typeof candidate.code === "string" && typeof candidate.message === "string"
  );
}

/** True when the chosen library folder is no longer reachable. */
export function isLibraryUnavailable(error: unknown): error is ApiError {
  return isApiError(error) && error.code === "library_unavailable";
}

export interface Platform {
  appInfo(): Promise<AppInfo>;
  searchLibgen(query: SearchQuery): Promise<SearchPage>;
  /** Libgen plus Memory of the World for every text search. */
  searchCatalog(query: SearchQuery): Promise<SearchPage>;
  /**
   * The opening seconds of one audio row. HTTP rows are a bounded range;
   * torrent rows read only the container index and opening audio from the
   * swarm, then stop the session. Nothing is added to the library.
   */
  audioPreview(result: LibgenResult, seconds?: number): Promise<AudioPreview>;
  /** Stop a preview that is still preparing and remove its temp data. */
  cancelAudioPreview(key: string): Promise<void>;
  sourceStatus(): Promise<SourceStatus>;
  refreshSources(): Promise<SourceStatus>;
  resultCover(
    md5: string,
    coverUrl: string | null,
    size?: "thumb" | "full",
  ): Promise<ResultCover>;
  enqueueDownload(request: DownloadRequest): Promise<Download>;
  listDownloads(): Promise<Download[]>;
  cancelDownload(id: number): Promise<void>;
  retryDownload(id: number): Promise<Download>;
  /**
   * Hand a running torrent row to Android's `dataSync` foreground service so
   * the transfer survives the screen going off (ADR 0010). The service draws
   * only a notification and holds a wake lock; the queue owns the bytes.
   * A no-op in the browser and on desktop.
   */
  downloadServiceStart(
    downloadId: number,
    title: string,
    totalBytes: number | null,
  ): Promise<void>;
  /** Advance that notification's bar; the page is the only byte source. */
  downloadServiceProgress(
    bytes: number,
    totalBytes: number | null,
  ): Promise<void>;
  /** Replace the bar with one short completion line. */
  downloadServiceFinish(message: string): Promise<void>;
  /** Remove the notification and release the wake lock. */
  downloadServiceStop(): Promise<void>;
  listBooks(): Promise<Book[]>;
  listShelves(): Promise<Shelf[]>;
  getBookDetail(id: number): Promise<BookDetail>;
  /** The recording attached to a Book, when it has one. */
  narration(bookId: number): Promise<Narration | null>;
  /** Audio-only Books the Flip may pair with this Book. */
  narrationCandidates(bookId: number): Promise<NarrationCandidate[]>;
  /** Text Books an audio-only Book may give its narration to. */
  textCandidates(narrationBookId: number): Promise<TextCandidate[]>;
  /** Move an audio-only Book's narration onto this Book. */
  pairNarration(
    bookId: number,
    narrationBookId: number,
    confirm?: boolean,
  ): Promise<PairNarrationOutcome>;
  /** Return a paired Book's narration to an audio-only Book. */
  unpairNarration(bookId: number): Promise<number>;
  /** Rescan now, relinking a missing narration if its files can be found. */
  relinkNarration(bookId: number): Promise<ScanReport>;
  /** Start a Book's narration, or resume the current one. */
  playbackPlay(bookId: number, positionMs?: number): Promise<PlaybackState>;
  /** Pause the native player, keeping its Book and position. */
  playbackPause(): Promise<PlaybackState>;
  /** Stop and unload: the transport is put away, not held paused. */
  playbackStop(): Promise<PlaybackState>;
  /** Seek the native player to a position in the narration. */
  playbackSeek(positionMs: number): Promise<PlaybackState>;
  /** Change the service's playback rate; it persists for the next start. */
  playbackSetSpeed(speed: number): Promise<PlaybackState>;
  /** Arm, change or clear the service-owned sleep timer. */
  playbackSetSleepTimer(minutes: number | null): Promise<PlaybackState>;
  /** Read the service's state, not the page's belief about it. */
  playbackState(): Promise<PlaybackState>;
  /**
   * The same read, without announcing it to every surface.
   *
   * Follow asks the player where it is several times a second so the page can
   * turn on the sentence boundary; broadcasting each read would re-render the
   * whole shell four times a second for no visible change. Absent on a shell
   * that only has the announcing command, where the reader falls back to it.
   */
  playbackPosition?(): Promise<PlaybackState>;
  /**
   * Keep the screen awake while a narration is being read along.
   *
   * Android locks the screen under a listener who is following the page, even
   * though the media service keeps playing. This flags the window, is scoped to
   * the foreground, and is released the moment the reader pauses or leaves;
   * it is not a wake lock. Absent on a shell with no such idea, where the
   * deadline is simply the platform's own.
   */
  playbackKeepScreenOn?(on: boolean): Promise<void>;
  /** Subscribe to `playback://state`; resolves to an unsubscribe function. */
  onPlayback(handler: PlaybackListener): Promise<() => void>;
  /** The alignment worker, the model bundle and the current stage. */
  alignStatus(): Promise<AlignStatus>;
  /** Pause or resume the alignment worker; the player also pauses it. */
  alignPause(paused: boolean): Promise<void>;
  /** Stop the worker, keeping every completed chapter. */
  alignStop(): Promise<void>;
  /** Queue a paired Book at the chapter being listened to. */
  alignBook(bookId: number): Promise<void>;
  /** The cached map for this Book, when one exists. */
  alignArtifact(bookId: number): Promise<AlignmentArtifact | null>;
  /** Subscribe to `align://queue`; resolves to an unsubscribe function. */
  onAlignQueue(handler: AlignQueueListener): Promise<() => void>;
  /** Subscribe to `align://progress`; resolves to an unsubscribe function. */
  onAlignProgress(handler: AlignProgressListener): Promise<() => void>;
  editBook(bookId: number, changes: BookEdit): Promise<BookDetail>;
  enrichmentSettings(): Promise<EnrichmentSettings>;
  setEnrichmentMode(mode: EnrichmentMode): Promise<EnrichmentSettings>;
  lookupEnrichment(bookId: number, force?: boolean): Promise<EnrichmentOutcome>;
  /**
   * Look one word up in the bundled offline dictionary, falling back to an
   * online dictionary on a miss (the hit is cached locally). Only the word
   * leaves the device. A miss is an outcome, not a rejection: `reason`
   * says whether it was absent everywhere, unreachable, or unavailable.
   */
  defineWord(word: string): Promise<DefineOutcome>;
  acceptEnrichmentCandidate(
    bookId: number,
    key: string,
  ): Promise<EnrichmentOutcome>;
  cancelEnrichment(bookId: number): Promise<void>;
  editBlurb(bookId: number, text: string | null): Promise<void>;
  revertEnrichment(bookId: number): Promise<void>;
  enrichmentTargets(limit: number): Promise<Book[]>;
  coverChoices(bookId: number): Promise<CoverChoices>;
  lookupCoverCandidates(bookId: number): Promise<CoverLookupOutcome>;
  applyCoverChoice(
    bookId: number,
    choice: CoverOption,
    acknowledged?: boolean,
  ): Promise<void>;
  chooseDeviceCover(bookId: number): Promise<DeviceCoverPreview | null>;
  applyDeviceCover(
    bookId: number,
    token: string,
    acknowledged?: boolean,
  ): Promise<void>;
  resetCover(bookId: number): Promise<void>;
  libraryStatus(): Promise<LibraryStatus>;
  chooseLibraryFolder(): Promise<LibraryStatus>;
  rescanLibrary(): Promise<ScanReport>;
  /** Ask the shell to file the library while the app is in the background. */
  tidyLibraryQuietly(): Promise<void>;
  createShelf(widthPx: number): Promise<Shelf>;
  /**
   * Insert a shelf at one ordinal, shifting later shelves up.
   *
   * The exact inverse of `deleteShelf` for Undo: the restored shelf keeps its
   * old place and width instead of being appended at the end.
   */
  createShelfAt(widthPx: number, ordinal: number): Promise<Shelf>;
  setShelfWidth(shelfId: number, widthPx: number): Promise<number>;
  /**
   * Delete one empty shelf and close the ordinal gap it leaves.
   *
   * The last remaining shelf is refused (`last_shelf`). A shelf holding any
   * book, pile or object is refused (`shelf_not_empty`) with the counts in the
   * message; nothing is evicted as a side effect.
   */
  deleteShelf(shelfId: number): Promise<void>;
  shelfRoom(shelfId: number): Promise<Room>;
  /** Every object standing on any shelf, in creation order. */
  listShelfObjects(): Promise<ShelfObject[]>;
  /**
   * Stand an object on a shelf at one depth.
   *
   * A `board` object must fit the shelf's width budget; a `behind` or `front`
   * object needs the book it is anchored to. Either refusal carries the px
   * that were short, and never silently becomes another depth.
   */
  placeShelfObject(
    shelfId: number,
    kind: ShelfObjectKind,
    depth: ShelfObjectDepth,
    anchorBookId: number | null,
    x?: number,
    afterBookId?: number | null,
    style?: ShelfObjectStyleInput,
  ): Promise<ShelfObject>;
  /** Re-dress a framed photo from its Edit picture page. */
  updateShelfObjectPicture(
    objectId: number,
    style: ShelfObjectStyleInput,
  ): Promise<ShelfObject>;
  /**
   * Set an object's uniform scale percent (40–200). A `board` object
   * that outgrows the shelf's room or would paint over a neighbour is
   * refused with the numbers, exactly as a placement is.
   */
  resizeShelfObject(objectId: number, scalePct: number): Promise<ShelfObject>;
  /**
   * Decode a chosen photo's bytes to a bounded JPEG data URL in the shell,
   * longest edge at most `maxEdge` px. The last resort behind the WebView's
   * own decoders: Android platform decoders accept HEIC/HEIF and AVIF files
   * a WebView `<img>` refuses. `null` when no shell decoder could read the
   * bytes (the browser mock has none; its WebView paths run first anyway).
   */
  decodePictureImage(
    bytes: Uint8Array,
    maxEdge?: number,
  ): Promise<string | null>;
  /**
   * Move an object to another depth, book or shelf (the shelf change and the
   * new seat commit together; an occupied anchored depth bumps onto the board).
   * One object per anchor per depth: attaching over an occupied depth bumps
   * that object onto the board, and the board must have room for it.
   */
  moveShelfObject(
    objectId: number,
    depth: ShelfObjectDepth,
    anchorBookId: number | null,
    x?: number,
    afterBookId?: number | null,
    shelfId?: number | null,
  ): Promise<ShelfObject>;
  /** Take one object off the shelf. */
  removeShelfObject(objectId: number): Promise<void>;
  /** Every pile on every shelf, bands bottom-first. */
  listStacks(): Promise<ShelfStack[]>;
  /**
   * Lay `bookIds` flat as one pile, bottom-first. All the books must stand on
   * the same shelf and none may already be in a pile. A pile that would not fit
   * the shelf's width is refused with the px it needs and the px that are free.
   */
  formStack(bookIds: number[]): Promise<ShelfStack>;
  /** Lay one standing book onto an existing pile, bottom-first at `position`. */
  addToStack(bookId: number, stackId: number, position: number): Promise<ShelfStack>;
  /** Move one band to a new bottom-first position in its pile. */
  moveStackBand(bookId: number, position: number): Promise<ShelfStack>;
  /** Set one band's turn and stagger, within the camera's range. */
  poseStackBand(
    bookId: number,
    yawDeg: number,
    dxPx: number,
    dzPx: number,
  ): Promise<StackBand>;
  /** Stand one band back up; a pile of one is dissolved too. */
  liftStackBand(bookId: number): Promise<void>;
  getDownloadNaming(): Promise<string>;
  setDownloadNaming(pattern: string): Promise<string>;
  moveBook(bookId: number, shelfId: number, slotIndex: number): Promise<void>;
  deleteBook(bookId: number, deleteFile?: boolean): Promise<void>;
  listLabels(): Promise<LabelUsage[]>;
  createLabel(name: string, colour: string): Promise<Label>;
  renameLabel(labelId: number, name: string): Promise<Label>;
  recolourLabel(labelId: number, colour: string): Promise<Label>;
  deleteLabel(labelId: number): Promise<void>;
  attachLabel(bookId: number, labelId: number): Promise<void>;
  detachLabel(bookId: number, labelId: number): Promise<void>;
  readingState(bookId: number): Promise<ReadingState>;
  setReadingStatus(bookId: number, status: ReadingStatus): Promise<void>;
  readBook(bookId: number): Promise<ArrayBuffer>;
  recordOpen(bookId: number): Promise<void>;
  recordProgress(
    bookId: number,
    progress: number,
    locator: string | null,
  ): Promise<ReadingStatus>;
  listBookmarks(bookId: number): Promise<Bookmark[]>;
  addBookmark(bookId: number, locator: string): Promise<Bookmark>;
  deleteBookmark(bookId: number, bookmarkId: number): Promise<void>;
  listAnnotations(bookId: number): Promise<Annotation[]>;
  createAnnotation(
    bookId: number,
    kind: AnnotationKind,
    colour: string | null,
    note: string | null,
    locator: string,
  ): Promise<Annotation>;
  updateAnnotation(
    bookId: number,
    annotationId: number,
    patch: AnnotationPatch,
  ): Promise<Annotation>;
  deleteAnnotation(bookId: number, annotationId: number): Promise<void>;
  exportBackup(): Promise<BackupExport | null>;
  previewBackup(): Promise<BackupSelection | null>;
  importBackup(token: string, mode: BackupMode): Promise<BackupImport>;
  openBookExternally(bookId: number): Promise<void>;
  /** Add a JS-side event to the local diagnostics log. */
  logDiagnostic(
    level: DiagnosticLevel,
    event: string,
    message: string,
  ): Promise<void>;
  diagnosticsSummary(): Promise<DiagnosticsSummary>;
  /** One bounded plain-text report, including recent failures and spine.log. */
  diagnosticsText(): Promise<string>;
  clearDiagnostics(): Promise<void>;
  /** Export the zip through the share sheet, falling back to the save picker. */
  sendDiagnostics(): Promise<DiagnosticsExport>;
  /** Fetch update metadata only; nothing downloads until asked. */
  checkForUpdate(): Promise<UpdateCheck>;
  /** Download and verify the release from the most recent check. */
  downloadUpdate(
    onEvent: (event: UpdateDownloadEvent) => void,
  ): Promise<DownloadedUpdate>;
  /** Open the Android package installer for the verified download. */
  installUpdate(): Promise<UpdateInstallResult>;
  /** Run the on-device spine pipeline for a book, reusing the cache. */
  spineGenerate(bookId: number): Promise<SpineArtifact>;
  /** Load an existing result without running the pipeline; `null` if none. */
  spineArtifact(bookId: number): Promise<SpineArtifact | null>;
  /**
   * Project every shelf-eligible cached strip for the wall. Scans the cache
   * only: never runs inference and never hashes a cover. Fallback artifacts
   * are reported by `spineDiagnostics`, not hydrated as ready art.
   */
  spineCachedStrips(): Promise<SpineCachedStrip[]>;
  /** Whether the required model bundle is installed and usable. */
  spineStatus(): Promise<SpineStatus>;
  /** Read engine, queue and per-book cache state without changing anything. */
  spineDiagnostics(): Promise<SpineDiagnostics>;
  /** Queue books for automatic preparation; dedupes and skips cached. */
  spineEnqueue(bookIds: number[]): Promise<void>;
  /** Clear each failed state, then queue the books again. */
  spineRetry(bookIds: number[]): Promise<void>;
  /** The worker's current counts and stage. */
  spineQueue(): Promise<SpineQueueState>;
  /** Reader-open pause; manual generation still runs. */
  spinePause(paused: boolean): Promise<void>;
  /** Persist a book's renderer style. */
  spineSetStyle(bookId: number, style: SpineStyle): Promise<void>;
  /** The reader-set lean of one book, signed degrees; `0` is upright. */
  getBookLean(bookId: number): Promise<number>;
  /**
   * Persist a reader-set lean, or clear it with `0`. An angle beyond the fixed
   * maximum is refused, never clamped.
   */
  setBookLean(bookId: number, leanDeg: number): Promise<void>;
  /** The reader-set foot offset of one book, in scene px; `0` is flush. */
  getBookFootOffset(bookId: number): Promise<number>;
  /**
   * Persist a reader-set foot offset, or clear it with `0`. A value beyond the
   * fixed maximum is refused, never clamped.
   */
  setBookFootOffset(bookId: number, footOffset: number): Promise<void>;
  /** Subscribe to `spine://queue`; resolves to an unsubscribe function. */
  onSpineQueue(handler: SpineQueueListener): Promise<() => void>;
  /** Subscribe to `spine://progress`; resolves to an unsubscribe function. */
  onSpineProgress(handler: SpineProgressListener): Promise<() => void>;
  /** Every pinned pack's state, in catalog order; re-derived from disk. */
  packStatus(): Promise<PackStatus[]>;
  /** Tap on Download; without `allowMetered` metered parks in `waitingForWifi`. */
  packDownload(bundleId: PackBundleId, allowMetered: boolean): Promise<PackStatus>;
  /** Stop now, keep resumable bytes; never auto-resumes. */
  packPause(bundleId: PackBundleId): Promise<PackStatus>;
  /** Stop now, withdraw intent; resumable bytes are kept. */
  packCancel(bundleId: PackBundleId): Promise<PackStatus>;
}

export type Invoke = typeof invoke;
