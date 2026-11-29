/**
 * Fixtures and shared helpers for the browser mock of the platform seam:
 * sample covers, sample search results, mock configuration and the storage
 * helpers the mock's command bodies read. Kept apart from the adapter itself
 * so the adapter and its data can be read separately.
 */
import { SPINE_HEIGHT, SPINE_WIDTH } from "../../spineSpec";
import type { MockAlignConfig } from "./align";
import { MOCK_AUDIO_RESULTS } from "./audioFixtures";
import type { SavedDiagnostics, SharedDiagnostics } from "../shared";
import type { MockCoverConfig } from "../mockCover";
import type {
  ApiError,
  AppInfo,
  BackupExport,
  BackupPreview,
  BackupReport,
  Book,
  CoverLookupOutcome,
  CoverOption,
  DeviceCoverPreview,
  DiagnosticLevel,
  DiagnosticsSummary,
  EnrichmentMode,
  EnrichmentOutcome,
  Label,
  LibgenResult,
  LibraryState,
  Narration,
  ReadingStatus,
  SearchPage,
  SearchQuery,
  Shelf,
  SpineArtifact,
  SpineCropBox,
  SpineRoute,
  SpineStatus,
  SourceStatus,
  SpineStyle,
  SpineVerdict,
} from "../types";

export const MOCK_APP_INFO: AppInfo = {
  name: "PocketLibrary",
  appVersion: "0.1.27",
  schemaVersion: 13,
};

export const MOCK_COVER =
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="300" height="450" viewBox="0 0 300 450">' +
      '<rect width="300" height="450" fill="#1a0d1c"/>' +
      '<rect x="18" y="18" width="264" height="414" fill="none" stroke="#c9a86a" stroke-width="2"/>' +
      '<path d="M150 150 L190 225 L150 300 L110 225 Z" fill="none" stroke="#c9a86a" stroke-width="2"/>' +
      "</svg>",
  );

export const MOCK_ALT_COVER =
  "data:image/svg+xml;utf8," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="300" height="450" viewBox="0 0 300 450">' +
      '<rect width="300" height="450" fill="#294735"/>' +
      '<rect x="18" y="18" width="264" height="414" fill="none" stroke="#e7d4ac" stroke-width="2"/>' +
      '<circle cx="150" cy="210" r="62" fill="none" stroke="#e7d4ac" stroke-width="2"/>' +
      '<path d="M150 158 L166 202 L212 202 L175 229 L189 274 L150 247 L111 274 L125 229 L88 202 L134 202 Z" fill="#e7d4ac"/>' +
      "</svg>",
  );

export const MOCK_SPINE_CROP: SpineCropBox = {
  x: 92,
  y: 44,
  width: 116,
  height: 362,
};

export function loadMockImage(src: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    if (typeof Image === "undefined") {
      resolve(null);
      return;
    }
    const image = new Image();
    image.decoding = "async";
    image.onload = () => resolve(image);
    image.onerror = () => resolve(null);
    image.src = src;
  });
}

export function mockSpineCloth(book: Book): string {
  if (typeof document === "undefined") return MOCK_COVER;
  const palettes = ["#4a2a45", "#294735", "#26384f", "#6e2630", "#333336"];
  const cloth = palettes[book.id % palettes.length];
  const canvas = document.createElement("canvas");
  canvas.width = SPINE_WIDTH;
  canvas.height = SPINE_HEIGHT;
  const ctx = canvas.getContext("2d");
  if (!ctx) return MOCK_COVER;
  ctx.fillStyle = cloth;
  ctx.fillRect(0, 0, SPINE_WIDTH, SPINE_HEIGHT);
  // Woven grain, then the brass head/tail rules.
  for (let x = 0; x < SPINE_WIDTH; x += 2) {
    ctx.fillStyle = x % 4 === 0 ? "rgba(255,255,255,.07)" : "rgba(0,0,0,.09)";
    ctx.fillRect(x, 0, 0.5, SPINE_HEIGHT);
  }
  ctx.fillStyle = "#e8d3a1";
  ctx.globalAlpha = 0.72;
  ctx.fillRect(8, 12, SPINE_WIDTH - 16, 0.7);
  ctx.fillRect(8, SPINE_HEIGHT - 12, SPINE_WIDTH - 16, 0.7);
  ctx.globalAlpha = 1;
  ctx.save();
  ctx.translate(SPINE_WIDTH / 2, SPINE_HEIGHT / 2);
  ctx.rotate(-Math.PI / 2);
  ctx.fillStyle = "#f2e6c9";
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.font = "600 11px Georgia, serif";
  ctx.fillText((book.title || "Untitled").toUpperCase().slice(0, 30), 0, -4);
  ctx.font = "400 7px Georgia, serif";
  ctx.fillText((book.authors[0] ?? "").toUpperCase().slice(0, 24), 0, 6);
  ctx.restore();
  return canvas.toDataURL("image/jpeg", 0.9);
}

export async function buildMockSpineArtifact(
  book: Book,
  config: MockSpineConfig,
  coverDataUrl: string,
): Promise<SpineArtifact> {
  const verdict = config.verdict ?? "pass";
  const route: SpineRoute =
    config.route ?? (verdict === "fallback" ? "fallback" : "crop");
  const maskPercent =
    config.maskPercent ??
    (verdict === "pass" ? 0 : verdict === "review" ? 44.1 : 62.5);
  const crop = MOCK_SPINE_CROP;
  const fallbackDataUrl = mockSpineCloth(book);
  let artDataUrl = coverDataUrl;
  let spineDataUrl = fallbackDataUrl;

  const source = await loadMockImage(coverDataUrl);
  if (source && typeof document !== "undefined") {
    const art = document.createElement("canvas");
    art.width = 300;
    art.height = 450;
    const artCtx = art.getContext("2d");
    if (artCtx) {
      artCtx.drawImage(source, 0, 0, art.width, art.height);
      // A faint plate gradient makes the synthetic art visibly different from
      // the cover while staying inside the same palette.
      const glow = artCtx.createLinearGradient(0, 0, 0, art.height);
      glow.addColorStop(0, "rgba(255,238,196,.08)");
      glow.addColorStop(0.55, "rgba(0,0,0,0)");
      glow.addColorStop(1, "rgba(0,0,0,.22)");
      artCtx.fillStyle = glow;
      artCtx.fillRect(0, 0, art.width, art.height);
      artDataUrl = art.toDataURL("image/jpeg", 0.9);

      const spine = document.createElement("canvas");
      spine.width = SPINE_WIDTH;
      spine.height = SPINE_HEIGHT;
      const spineCtx = spine.getContext("2d");
      if (spineCtx) {
        // Cover-fit the reported crop box into the 52 x 236 strip.
        const sourceAspect = crop.width / crop.height;
        const targetAspect = SPINE_WIDTH / SPINE_HEIGHT;
        let sw = crop.width;
        let sh = crop.height;
        let sx = crop.x;
        let sy = crop.y;
        if (sourceAspect > targetAspect) {
          sw = crop.height * targetAspect;
          sx = crop.x + (crop.width - sw) / 2;
        } else {
          sh = crop.width / targetAspect;
          sy = crop.y + (crop.height - sh) / 2;
        }
        spineCtx.drawImage(
          art,
          sx,
          sy,
          sw,
          sh,
          0,
          0,
          SPINE_WIDTH,
          SPINE_HEIGHT,
        );
        const edge = spineCtx.createLinearGradient(0, 0, SPINE_WIDTH, 0);
        edge.addColorStop(0, "rgba(0,0,0,.4)");
        edge.addColorStop(0.1, "rgba(0,0,0,0)");
        edge.addColorStop(0.9, "rgba(0,0,0,0)");
        edge.addColorStop(1, "rgba(0,0,0,.4)");
        spineCtx.fillStyle = edge;
        spineCtx.fillRect(0, 0, SPINE_WIDTH, SPINE_HEIGHT);
        spineDataUrl = spine.toDataURL("image/jpeg", 0.9);
      }
    }
  }

  return {
    bookId: book.id,
    pipelineVersion: 5,
    route,
    verdict,
    maskPercent,
    pagesApproximate: config.pagesApproximate ?? false,
    cropBox: crop,
    artDataUrl,
    spineDataUrl,
    fallbackDataUrl,
    runJson: {
      final: {
        crop_box_work: [crop.x, crop.y, crop.width, crop.height],
      },
      route,
      verdict,
    },
    qaJson: {
      verdict,
      route,
      mask_pct: maskPercent,
      residual_text: verdict !== "pass",
    },
  };
}

export interface MockConfig extends MockCoverConfig {
  state?: LibraryState;
  folderName?: string | null;
  books?: Book[];
  shelfCapacity?: number;
  /** Initial download naming pattern; defaults to `DEFAULT_DOWNLOAD_NAMING`. */
  downloadNaming?: string;
  shelves?: Shelf[];
  /** Books a rescan should import, one shelf-placement at a time. */
  scanAdds?: Book[];
  /** Files the post-import rescan finds, so the import summary can be tested. */
  backupScanAdds?: Book[];
  /** Labels available before any are created through the UI. */
  labels?: Label[];
  /** Narrations already attached to books, keyed by their book id. */
  narrations?: Narration[];
  /** Cached alignment maps and the worker's initial state. */
  align?: MockAlignConfig;
  /** Progress fractions for the detail sticker, keyed by book id. */
  readingProgress?: Record<number, number>;
  /** Optional EPUB fixture URL per book id (defaults to sample.epub). */
  bookFiles?: Record<number, string>;
  /** Front-desk results; defaults to a small Rock Paper Scissors set. */
  searchResults?: LibgenResult[];
  /** Total the mock mirror reports before client-side filters. */
  searchTotal?: number;
  /** Raw file rows the mock mirror returns on this page. */
  searchRowsReturned?: number;
  /** Rows the mock mirror drops because they are not EPUB or PDF. */
  searchUnsupportedRows?: number;
  /** Supported rows on this page before client filters. */
  searchOnPageBeforeFilters?: number;
  /** Whether the mock mirror reported an exact total. */
  searchTotalIsExact?: boolean;
  /** Force a front-desk state for UI tests. */
  searchMode?: "ok" | "offline" | "allFailed" | "formatChanged" | "empty";
  /** Start with the opt-in second catalogue enabled. */
  motwEnabled?: boolean;
  /** Milliseconds between mock download progress ticks. */
  downloadStepMs?: number;
  /** Hold each synthetic phase (resolving, connecting, verifying, landing) for this long. */
  downloadPhaseMs?: number;
  /** Leave totalBytes unknown while bytes stream, to exercise the indeterminate bar. */
  downloadUnknownTotal?: boolean;
  /** Make a mock download look like a multi-file set with this many parts. */
  downloadParts?: number;
  /** Make the next mock download fail so the retry affordance is visible. */
  downloadFail?: boolean;
  /** Show the transient failover note while a mock download runs. */
  downloadFailover?: boolean;
  /** Data URL used as every book's cover; defaults to the tiny SVG plate. */
  coverDataUrl?: string;
  /** Force a typed failure reason. */
  downloadFailCode?: "mirror_failed" | "offline" | "truncated_file";
  /** Result the mock save picker reports; `null` simulates cancelling. */
  backupExport?: BackupExport | null;
  /** What the next picked archive contains. */
  backupPreview?: BackupPreview;
  /** Reports returned by merge and replace. */
  backupMergeReport?: BackupReport;
  backupReplaceReport?: BackupReport;
  /** Make preview (and import) fail with a typed archive error. */
  backupError?: { code: string; message: string };
  /** Diagnostics save-picker result; `null` simulates cancelling. */
  diagnosticsSave?: SavedDiagnostics | null;
  /** Native share result; `null` (or absent) simulates no native share. */
  diagnosticsShare?: SharedDiagnostics | null;
  /** Byte size of the synthetic diagnostics zip. */
  diagnosticsBytes?: number;
  /** Test-only delay before a shelf move resolves. */
  moveDelayMs?: number;
  /** Test-only delay before the wall's shelves and books arrive. */
  libraryDelayMs?: number;
  /** Update flow scenario; defaults to `upToDate`. */
  updates?: MockUpdateConfig;
  /** Online-details and cover-chooser scenarios. */
  enrichment?: MockEnrichmentConfig;
  /** On-device spine engine scenario. */
  spine?: MockSpineConfig;
}

/**
 * Drives the mock enrichment and cover chooser without a network.
 *
 * `lookup` is the outcome returned per book; `coverCandidates` is what
 * **Find covers** returns; `fileCoverIds` marks books whose file supplied a
 * real cover rather than the generated plate.
 */
export interface MockEnrichmentConfig {
  mode?: EnrichmentMode;
  /** Make forcing/setting a mode fail, as a network or database fault would. */
  setModeError?: ApiError;
  sourceLabel?: string;
  sourceUrl?: string;
  batchLimit?: number;
  fileCoverIds?: number[];
  lookup?: Record<number, EnrichmentOutcome>;
  appliedDescription?: string;
  appliedCoverUrl?: string;
  coverCandidates?: Record<number, CoverOption[]>;
  /** Candidates already in the cache before **Find covers** is pressed. */
  cachedCoverCandidates?: Record<number, CoverOption[]>;
  coverLookup?: Record<number, CoverLookupOutcome>;
  devicePreview?: Record<number, DeviceCoverPreview | null>;
  lookupDelayMs?: number;
  applyError?: ApiError;
}

/**
 * Drives the mock updater without a network or device.
 *
 * `checkError` fails the metadata check; `downloadError` fails the first
 * download attempt (then succeeds); `installPermission` rejects the first
 * install with the Android permission code, then allows a retry.
 */
export interface MockUpdateConfig {
  scenario?:
    | "upToDate"
    | "available"
    | "checkError"
    | "downloadError"
    | "installPermission";
  currentVersion?: string;
  latestVersion?: string;
  notes?: string;
  pubDate?: string;
  size?: number;
  sha256?: string;
  /** Milliseconds between simulated progress ticks. */
  stepMs?: number;
  /** How many download attempts fail before succeeding (default 1). */
  downloadFailures?: number;
  /** Test observability: metadata checks this mock has served. */
  checks?: number;
  checkError?: ApiError;
  downloadError?: ApiError;
}

/**
 * Drives the mock spine engine without a network or native pipeline.
 *
 * The browser mock fabricates a deterministic artifact from the same mock
 * cover the rest of the UI uses: a JPEG working art, a realistic crop box and
 * 52 x 236 spine/fallback strips. It never calls the real engine.
 */
export interface MockSpineConfig {
  verdict?: SpineVerdict;
  route?: SpineRoute;
  maskPercent?: number;
  /** Mark the generated width as the ~320-page estimate. */
  pagesApproximate?: boolean;
  /** Artifacts `spineArtifact` returns before anything is generated. */
  artifacts?: Record<number, SpineArtifact>;
  /** Milliseconds a mock generation takes, so the honest progress copy shows. */
  generateDelayMs?: number;
  /** Make generation fail with a typed command error. */
  error?: ApiError;
  status?: Partial<SpineStatus>;
  /** Milliseconds per mock queue stage (default 45). */
  queueStepMs?: number;
  /** Books whose automatic job fails at the check stage. */
  failIds?: number[];
  /** Books whose cached cover is reported missing in the status panel. */
  missingCoverIds?: number[];
  /** Start the queue paused, so a test can resume it deliberately. */
  queueStartPaused?: boolean;
  /** Whether the library still needs its one-time bundle backfill. */
  backfillPending?: boolean;
  /** Persisted per-book styles before the session starts. */
  styles?: Record<number, SpineStyle>;
}

export const MOCK_READING_KEY = "pocketlibrary.mock.reading";
export const MOCK_BOOKMARKS_KEY = "pocketlibrary.mock.bookmarks";
export const MOCK_ANNOTATIONS_KEY = "pocketlibrary.mock.annotations";
export const MOCK_DOWNLOAD_NAMING_KEY = "pocketlibrary.mock.downloadNaming";
export const MOCK_ENRICHMENT_KEY = "pocketlibrary.mock.enrichmentMode";
export const MOCK_MOTW_ENABLED_KEY = "pocketlibrary.mock.motwEnabled";
export const MOCK_SPINE_STYLES_KEY = "pocketlibrary.mock.spineStyles";
export const MOCK_DIAGNOSTICS_KEY = "pocketlibrary.mock.diagnostics";
export const MOCK_SAMPLE_EPUB = "/test-assets/sample.epub";
export const MOCK_SAMPLE_PDF = "/test-assets/sample.pdf";

export interface MockLogEntry {
  at: number;
  level: DiagnosticLevel;
  event: string;
  message: string;
}

export const MOCK_SPINE_LOG = [
  "2025-01-01T00:00:00Z ensure_models: start",
  "2025-01-01T00:00:00Z models: cache verified",
  "2025-01-01T00:00:01Z spine: ready (bundle spine-v1)",
  "2025-01-01T00:00:02Z 42: art -> text -> check",
].join("\n");

export function mockDiagnosticsText(entries: MockLogEntry[]): string {
  const summary = summarizeMockLog(entries);
  const failures = entries
    .filter((entry) => entry.level === "error" || entry.level === "warn")
    .slice(-20)
    .map(
      (entry) =>
        `${new Date(entry.at).toISOString()} ${entry.level.toUpperCase()} ${entry.event}: ${entry.message}`,
    )
    .join("\n");
  const lines = entries.slice(-2000).map(
    (entry) =>
      `${new Date(entry.at).toISOString()} ${entry.level.toUpperCase()} ${entry.event}: ${entry.message}`,
  );
  return [
    `${MOCK_APP_INFO.name} diagnostics`,
    `Generated: ${new Date(0).toISOString()}`,
    `App: ${MOCK_APP_INFO.name} v${MOCK_APP_INFO.appVersion}`,
    `Schema: ${MOCK_APP_INFO.schemaVersion}`,
    "Android: 14",
    "Device: Pixel 8",
    "Counts: books=0, shelves=1, labels=0, downloads=0, failedDownloads=0",
    "",
    "===== summary =====",
    `Log: ${summary.logBytes} bytes, ${summary.logLines} lines`,
    `Errors: ${summary.errors}, warnings: ${summary.warnings}`,
    `Last error: ${summary.lastError ?? "none"}`,
    "",
    "===== recent failures =====",
    failures || "(none recorded)",
    "",
    "===== spine queue =====",
    "running=false paused=false pending=0 completed=0 failed=0 current=none stage=none backfillPending=false",
    "",
    "===== spine models =====",
    "bundle=spine-v1 modelsPathPresent=true",
    "",
    "===== app log (last 2000 lines) =====",
    lines.join("\n"),
    "",
    "===== spine.log =====",
    MOCK_SPINE_LOG,
    "",
  ].join("\n");
}

export function summarizeMockLog(entries: MockLogEntry[]): DiagnosticsSummary {
  const errors = entries.filter((entry) => entry.level === "error");
  const warnings = entries.filter((entry) => entry.level === "warn");
  const last = errors.length > 0 ? errors[errors.length - 1] : null;
  return {
    logBytes: new Blob([JSON.stringify(entries)]).size,
    logLines: entries.length,
    errors: errors.length,
    warnings: warnings.length,
    lastError: last ? `${last.event}: ${last.message}` : null,
    lastErrorAt: last ? new Date(last.at).toISOString() : null,
  };
}

export const MOCK_SEARCH_RESULTS: LibgenResult[] = [
  {
    md5: "a1423442916f2f3def9517a3bf4dee48",
    title: "Rock Paper Scissors",
    authors: ["Alice Feeney"],
    publisher: "HarperCollins Publishers",
    year: 2021,
    language: "English",
    pages: 106,
    sizeText: "3 MB",
    sizeBytes: 3_000_000,
    extension: "epub",
    fileId: 98756682,
    coverUrl:
      "https://libgen.li/fictioncovers/3913000/a1423442916f2f3def9517a3bf4dee48.jpg",
    source: "libgen.li",
    mirrors: [
      {
        label: "libgen.li",
        url: "https://libgen.li/ads.php?md5=a1423442916f2f3def9517a3bf4dee48",
      },
      {
        label: "libgen.bz",
        url: "https://libgen.bz/ads.php?md5=a1423442916f2f3def9517a3bf4dee48",
      },
      {
        label: "libgen.vg",
        url: "https://libgen.vg/ads.php?md5=a1423442916f2f3def9517a3bf4dee48",
      },
    ],
  },
  {
    md5: "8af476ee50480eaa5eb7db40f9edb742",
    title: "Rock Paper Scissors",
    authors: ["Alice Feeney"],
    publisher: "HarperCollins Publishers",
    year: 2021,
    language: "English",
    pages: 105,
    sizeText: "4 MB",
    sizeBytes: 4_000_000,
    extension: "epub",
    fileId: 98777542,
    coverUrl:
      "https://libgen.li/fictioncovers/3913000/8af476ee50480eaa5eb7db40f9edb742.jpg",
    source: "libgen.li",
    mirrors: [
      {
        label: "libgen.li",
        url: "https://libgen.li/ads.php?md5=8af476ee50480eaa5eb7db40f9edb742",
      },
    ],
  },
  {
    md5: "0541b9335749ea12eca941ff535aff53",
    title: "Rock Paper Scissors",
    authors: ["Alice Feeney"],
    publisher: "Flatiron Books",
    year: 2021,
    language: "English",
    pages: 267,
    sizeText: "3 MB",
    sizeBytes: 2_941_616,
    extension: "pdf",
    fileId: 101939413,
    coverUrl:
      "https://libgen.bz/covers/2365000/0541b9335749ea12eca941ff535aff53.jpg",
    source: "libgen.bz",
    mirrors: [
      {
        label: "libgen.bz",
        url: "https://libgen.bz/ads.php?md5=0541b9335749ea12eca941ff535aff53",
      },
    ],
  },
  {
    md5: "b22d21ad5e55cbcb4619dcba2865bfeb",
    title: "Feeney, Alice - Rock Paper Scissors",
    authors: ["Alice Feeney"],
    publisher: "HarperCollins Publishers",
    year: 2021,
    language: "English",
    pages: 87,
    sizeText: "783 kB",
    sizeBytes: 783_000,
    extension: "epub",
    fileId: 98946090,
    coverUrl: null,
    source: "libgen.li",
    mirrors: [
      {
        label: "libgen.li",
        url: "https://libgen.li/ads.php?md5=b22d21ad5e55cbcb4619dcba2865bfeb",
      },
    ],
  },
];

/** One Memory of the World row for the opt-in second catalogue. Its key is a
 * `motw:<uuid>:<format>` string, and its only link is a direct file URL, not
 * an `ads.php` page. */
export const MOCK_MOTW_RESULTS: LibgenResult[] = [
  {
    md5: "motw:7874cd8b-de8b-5995-a622-7c3970bd4d2c:epub",
    title: "Orwell on Truth",
    authors: ["George Orwell"],
    publisher: "Houghton Mifflin Harcourt",
    year: 2018,
    language: "English",
    pages: null,
    sizeText: "4.9 MB",
    sizeBytes: 4_931_799,
    extension: "epub",
    fileId: null,
    coverUrl: null,
    source: "library.memoryoftheworld.org",
    mirrors: [
      {
        label: "Memory of the World (EPUB)",
        url: "https://library.memoryoftheworld.org/files/calamitousannunciation/George%20Orwell/Orwell%20on%20Truth%20(3571)/Orwell%20on%20Truth%20-%20George%20Orwell.epub",
      },
    ],
  },
];

export interface StoredReading {
  status: ReadingStatus;
  statusSource: "auto" | "manual";
  progress: number;
  locator: string | null;
}

export function readStored<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

export function writeStored(key: string, value: unknown) {
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // A private WebView may refuse storage; the session still works.
  }
}

export interface MockWindow extends Window {
  __POCKETLIBRARY_MOCK__?: MockConfig;
}

export function mockConfig(): MockConfig {
  if (typeof window === "undefined") return {};
  return (window as MockWindow).__POCKETLIBRARY_MOCK__ ?? {};
}

export function initialShelves(config: MockConfig, books: Book[]): Shelf[] {
  if (config.shelves && config.shelves.length > 0) {
    return config.shelves.map((shelf) => ({ ...shelf }));
  }
  const capacity = config.shelfCapacity ?? 12;
  const ids = new Set(books.map((book) => book.shelfId ?? 1));
  ids.add(1);
  return [...ids]
    .sort((left, right) => left - right)
    .map((id, ordinal) => ({ id, ordinal, capacity }));
}

export function orderBooks(books: Book[], shelves: Shelf[]): Book[] {  const rank = new Map(shelves.map((shelf, index) => [shelf.id, index]));
  return [...books].sort((left, right) => {
    const leftRank =
      left.shelfId === null ? Number.MAX_SAFE_INTEGER : rank.get(left.shelfId) ?? Number.MAX_SAFE_INTEGER;
    const rightRank =
      right.shelfId === null ? Number.MAX_SAFE_INTEGER : rank.get(right.shelfId) ?? Number.MAX_SAFE_INTEGER;
    if (leftRank !== rightRank) return leftRank - rightRank;
    const slot = (left.slotIndex ?? 0) - (right.slotIndex ?? 0);
    if (slot !== 0) return slot;
    return left.id - right.id;
  });
}

export function applyMove(
  books: Book[],
  shelves: Shelf[],
  bookId: number,
  targetShelfId: number,
  targetIndex: number,
): Book[] {
  const moving = books.find((book) => book.id === bookId);
  if (!moving || moving.shelfId === null) return books;
  const sourceShelfId = moving.shelfId;
  const sameShelf = sourceShelfId === targetShelfId;
  const slotOf = (book: Book) => book.slotIndex ?? 0;
  const sourceBooks = books
    .filter((book) => book.shelfId === sourceShelfId)
    .sort((left, right) => slotOf(left) - slotOf(right));
  const targetBooks = (
    sameShelf
      ? sourceBooks.filter((book) => book.id !== bookId)
      : books
          .filter((book) => book.shelfId === targetShelfId)
          .sort((left, right) => slotOf(left) - slotOf(right))
  ).slice();
  const index = Math.max(0, Math.min(targetBooks.length, targetIndex));
  targetBooks.splice(index, 0, moving);

  const slots = new Map<number, { shelfId: number; slotIndex: number }>();
  targetBooks.forEach((book, slot) =>
    slots.set(book.id, { shelfId: targetShelfId, slotIndex: slot }),
  );
  if (!sameShelf) {
    sourceBooks
      .filter((book) => book.id !== bookId)
      .forEach((book, slot) =>
        slots.set(book.id, { shelfId: sourceShelfId, slotIndex: slot }),
      );
  }

  const updated = books.map((book) => {
    const placement = slots.get(book.id);
    return placement ? { ...book, ...placement } : book;
  });
  return orderBooks(updated, shelves);
}

export function applyDelete(books: Book[], shelves: Shelf[], bookId: number): Book[] {
  const removed = books.find((book) => book.id === bookId);
  if (!removed) return books;
  const remaining = books
    .filter((book) => book.shelfId === removed.shelfId && book.id !== bookId)
    .sort((left, right) => (left.slotIndex ?? 0) - (right.slotIndex ?? 0));
  const slots = new Map<number, number>();
  remaining.forEach((book, slot) => slots.set(book.id, slot));
  return orderBooks(
    books
      .filter((book) => book.id !== bookId)
      .map((book) =>
        slots.has(book.id)
          ? { ...book, slotIndex: slots.get(book.id) ?? book.slotIndex }
          : book,
      ),
    shelves,
  );
}

export function seedBooks(source: Book[] | undefined): Book[] {
  return source
    ? source.map((book) => ({ ...book, labels: [...(book.labels ?? [])] }))
    : [];
}

export function seedLabels(config: MockConfig, books: Book[]): Label[] {  const labels = (config.labels ?? []).map((label) => ({ ...label }));
  for (const book of books) {
    for (const label of book.labels) {
      if (!labels.some((candidate) => candidate.id === label.id)) {
        labels.push({ ...label });
      }
    }
  }
  return labels.sort(
    (left, right) => left.createdAt - right.createdAt || left.id - right.id,
  );
}

export function mirrorHostOf(url: string): string | null {
  try {
    return new URL(url).host || null;
  } catch {
    return null;
  }
}

export function mockSearch(
  config: MockConfig,
  query: SearchQuery,
  motwEnabled = false,
): SearchPage {
  const mode = config.searchMode ?? "ok";
  if (mode === "offline") {
    throw {
      code: "offline",
      message:
        "No network connection. Libgen search needs a connection; your shelf is still available.",
    };
  }
  if (mode === "allFailed") {
    throw {
      code: "all_mirrors_failed",
      message: "Every Libgen mirror refused or timed out. Try again in a moment.",
    };
  }
  if (mode === "formatChanged") {
    throw {
      code: "mirror_format_changed",
      message: "A Libgen mirror answered, but its results could not be read.",
    };
  }

  const media =
    query.media ??
    (query.format === "audio"
      ? "audio"
      : query.format === "both" || query.format === "all"
        ? "both"
        : "books");
  const wantsAudio = media === "audio" || media === "both";
  const wantsBooks = media === "books" || media === "both";

  const matchesFilters = (result: LibgenResult) => {
    const audioResult = (result.media ?? "book") !== "book";
    if (audioResult && !wantsAudio) return false;
    if (!audioResult && !wantsBooks) return false;
    if (
      query.format &&
      query.format !== "audio" &&
      query.format !== "both" &&
      !audioResult &&
      result.extension !== query.format.toLowerCase()
    ) {
      return false;
    }
    if (query.language) {
      const language = (result.language ?? "").toLowerCase();
      if (!language.startsWith(query.language.toLowerCase())) return false;
    }
    if (query.yearFrom !== null || query.yearTo !== null) {
      if (result.year === null) return false;
      if (query.yearFrom !== null && result.year < query.yearFrom) return false;
      if (query.yearTo !== null && result.year > query.yearTo) return false;
    }
    return true;
  };

  const catalogue = config.searchResults
    ? config.searchResults
    : wantsAudio && !wantsBooks
      ? MOCK_AUDIO_RESULTS
      : wantsAudio && wantsBooks
        ? [...MOCK_SEARCH_RESULTS, ...MOCK_AUDIO_RESULTS]
        : MOCK_SEARCH_RESULTS;
  const total = mode === "empty" ? 0 : (config.searchTotal ?? catalogue.length);
  const filtersApplied =
    Boolean(query.language || query.format || query.yearFrom || query.yearTo) ||
    media !== "books";
  const matches =
    mode === "empty" ? [] : catalogue.filter(matchesFilters);
  const page = Math.max(1, query.page);
  const perPage = 25;
  const start = (page - 1) * perPage;
  const results = matches.slice(start, start + perPage);
  const motwResults =
    motwEnabled && wantsBooks && mode !== "empty"
      ? MOCK_MOTW_RESULTS.filter(matchesFilters)
      : [];
  const audioOnly = wantsAudio && !wantsBooks;
  const sources = audioOnly
    ? [
        {
          id: "archive",
          label: "Internet Archive",
          state: "ok" as const,
          count: results.length,
          error: null,
        },
        {
          id: "ipaudio",
          label: "Goldenaudiobooks / HDAudiobooks",
          state: "ok" as const,
          count: 0,
          error: null,
        },
      ]
    : motwEnabled
      ? [
          {
            id: "libgen",
            label: "Libgen",
            state: "ok" as const,
            count: results.length,
            error: null,
          },
          {
            id: "motw",
            label: "Memory of the World",
            state: "ok" as const,
            count: motwResults.length,
            error: null,
          },
        ]
      : [];
  return {
    results: [...results, ...motwResults],
    page,
    perPage,
    total: total + (motwEnabled ? MOCK_MOTW_RESULTS.length : 0),
    totalIsExact: motwEnabled
      ? false
      : (config.searchTotalIsExact ?? true),
    onPageBeforeFilters:
      (config.searchOnPageBeforeFilters ??
        Math.min(perPage, Math.max(0, total - start))) +
      motwResults.length,
    rowsReturned: Math.max(
      config.searchRowsReturned ??
        Math.min(perPage, Math.max(0, total - start)),
      motwResults.length,
    ),
    unsupportedRows: audioOnly ? 0 : (config.searchUnsupportedRows ?? 0),
    filtersApplied,
    sourceMirror: audioOnly
      ? "archive.org and goldenaudiobooks.com"
      : motwEnabled
        ? "libgen.li and library.memoryoftheworld.org"
        : "libgen.li",
    health: [
      {
        host: "libgen.li",
        failures: 0,
        coolingDown: false,
        lastSuccess: true,
      },
    ],
    sources,
  };
}

export function validDownloadNaming(pattern: string): boolean {
  if (!pattern.trim()) return false;
  const supported = new Set(["author", "title", "year"]);
  let rest = pattern;
  while (true) {
    const start = rest.indexOf("{");
    if (start < 0) return !rest.includes("}");
    const after = rest.slice(start + 1);
    const end = after.indexOf("}");
    if (end < 0 || !supported.has(after.slice(0, end))) return false;
    rest = after.slice(end + 1);
  }
}


/** Live source discovery as the mock sees it: two adopted Libgen domains,
 * one Cloudflare-protected and one down, plus Anna's Archive.
 * Used by the Settings source status and refresh commands. */
export const MOCK_SOURCE_STATUS: SourceStatus = {
  generatedAt: "2026-11-28T17:25:44Z",
  refreshedAt: Math.floor(Date.now() / 1000),
  stale: false,
  lastError: null,
  active: ["https://libgen.bz", "https://libgen.vg"],
  groups: [
    {
      id: "libgen",
      domains: [
        {
          host: "libgen.bz",
          base: "https://libgen.bz",
          state: "up",
          protection: null,
          lastChecked: "2026-11-28T17:25:00Z",
          latencyMs: 630,
          adopted: true,
        },
        {
          host: "libgen.vg",
          base: "https://libgen.vg",
          state: "up",
          protection: null,
          lastChecked: "2026-11-28T17:25:00Z",
          latencyMs: 4863,
          adopted: true,
        },
        {
          host: "libgen.gl",
          base: "https://libgen.gl",
          state: "protected",
          protection: "Cloudflare",
          lastChecked: "2026-11-28T17:25:00Z",
          latencyMs: 935,
          adopted: false,
        },
        {
          host: "libgen.li",
          base: "https://libgen.li",
          state: "down",
          protection: null,
          lastChecked: "2026-11-28T17:25:00Z",
          latencyMs: 640,
          adopted: false,
        },
      ],
    },
    {
      id: "annas",
      domains: [
        {
          host: "annas-archive.gl",
          base: "https://annas-archive.gl",
          state: "protected",
          protection: "DDoS-Guard",
          lastChecked: "2026-11-28T17:25:00Z",
          latencyMs: 868,
          adopted: false,
        },
      ],
    },
  ],
};
