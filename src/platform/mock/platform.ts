/**
 * The mock platform adapter: every command in the seam, backed by in-memory
 * state and `localStorage`. Playwright and Vite dev run against it, so its
 * behaviour is the app's behaviour in tests. Fixtures live in ./fixtures.
 */
import { SPINE_BUNDLE_ID } from "../../spineSpec";
import { FINISHED_PROGRESS } from "../../reader/session";
import { errorText, shareOrSaveDiagnostics, traced } from "../shared";
import { editMockBook } from "../mockEdit";
import { mockResultCover } from "../mockCover";
import { DEFAULT_DOWNLOAD_NAMING, LABEL_PALETTE } from "../types";
import { previewMock } from "./preview";
import type { Shelf, ShelfObject } from "../types";
import {
  DEFAULT_SHELF_WIDTH_PX,
  downloadBookWidth,
  findShelfWithRoom,
  noRoomError,
  shelfRoomOf,
  shelfWidthError,
  tooNarrowError,
} from "./shelves";
import { shelfDeleteRefusal, shelvesAfterDelete } from "./shelfDelete";
import { shelvesAfterInsert, shelfForInsert } from "./shelfInsert";
import { bookWidthPx, fits, shelfUsedPx, usedPx } from "../../library/shelfRoom";
import {
  addToStack,
  formStack,
  liftStackBand,
  listStacks,
  moveStackBand,
  poseStackBand,
  stackBeforeDelete,
  type StackContext,
} from "./stacks";
import {
  listShelfObjects,
  moveShelfObject,
  placeShelfObject,
  removeShelfObject, resizeShelfObject, scaledWidth, updateShelfObjectPicture,
  type ShelfObjectContext,
} from "./objects";
import { MOCK_SHELF_OBJECTS_KEY, MOCK_STACKS_KEY, seedStacks } from "./fixtures";
import type {
  Annotation,
  Book,
  BookEnrichmentState,
  Bookmark,
  CoverSource,
  DefineOutcome,
  DiagnosticLevel,
  Download,
  EnrichmentAttribution,
  EnrichmentMode,
  Label,
  LabelUsage,
  LibraryState,
  LibraryStatus,
  Narration,
  PairNarrationOutcome,
  Platform,
  ReadingStatus,
  ShelfStack,
  ScanReport,
  SpineArtifact,
  SpineCachedStrip,
  SpineDiagnostics,
  SpineProgress,
  SpineProgressListener,
  SpineQueueListener,
  SpineQueueState,
  SpineStage,
  SpineStatus,
  SpineStyle,
} from "../types";
import {
  MOCK_ALT_COVER,
  MOCK_ANNOTATIONS_KEY,
  MOCK_APP_INFO,
  MOCK_BOOK_LEANS_KEY,
  MOCK_BOOKMARKS_KEY,
  MOCK_COVER,
  MOCK_DIAGNOSTICS_KEY,
  MOCK_DOWNLOAD_NAMING_KEY,
  MOCK_ENRICHMENT_KEY,
  MOCK_FOOT_OFFSETS_KEY,
  MOCK_READING_KEY,
  MOCK_SAMPLE_EPUB,
  MOCK_SAMPLE_PDF,
  MOCK_SEARCH_RESULTS,
  MOCK_SOURCE_STATUS,
  MOCK_SPINE_STYLES_KEY,
  applyDelete,
  applyMove,
  buildMockSpineArtifact,
  initialShelves,
  mirrorHostOf,
  mockDiagnosticsText,
  readStored,
  seedBooks,
  seedLabels,
  seedShelfObjects,
  summarizeMockLog,
  validDownloadNaming,
  writeStored,
  type MockConfig,
  type MockLogEntry,
  type StoredReading,
  mockDetailDelay,
} from "./fixtures";
import { mockSearch } from "./search";
import { MOCK_AUDIO_RESULTS, MOCK_BAY_RESULT } from "./audioFixtures";
import { createMockPlayback, listeningReadingState, mockKeepScreenOn } from "./playback";
import { createMockAlign, installAlignHook, mockAlignCommands } from "./align";
import { createMockPacks, mockPackCommands } from "./packs";
import {
  mockNarrationCandidates,
  mockRelinkNarration,
  mockTextCandidates,
} from "./pairing";

export function createMockPlatform(config: MockConfig = {}): Platform {
  let state: LibraryState = config.state ?? "needsFolder";
  let folderName = config.folderName ?? null;
  let books = seedBooks(config.books);
  let labels = seedLabels(config, books);
  let shelves = initialShelves(config, books);
  /** Reader-placed shelf objects; absence is an undressed shelf. */
  let shelfObjects: ShelfObject[] = (() => {
    const stored = readStored<ShelfObject[] | null>(MOCK_SHELF_OBJECTS_KEY, null);
    return Array.isArray(stored) && stored.length > 0
      ? stored
      : seedShelfObjects(config);
  })();
  let nextShelfObjectId =
    Math.max(0, ...shelfObjects.map((object) => object.id)) + 1;
  /** Reader-made piles; absence is a shelf of standing books. */
  let stacks: ShelfStack[] = (() => {
    const stored = readStored<ShelfStack[] | null>(MOCK_STACKS_KEY, null);
    return Array.isArray(stored) && stored.length > 0 ? stored : seedStacks(config);
  })();
  let downloadNaming = readStored(
    MOCK_DOWNLOAD_NAMING_KEY,
    config.downloadNaming ?? DEFAULT_DOWNLOAD_NAMING,
  );
  let scanAdds = config.scanAdds ? [...config.scanAdds] : [];
  const relinkable = new Set(config.relinkNarrations ?? []);
  let narrations = new Map<number, Narration>(
    (config.narrations ?? []).map((narration) => [
      narration.bookId,
      { ...narration },
    ]),
  );
  const align = createMockAlign(config.align ?? {});
  installAlignHook(align);
  const packs = createMockPacks(config.packs ?? {});
  const playback = createMockPlayback({
    narrations: () => narrations,
    // Listening writes the same row the reader writes: one Position per Book.
    onPosition: (bookId, positionMs, durationMs, finished) =>
      saveReading(
        bookId,
        listeningReadingState(
          storedReading[bookId],
          positionMs,
          durationMs,
          finished,
        ),
      ),
  });
  const backupScanAdds = config.backupScanAdds
    ? [...config.backupScanAdds]
    : [];
  let nextBookId = Math.max(0, ...books.map((book) => book.id)) + 1;
  let nextShelfId = Math.max(0, ...shelves.map((shelf) => shelf.id)) + 1;
  let nextLabelId = Math.max(0, ...labels.map((label) => label.id)) + 1;
  let downloads: Download[] = (config.downloads ?? []).map((download) => ({
    ...download,
  }));
  let nextDownloadId =
    Math.max(0, ...downloads.map((download) => download.id)) + 1;
  const downloadTimers = new Map<number, number>();
  const downloadFailedOnce = new Set<number>();
  const libraryDelay = () =>
    config.libraryDelayMs
      ? new Promise<void>((resolve) =>
          setTimeout(resolve, config.libraryDelayMs),
        )
      : Promise.resolve();
  const progress = new Map<number, number>(
    Object.entries(config.readingProgress ?? {}).map(([id, value]) => [
      Number(id),
      value,
    ]),
  );
  const diagnosticEntries = readStored<MockLogEntry[]>(
    MOCK_DIAGNOSTICS_KEY,
    [],
  );
  const updateConfig = config.updates ?? {};
  const updateScenario = updateConfig.scenario ?? "upToDate";
  const updateCurrentVersion =
    updateConfig.currentVersion ?? MOCK_APP_INFO.appVersion;
  const updateLatestVersion = updateConfig.latestVersion ?? "0.2.0";
  const updateSize = updateConfig.size ?? 3_535_963;
  const updateSha256 =
    updateConfig.sha256 ??
    "80ccd6cab3f2f814bc256b49386e15e37a1b88cf13c2980994b9b3dd33ea4de1";
  const updateStepMs = updateConfig.stepMs ?? 60;
  let updateDownloadFailuresLeft =
    updateScenario === "downloadError"
      ? (updateConfig.downloadFailures ?? 1)
      : 0;
  let updatePermissionPending = updateScenario === "installPermission";
  let updateDownloaded = false;
  const enrichmentConfig = config.enrichment ?? {};
  let enrichmentMode = readStored<EnrichmentMode>(
    MOCK_ENRICHMENT_KEY,
    enrichmentConfig.mode ?? "automatic",
  );
  const enrichmentSourceLabel =
    enrichmentConfig.sourceLabel ?? "Open Library";
  const enrichmentSourceUrl =
    enrichmentConfig.sourceUrl ?? "https://openlibrary.org";
  const enrichmentStates = new Map<number, BookEnrichmentState>();
  const coverDataByBook = new Map<number, string>();
  const originalCoverData = new Map<number, string>();
  const fileDescriptions = new Map<number, string | null>();
  const usedDeviceTokens = new Set<string>();
  let nextDeviceToken = 1;
  const spineConfig = config.spine ?? {};
  const spineArtifacts = new Map<number, SpineArtifact>();
  for (const [id, artifact] of Object.entries(spineConfig.artifacts ?? {})) {
    spineArtifacts.set(Number(id), artifact);
  }
  /**
   * Stamp the cached strip into the list payload, matching the shell's
   * `list_books`. A fallback verdict is not shelf art, so it stays absent.
   */
  const withCachedSpine = (book: Book): Book => {
    const style = normaliseSpineStyle(
      spineStyles.get(book.id) ?? book.spineStyle ?? "art",
    );
    const leanDeg = bookLeans.get(book.id) ?? book.leanDeg ?? 0;
    const footOffset =
      bookFootOffsets.get(book.id) ?? book.footOffset ?? 0;
    const styled =
      book.spineStyle === style &&
      book.leanDeg === leanDeg &&
      book.footOffset === footOffset
        ? book
        : { ...book, spineStyle: style, leanDeg, footOffset };
    const artifact = spineArtifacts.get(styled.id);
    if (!artifact || artifact.verdict === "fallback") return styled;
    return styled.spineDataUrl === artifact.spineDataUrl
      ? styled
      : { ...styled, spineDataUrl: artifact.spineDataUrl };
  };
  let spineGenerateCalls = 0;
  const noteSpineGenerate = () => {
    spineGenerateCalls += 1;
    (
      window as unknown as { __POCKETLIBRARY_SPINE_GENERATE_CALLS__?: number }
    ).__POCKETLIBRARY_SPINE_GENERATE_CALLS__ = spineGenerateCalls;
  };
  let spineStatusCalls = 0;
  const noteSpineStatus = () => {
    spineStatusCalls += 1;
    (
      window as unknown as { __POCKETLIBRARY_SPINE_STATUS_CALLS__?: number }
    ).__POCKETLIBRARY_SPINE_STATUS_CALLS__ = spineStatusCalls;
  };
  const spineStatusValue = (): SpineStatus => {
    const status: SpineStatus = {
      models: "ready",
      bundleId: SPINE_BUNDLE_ID,
      bytes: 41_229_063,
      modelPath: "/data/app/spine/models/spine-v1",
      modelPresent: true,
      error: null,
      ...spineConfig.status,
    };
    if (status.models === "missing" || status.models === "error") {
      status.modelPresent = false;
    }
    return status;
  };
  let spineCachedStripCalls = 0;
  const noteSpineCachedStrips = () => {
    spineCachedStripCalls += 1;
    (
      window as unknown as {
        __POCKETLIBRARY_SPINE_CACHED_STRIP_CALLS__?: number;
      }
    ).__POCKETLIBRARY_SPINE_CACHED_STRIP_CALLS__ = spineCachedStripCalls;
  };

  /* --------------------------------------------------- mock spine queue */

  const queueListeners = new Set<SpineQueueListener>();
  const progressListeners = new Set<SpineProgressListener>();
  const queue: SpineQueueState = {
    running: false,
    paused: spineConfig.queueStartPaused === true,
    pending: 0,
    completed: 0,
    failed: 0,
    currentBookId: null,
    stage: null,
    backfillPending: spineConfig.backfillPending ?? true,
    attention: [],
  };
  const queueJobs: number[] = [];
  const queuedIds = new Set<number>();
  const failedQueueIds = new Set<number>();
  const SPINE_STYLE_NAMES: readonly SpineStyle[] = [
    "art",
    "cloth",
    "typography",
  ];
  const normaliseSpineStyle = (value: unknown): SpineStyle =>
    SPINE_STYLE_NAMES.includes(value as SpineStyle)
      ? (value as SpineStyle)
      : "art";
  const spineStyles = new Map<number, SpineStyle>(
    Object.entries({
      ...(spineConfig.styles ?? {}),
      ...readStored<Record<number, SpineStyle>>(MOCK_SPINE_STYLES_KEY, {}),
    }).map(([id, style]) => [Number(id), normaliseSpineStyle(style)]),
  );
  /** Reader-set leans, signed degrees; absence is upright. */
  const latestLean = (bookId: number, fallback = 0): number =>
    bookLeans.get(bookId) ?? fallback;
  const bookLeans = new Map<number, number>(
    Object.entries({
      ...(spineConfig.leans ?? {}),
      ...readStored<Record<number, number>>(MOCK_BOOK_LEANS_KEY, {}),
    }).map(([id, lean]) => [Number(id), Number(lean)]),
  );
  /** Reader-set foot offsets, scene px; absence is flush. */
  const latestFootOffset = (bookId: number, fallback = 0): number =>
    bookFootOffsets.get(bookId) ?? fallback;
  const bookFootOffsets = new Map<number, number>(
    Object.entries({
      ...(spineConfig.footOffsets ?? {}),
      ...readStored<Record<number, number>>(MOCK_FOOT_OFFSETS_KEY, {}),
    }).map(([id, offset]) => [Number(id), Number(offset)]),
  );
  const queueStep = spineConfig.queueStepMs ?? 45;
  let queueTimer: number | null = null;
  let pausedStage: { bookId: number; index: number } | null = null;
  const queuedCalls: number[] = [];
  const pauseCalls: boolean[] = [];
  const queueEvents: Array<{
    event: "queue" | "progress";
    payload: unknown;
  }> = [];
  const exposeMockSpine = () => {
    // Helper specs import this module in Node to inspect the mock contract.
    if (typeof window === "undefined") return;
    const scope = window as unknown as {
      __POCKETLIBRARY_SPINE_QUEUED__?: number[];
      __POCKETLIBRARY_SPINE_PAUSE_CALLS__?: boolean[];
      __POCKETLIBRARY_SPINE_EVENTS__?: typeof queueEvents;
      __POCKETLIBRARY_SPINE_ARTIFACT_IDS__?: number[];
      __POCKETLIBRARY_SPINE_STYLES__?: Record<number, SpineStyle>;
      __POCKETLIBRARY_BOOK_LEANS__?: Record<number, number>;
      __POCKETLIBRARY_FOOT_OFFSETS__?: Record<number, number>;
    };
    scope.__POCKETLIBRARY_SPINE_QUEUED__ = queuedCalls;
    scope.__POCKETLIBRARY_SPINE_PAUSE_CALLS__ = pauseCalls;
    scope.__POCKETLIBRARY_SPINE_EVENTS__ = queueEvents;
    scope.__POCKETLIBRARY_SPINE_ARTIFACT_IDS__ = [...spineArtifacts.keys()];
    scope.__POCKETLIBRARY_SPINE_STYLES__ = Object.fromEntries(spineStyles);
    scope.__POCKETLIBRARY_BOOK_LEANS__ = Object.fromEntries(bookLeans);
    scope.__POCKETLIBRARY_FOOT_OFFSETS__ = Object.fromEntries(bookFootOffsets);
  };
  // Publish the persisted styles immediately so a style restored from storage
  // is observable before the first write.
  exposeMockSpine();
  const queueSnapshot = (): SpineQueueState => ({
    ...queue,
    attention: queue.attention.map((failure) => ({ ...failure })),
  });
  const syncQueueFailures = () => {
    queue.failed = queue.attention.length;
  };
  const recordQueueFailure = (bookId: number, code: string, error: string) => {
    const existing = queue.attention.find((failure) => failure.bookId === bookId);
    if (existing) {
      existing.code = code;
      existing.error = error;
      existing.attempts += 1;
    } else {
      queue.attention.push({
        bookId,
        state: "needs-attention",
        code,
        error,
        attempts: 1,
      });
    }
    syncQueueFailures();
  };
  const clearQueueFailure = (bookId: number) => {
    queue.attention = queue.attention.filter(
      (failure) => failure.bookId !== bookId,
    );
    failedQueueIds.delete(bookId);
    syncQueueFailures();
  };
  const emitQueue = () => {
    const payload = queueSnapshot();
    queueEvents.push({ event: "queue", payload });
    exposeMockSpine();
    for (const handler of queueListeners) handler(payload);
  };
  const emitProgress = (progress: SpineProgress) => {
    queueEvents.push({ event: "progress", payload: progress });
    exposeMockSpine();
    for (const handler of progressListeners) handler(progress);
  };

  async function produceSpineArtifact(bookId: number): Promise<SpineArtifact> {
    const book = books.find((candidate) => candidate.id === bookId);
    if (!book) {
      throw {
        code: "book_not_found",
        message: "That book could not be found.",
      };
    }
    if (spineConfig.error) throw spineConfig.error;
    if (spineConfig.generateDelayMs) {
      await new Promise<void>((resolve) =>
        window.setTimeout(resolve, spineConfig.generateDelayMs),
      );
    }
    const configured = spineConfig.artifacts?.[bookId];
    // A cached fallback is unfinished work: a new generation must run rather
    // than handing the same rejected artifact back.
    const artifact =
      configured && configured.verdict !== "fallback"
        ? configured
        : await buildMockSpineArtifact(
            book,
            spineConfig,
            coverDataByBook.get(bookId) ?? MOCK_COVER,
          );
    spineArtifacts.set(bookId, artifact);
    exposeMockSpine();
    return artifact;
  }

  const STAGE_ORDER: SpineStage[] = ["art", "text", "check"];

  function scheduleQueue() {
    if (queueTimer !== null) return;
    if (queue.paused) return;
    if (queue.currentBookId !== null) return;
    const next = queueJobs.shift();
    if (next === undefined) {
      queue.running = false;
      queue.stage = null;
      emitQueue();
      return;
    }
    queuedIds.delete(next);
    queue.currentBookId = next;
    queue.running = true;
    queue.pending = queueJobs.length;
    runStage(next, 0);
  }

  function runStage(bookId: number, index: number) {
    if (queue.paused) {
      queue.stage = STAGE_ORDER[index];
      emitQueue();
      return;
    }
    queue.stage = STAGE_ORDER[index];
    emitQueue();
    emitProgress({
      bookId,
      stage: STAGE_ORDER[index],
      index: index + 1,
      total: STAGE_ORDER.length,
    });
    queueTimer = window.setTimeout(() => {
      queueTimer = null;
      if (queue.paused) {
        pausedStage = { bookId, index };
        emitQueue();
        return;
      }
      if (index < STAGE_ORDER.length - 1) {
        runStage(bookId, index + 1);
        return;
      }
      void finishQueueJob(bookId);
    }, queueStep);
  }

  async function finishQueueJob(bookId: number) {
    const failed = (spineConfig.failIds ?? []).includes(bookId);
    let produced: SpineArtifact | null = null;
    if (!failed) {
      try {
        produced = await produceSpineArtifact(bookId);
      } catch (error) {
        const typed = error as { code?: string; message?: string };
        recordQueueFailure(
          bookId,
          typed.code ?? "spine_failed",
          typed.message ??
            "The spine could not be generated for this book. Please try again.",
        );
        failedQueueIds.add(bookId);
        queue.currentBookId = null;
        queue.stage = null;
        queue.running = false;
        emitQueue();
        scheduleQueue();
        return;
      }
    }
    queue.currentBookId = null;
    queue.stage = null;
    queue.running = false;
    if (failed) {
      recordQueueFailure(
        bookId,
        "spine_failed",
        spineConfig.error?.message ??
          "The spine could not be generated for this book. Please try again.",
      );
      failedQueueIds.add(bookId);
    } else if (produced?.verdict === "fallback") {
      // The engine ran but QA rejected the art. Keep the cloth spine and make
      // it visible as needing attention, exactly like the shell worker.
      recordQueueFailure(
        bookId,
        "spine_fallback",
        "The quality check rejected this spine, so the cloth spine is still shown.",
      );
      failedQueueIds.add(bookId);
    } else {
      clearQueueFailure(bookId);
      queue.completed += 1;
    }
    emitQueue();
    scheduleQueue();
  }

  function enqueueSpineIds(bookIds: number[]) {
    let changed = false;
    for (const id of bookIds) {
      if (!books.some((book) => book.id === id)) continue;
      const cached = spineArtifacts.get(id);
      // Only a shelf-eligible artifact is done; a fallback must be retried.
      if (cached && cached.verdict !== "fallback") continue;
      if (queuedIds.has(id) || queue.currentBookId === id) continue;
      queueJobs.push(id);
      queuedIds.add(id);
      changed = true;
    }
    // The first enqueue is the mock's one-time backfill for this bundle.
    if (queue.backfillPending) {
      queue.backfillPending = false;
      changed = true;
    }
    if (!changed) {
      // Still publish a snapshot: a caller may be waiting for the current job.
      emitQueue();
      return;
    }
    queue.pending = queueJobs.length;
    emitQueue();
    scheduleQueue();
  }

  function retrySpineIds(bookIds: number[]) {
    let changed = false;
    for (const id of bookIds) {
      if (queue.attention.some((failure) => failure.bookId === id)) {
        clearQueueFailure(id);
        changed = true;
      }
    }
    if (changed) emitQueue();
    enqueueSpineIds(bookIds);
  }

  function setQueuePaused(paused: boolean) {
    pauseCalls.push(paused);
    exposeMockSpine();
    queue.paused = paused;
    emitQueue();
    if (paused) return;
    if (pausedStage) {
      const staged = pausedStage;
      pausedStage = null;
      runStage(staged.bookId, staged.index);
      return;
    }
    scheduleQueue();
  }

  function ensureEnrichment(book: Book): BookEnrichmentState {
    const existing = enrichmentStates.get(book.id);
    if (existing) return existing;
    const hasFile = (enrichmentConfig.fileCoverIds ?? []).includes(book.id);
    const originalSource: CoverSource = hasFile ? "embedded" : "generated";
    const state: BookEnrichmentState = {
      hasFileCover: hasFile,
      fileCoverSource: originalSource,
      coverSource: originalSource,
      coverManual: false,
      descriptionSource: null,
      descriptionUrl: null,
      coverUrl: null,
      hasGap: true,
      attribution: null,
    };
    const initialCover = config.coverDataUrl ?? MOCK_COVER;
    enrichmentStates.set(book.id, state);
    coverDataByBook.set(book.id, initialCover);
    originalCoverData.set(book.id, initialCover);
    fileDescriptions.set(book.id, book.description);
    return state;
  }

  function hasGap(book: Book, state: BookEnrichmentState): boolean {
    const missingDescription = !book.description?.trim();
    const missingCover = !state.coverSource || state.coverSource === "generated";
    return missingDescription || missingCover;
  }

  function changeCover(
    book: Book,
    state: BookEnrichmentState,
    source: CoverSource,
    preview: string,
    manual: boolean,
    sourceUrl: string | null,
  ) {
    state.coverSource = source;
    state.coverManual = manual;
    state.coverUrl = sourceUrl;
    coverDataByBook.set(book.id, preview);
    // A cover change changes the cache key; drop the mock's cached spine so a
    // subsequent enqueue really regenerates it.
    spineArtifacts.delete(book.id);
    exposeMockSpine();
  }

  function applyEnrichmentFields(
    book: Book,
    state: BookEnrichmentState,
    fields: string[],
    attribution: EnrichmentAttribution | null,
  ) {
    if (fields.includes("description") && state.descriptionSource !== "manual") {
      book.description =
        enrichmentConfig.appliedDescription ??
        "A quiet revolution gathers behind the palace doors.";
      state.descriptionSource = "open_library";
      state.descriptionUrl = attribution?.url ?? enrichmentSourceUrl;
    }
    if (fields.includes("cover") && !state.coverManual) {
      changeCover(
        book,
        state,
        "open_library",
        enrichmentConfig.appliedCoverUrl ?? MOCK_ALT_COVER,
        false,
        attribution?.url ?? enrichmentSourceUrl,
      );
    }
    if (attribution) state.attribution = attribution;
  }

  function restoreOriginal(book: Book, state: BookEnrichmentState) {
    state.descriptionSource = null;
    state.descriptionUrl = null;
    state.attribution = null;
    book.description = fileDescriptions.get(book.id) ?? null;
    const source = state.fileCoverSource ?? "generated";
    state.coverSource = source;
    state.coverManual = false;
    state.coverUrl = null;
    coverDataByBook.set(book.id, originalCoverData.get(book.id) ?? MOCK_COVER);
  }
  const appendMockLog = (
    level: DiagnosticLevel,
    event: string,
    message: string,
  ) => {
    diagnosticEntries.push({ at: Date.now(), level, event, message });
    if (diagnosticEntries.length > 2000) {
      diagnosticEntries.splice(0, diagnosticEntries.length - 2000);
    }
    writeStored(MOCK_DIAGNOSTICS_KEY, diagnosticEntries);
  };
  const storedReading = readStored<Record<number, StoredReading>>(
    MOCK_READING_KEY,
    {},
  );
  const bookmarkStore = readStored<Record<number, Bookmark[]>>(
    MOCK_BOOKMARKS_KEY,
    {},
  );
  let nextBookmarkId =
    Math.max(
      0,
      ...Object.values(bookmarkStore).flatMap((list) => list.map((b) => b.id)),
    ) + 1;
  const annotationStore = readStored<Record<number, Annotation[]>>(
    MOCK_ANNOTATIONS_KEY,
    {},
  );
  let nextAnnotationId =
    Math.max(
      0,
      ...Object.values(annotationStore).flatMap((list) =>
        list.map((annotation) => annotation.id),
      ),
    ) + 1;
  let pendingBackup: { token: string; name: string } | null = null;
  let nextBackupToken = 1;
  for (const book of books) {
    const stored = storedReading[book.id];
    if (stored) {
      book.readingStatus = stored.status;
      book.lastOpenedAt = stored.lastOpenedAt ?? null;
      progress.set(book.id, stored.progress);
    }
  }

  function saveReading(bookId: number, next: StoredReading) {
    const openedAt = next.lastOpenedAt ?? Math.floor(Date.now() / 1000);
    storedReading[bookId] = { ...next, lastOpenedAt: openedAt };
    writeStored(MOCK_READING_KEY, storedReading);
    const book = books.find((candidate) => candidate.id === bookId);
    if (book) {
      book.readingStatus = next.status;
      book.lastOpenedAt = openedAt;
      books = [...books];
    }
    progress.set(bookId, next.progress);
  }

  function addDownloadedBook(download: Download): number {
    const bookWidth = downloadBookWidth(download);
    let shelf = findShelfWithRoom(shelves, books, bookWidth);
    if (!shelf) {
      shelf = appendShelf(DEFAULT_SHELF_WIDTH_PX);
      shelves = [...shelves, shelf];
    }
    const used = new Set(
      books
        .filter((book) => book.shelfId === shelf!.id)
        .map((book) => book.slotIndex ?? 0),
    );
    let slotIndex = 0;
    while (used.has(slotIndex)) slotIndex += 1;
    const book: Book = {
      id: nextBookId++,
      contentHash: `mock-download-${download.id}`,
      format: download.format,
      title: download.title,
      authors: download.authors,
      series: null,
      language: null,
      description: null,
      publisher: null,
      publishedDate: download.year ? String(download.year) : null,
      identifier: null,
      pageCount: null,
      addedAt: Math.floor(Date.now() / 1000),
      shelfId: shelf.id,
      slotIndex,
      readingStatus: "unread",
      labels: [],
    };
    books = [...books, book];
    return book.id;
  }

  function finishMockDownload(id: number) {
    downloadTimers.delete(id);
    const index = downloads.findIndex((download) => download.id === id);
    if (index < 0) return;
    const current = downloads[index];
    if (current.state !== "running") return;
    if (config.downloadFail && !downloadFailedOnce.has(id)) {
      downloadFailedOnce.add(id);
      const code = config.downloadFailCode ?? "mirror_failed";
      const message =
        code === "offline"
          ? "The network is unavailable. Your shelf is unaffected."
          : code === "truncated_file"
            ? "The file arrived incomplete. Retry to resume where it stopped."
            : "The download mirror refused or timed out. Try again.";
      downloads[index] = {
        ...current,
        state: "failed",
        error: message,
        errorCode: code,
        phase: null,
        finishedAt: Math.floor(Date.now() / 1000),
      };
      return;
    }
    const bookId = addDownloadedBook(current);
    downloads[index] = {
      ...current,
      state: "completed",
      bytes: current.bytes,
      error: null,
      errorCode: null,
      phase: null,
      bookId,
      filename: `${current.authors[0] ?? "Unknown author"} - ${current.title} (${current.year ?? "n.d."}).${current.format}`,
      finishedAt: Math.floor(Date.now() / 1000),
    };
  }

  /**
   * A deterministic phase walk: resolving → connecting → downloading (byte
   * ticks) → verifying → landing → completed. `downloadPhaseMs` holds the
   * short phases open long enough to observe; the default keeps one tick per
   * phase so existing timing stays close.
   */
  function scheduleMockDownload(id: number) {
    const step = config.downloadStepMs ?? 45;
    const phaseMs = config.downloadPhaseMs ?? step;
    const syntheticTotal = 48_332_800; // about 46.1 MB

    const later = (delay: number, run: (index: number) => void) => {
      const timer = window.setTimeout(() => {
        const index = downloads.findIndex((download) => download.id === id);
        if (index < 0) return;
        const row = downloads[index];
        if (row.state !== "running" && row.state !== "queued") return;
        run(index);
      }, delay);
      downloadTimers.set(id, timer);
    };

    const setPhase = (index: number, phase: Download["phase"], extra = {}) => {
      downloads[index] = { ...downloads[index], ...extra, phase };
    };

    later(step, (index) => {
      const row = downloads[index];
      downloads[index] = {
        ...row,
        state: "running",
        phase: "resolving",
        totalBytes: null,
        mirror: mirrorHostOf(row.mirrorUrls[0] ?? "") ?? row.source,
      };
      later(phaseMs, (connecting) => {
        setPhase(connecting, "connecting");
        later(phaseMs, (downloading) => {
          setPhase(downloading, "downloading", {
            totalBytes: config.downloadUnknownTotal ? null : syntheticTotal,
            bytes: 0,
            partNumber: config.downloadParts ? 1 : null,
            partCount: config.downloadParts ?? null,
          });
          const tick = () => {
            const current = downloads.findIndex(
              (download) => download.id === id,
            );
            if (current < 0) {
              downloadTimers.delete(id);
              return;
            }
            const row = downloads[current];
            if (row.state !== "running") {
              downloadTimers.delete(id);
              return;
            }
            const next = Math.min(
              syntheticTotal,
              row.bytes + Math.ceil(syntheticTotal / 6),
            );
            const failover =
              config.downloadFailover === true && next < syntheticTotal;
            downloads[current] = {
              ...row,
              bytes: next,
              partNumber:
                config.downloadParts && config.downloadParts > 1
                  ? Math.min(
                      config.downloadParts,
                      1 + Math.floor((next / syntheticTotal) * config.downloadParts),
                    )
                  : null,
              error: failover ? "Trying another mirror…" : null,
              mirror: failover
                ? mirrorHostOf(
                    row.mirrorUrls[1] ?? row.mirrorUrls[0] ?? "",
                  ) ?? row.mirror
                : row.mirror,
            };
            if (next >= syntheticTotal) {
              setPhase(current, "verifying");
              later(phaseMs, (landing) => {
                setPhase(landing, "landing");
                later(phaseMs, () => finishMockDownload(id));
              });
              return;
            }
            later(step, tick);
          };
          later(step, tick);
        });
      });
    });
  }

  const status = (): LibraryStatus => ({ state, folderName });

  function labelUsage(): LabelUsage[] {
    return labels.map((label) => ({
      ...label,
      bookCount: books.filter((book) =>
        book.labels.some((worn) => worn.id === label.id),
      ).length,
    }));
  }

  function findLabel(labelId: number): Label {
    const label = labels.find((candidate) => candidate.id === labelId);
    if (!label) {
      throw { code: "label_not_found", message: "That label could not be found." };
    }
    return label;
  }

  function updateLabelEverywhere(label: Label) {
    labels = labels.map((candidate) =>
      candidate.id === label.id ? { ...label } : candidate,
    );
    books = books.map((book) => ({
      ...book,
      labels: book.labels.map((worn) =>
        worn.id === label.id ? { ...label } : worn,
      ),
    }));
  }

  function progressFor(book: Book): number {
    if (progress.has(book.id)) return progress.get(book.id) ?? 0;
    return book.readingStatus === "finished"
      ? 1
      : book.readingStatus === "reading"
        ? 0.42
        : 0;
  }

  function booksOnShelf(shelfId: number): Book[] {
    return books.filter((book) => book.shelfId === shelfId);
  }

  function objectsOnShelf(shelfId: number): ShelfObject[] {
    return shelfObjects.filter((object) => object.shelfId === shelfId);
  }

  /** Persist the reader's objects so they survive a reload, as the DB does. */
  function persistShelfObjects() {
    writeStored(MOCK_SHELF_OBJECTS_KEY, shelfObjects);
  }

  /** The library state and id source the object commands work through. */
  const objectContext: ShelfObjectContext = {
    books: () => books,
    shelves: () => shelves,
    objects: () => shelfObjects,
    stacks: () => stacks,
    setObjects: (next) => {
      shelfObjects = next;
      persistShelfObjects();
    },
    nextId: () => nextShelfObjectId++,
  };

  /** The library state the stack commands work through. */
  const stackContext: StackContext = {
    books: () => books,
    shelves: () => shelves,
    objects: () => shelfObjects,
    stacks: () => stacks,
    setStacks: (next) => {
      stacks = next;
      writeStored(MOCK_STACKS_KEY, stacks);
    },
  };

  /** A shelf appended at the wall's end, which is where a new one goes. */
  function appendShelf(widthPx: number): Shelf {
    return { id: nextShelfId++, ordinal: shelves.length, widthPx };
  }

  function rescan(): ScanReport {
    const report: ScanReport = {
      total: books.length,
      added: 0,
      relinked: 0,
      removed: 0,
      duplicates: 0,
      skipped: [],
      narrationIssues: [],
      placements: [],
    };

    for (const add of scanAdds) {
      if (books.some((book) => book.contentHash === add.contentHash)) {
        report.relinked += 1;
        continue;
      }
      const width = bookWidthPx(add);
      let shelf = findShelfWithRoom(shelves, books, width);
      let appendedShelf = false;
      if (!shelf) {
        shelf = appendShelf(DEFAULT_SHELF_WIDTH_PX);
        shelves = [...shelves, shelf];
        appendedShelf = true;
      }
      const used = new Set(
        booksOnShelf(shelf.id).map((book) => book.slotIndex ?? 0),
      );
      let slotIndex = 0;
      while (used.has(slotIndex)) slotIndex += 1;
      const book: Book = {
        ...add,
        id: nextBookId++,
        shelfId: shelf.id,
        slotIndex,
      };
      books = [...books, book];
      report.added += 1;
      report.total += 1;
      report.placements.push({
        bookId: book.id,
        shelfId: shelf.id,
        shelfOrdinal: shelf.ordinal,
        appendedShelf,
      });
    }
    scanAdds = [];
    return report;
  }

  const base: Platform = {
    ...mockAlignCommands(align),
    ...mockPackCommands(packs),
    ...previewMock(config),
    appInfo: async () => MOCK_APP_INFO,
    searchLibgen: async (query) => mockSearch(config, query, false),
    searchCatalog: async (query) =>
      mockSearch(config, query, config.includeMotw ?? true),
    resultCover: async (md5, coverUrl, size = "thumb") =>
      mockResultCover(
        config,
        md5,
        coverUrl,
        size,
        config.searchResults ?? [
          ...MOCK_SEARCH_RESULTS,
          ...MOCK_AUDIO_RESULTS,
          MOCK_BAY_RESULT,
        ],
      ),
    enqueueDownload: async (request) => {
      const completed = downloads.find(
        (download) =>
          download.md5.toLowerCase() === request.md5.toLowerCase() &&
          download.state === "completed",
      );
      if (completed) {
        const duplicate: Download = {
          id: nextDownloadId++,
          ...request,
          state: "completed",
          mirror: null,
          phase: null,
          bytes: 0,
          totalBytes: null,
          partNumber: null,
          partCount: null,
          error: "Already in your library",
          errorCode: "duplicate",
          bookId: completed.bookId,
          filename: completed.filename,
          createdAt: Math.floor(Date.now() / 1000),
          finishedAt: Math.floor(Date.now() / 1000),
        };
        downloads = [duplicate, ...downloads];
        return { ...duplicate };
      }
      const active = downloads.find(
        (download) =>
          download.md5.toLowerCase() === request.md5.toLowerCase() &&
          (download.state === "queued" || download.state === "running"),
      );
      if (active) return { ...active };
      const row: Download = {
        id: nextDownloadId++,
        ...request,
        state: "queued",
        mirror: null,
        phase: "queued",
        bytes: 0,
        totalBytes: null,
        partNumber: null,
        partCount: null,
        error: null,
        errorCode: null,
        bookId: null,
        filename: null,
        createdAt: Math.floor(Date.now() / 1000),
        finishedAt: null,
      };
      downloads = [row, ...downloads];
      scheduleMockDownload(row.id);
      return { ...row };
    },
    listDownloads: async () => downloads.map((download) => ({ ...download })),
    // A browser has no foreground service and needs none: the mock's timers
    // keep the row moving while the tab is open, so these are honest no-ops.
    downloadServiceStart: async () => {},
    downloadServiceProgress: async () => {},
    downloadServiceFinish: async () => {},
    downloadServiceStop: async () => {},
    cancelDownload: async (id) => {
      const timer = downloadTimers.get(id);
      if (timer !== undefined) {
        window.clearTimeout(timer);
        window.clearInterval(timer);
        downloadTimers.delete(id);
      }
      downloads = downloads.map((download) =>
        download.id === id
          ? {
              ...download,
              state: "cancelled",
              error: null,
              errorCode: null,
              phase: null,
              finishedAt: Math.floor(Date.now() / 1000),
            }
          : download,
      );
    },
    retryDownload: async (id) => {
      const existing = downloads.find((download) => download.id === id);
      if (!existing) {
        throw { code: "download_not_found", message: "That download could not be found." };
      }
      downloads = downloads.map((download) =>
        download.id === id
          ? {
              ...download,
              state: "queued",
              mirror: null,
              phase: "queued",
              bytes: 0,
              totalBytes: null,
              partNumber: null,
              partCount: null,
              error: null,
              errorCode: null,
              finishedAt: null,
            }
          : download,
      );
      scheduleMockDownload(id);
      return { ...downloads.find((download) => download.id === id)! };
    },
    listBooks: async () => {
      await libraryDelay();
      return books.map(withCachedSpine);
    },
    listShelves: async () => {
      await libraryDelay();
      return shelves;
    },
    getBookDetail: async (id) => {
      await mockDetailDelay(config);
      const book = books.find((candidate) => candidate.id === id);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const state = ensureEnrichment(book);
      return {
        ...book,
        spineStyle: normaliseSpineStyle(
          spineStyles.get(id) ?? book.spineStyle ?? "art",
        ),
        leanDeg: latestLean(id),
        footOffset: latestFootOffset(id),
        coverDataUrl: coverDataByBook.get(id) ?? MOCK_COVER,
        enrichment: { ...state, hasGap: hasGap(book, state) },
      };
    },
    narration: async (bookId) => {
      const narration = narrations.get(bookId);
      return narration ? { ...narration } : null;
    },
    playbackPlay: async (bookId, positionMs) => playback.play(bookId, positionMs),
    playbackPause: async () => playback.pause(),
    playbackStop: async () => playback.stop(),
    playbackSeek: async (positionMs) => playback.seek(positionMs),
    playbackSetSpeed: async (speed) => playback.setSpeed(speed),
    playbackSetSleepTimer: async (minutes) => playback.setSleepTimer(minutes),
    playbackState: async () => playback.state(),
    playbackKeepScreenOn: mockKeepScreenOn,
    onPlayback: async (handler) => playback.subscribe(handler),
    narrationCandidates: async (bookId) =>
      mockNarrationCandidates(books, bookId, narrations, (book) => {
        const stored = storedReading[book.id];
        return (
          (stored?.progress ?? progressFor(book)) > 0 ||
          Boolean(stored?.locator)
        );
      }),
    textCandidates: async (narrationBookId) =>
      mockTextCandidates(books, narrationBookId, narrations),
    pairNarration: async (bookId, narrationBookId, confirm = false) => {
      const target = books.find((book) => book.id === bookId);
      const source = books.find((book) => book.id === narrationBookId);
      if (!target || !source) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      if (
        target.format === "audio" ||
        source.format !== "audio" ||
        !narrations.has(source.id)
      ) {
        throw {
          code: "invalid_pairing",
          message: "That narration cannot be paired with this Book.",
        };
      }
      if (narrations.has(target.id)) {
        throw {
          code: "narration_present",
          message: "That Book already has a narration. Unpair it first.",
        };
      }
      const stored = storedReading[source.id];
      const hasPosition =
        (stored?.progress ?? progressFor(source)) > 0 ||
        Boolean(stored?.locator);
      const labels = source.labels.length;
      if ((labels > 0 || hasPosition) && !confirm) {
        return {
          state: "needsConfirmation",
          narrationBookId: source.id,
          labels,
          hasPosition,
        } as PairNarrationOutcome;
      }
      const narration = narrations.get(source.id);
      if (narration) {
        narrations.set(target.id, { ...narration, bookId: target.id });
      }
      narrations.delete(source.id);
      books = applyDelete(books, shelves, source.id);
      books = books.filter((book) => book.id !== source.id);
      // A new pair starts a fresh alignment, never the previous map.
      align.invalidate(target.id);
      return { state: "paired", bookId: target.id } as PairNarrationOutcome;
    },
    relinkNarration: async (bookId) => {
      const report = rescan();
      report.relinked += mockRelinkNarration(narrations, bookId, relinkable);
      return report;
    },
    unpairNarration: async (bookId) => {
      const target = books.find((book) => book.id === bookId);
      const narration = narrations.get(bookId);
      if (!target) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      if (!narration || target.format === "audio") {
        throw {
          code: "narration_missing",
          message: "That Book has no narration to unpair.",
        };
      }
      const width = bookWidthPx(target);
      let shelf = findShelfWithRoom(shelves, books, width);
      let slotIndex: number;
      if (!shelf) {
        const ordinal = shelves.length;
        shelf = {
          id: nextShelfId++,
          ordinal,
          widthPx: Math.max(DEFAULT_SHELF_WIDTH_PX, width),
        };
        shelves = [...shelves, shelf];
        slotIndex = 0;
      } else {
        const used = new Set(
          booksOnShelf(shelf.id).map((book) => book.slotIndex ?? 0),
        );
        slotIndex = 0;
        while (used.has(slotIndex)) slotIndex += 1;
      }
      const audioId = nextBookId++;
      const audio: Book = {
        ...target,
        id: audioId,
        contentHash: `mock-audio-${audioId}`,
        format: "audio",
        pageCount: null,
        shelfId: shelf.id,
        slotIndex,
        readingStatus: "unread",
        labels: [],
        spineStyle: "art",
      };
      books = [...books, audio];
      narrations.set(audioId, { ...narration, bookId: audioId });
      narrations.delete(bookId);
      // Unpairing stops text-following for the pair immediately.
      align.invalidate(bookId);
      return audioId;
    },
    editBook: async (bookId, changes) =>
      editMockBook(bookId, changes, books, coverDataByBook, ensureEnrichment, hasGap, MOCK_COVER),
    enrichmentSettings: async () => ({
      mode: enrichmentMode,
      sourceLabel: enrichmentSourceLabel,
      sourceUrl: enrichmentSourceUrl,
      batchLimit: enrichmentConfig.batchLimit ?? 20,
    }),
    setEnrichmentMode: async (mode) => {
      if (enrichmentConfig.setModeError) {
        throw enrichmentConfig.setModeError;
      }
      enrichmentMode = mode;
      writeStored(MOCK_ENRICHMENT_KEY, mode);
      return {
        mode,
        sourceLabel: enrichmentSourceLabel,
        sourceUrl: enrichmentSourceUrl,
        batchLimit: enrichmentConfig.batchLimit ?? 20,
      };
    },
    defineWord: async (rawWord) => {
      const word = rawWord
        .trim()
        .toLowerCase()
        .replace(/^[^a-z0-9]+|[^a-z0-9]+$/g, "");
      const base = {
        word,
        found: false,
        headword: null,
        simple: null,
        ipa: null,
        senses: [],
        source: "none" as const,
        cached: false,
        reason: "not_found" as const,
      };
      const fixtures: Record<string, DefineOutcome> = {
        lamp: {
          ...base,
          found: true,
          headword: "lamp",
          simple: "A device that produces light.",
          senses: [
            {
              partOfSpeech: "noun",
              gloss: "a device for giving light, or one that holds a lamp bulb",
              example: "the lamp on the desk",
            },
            {
              partOfSpeech: "noun",
              gloss: "the light itself as produced by such a device",
              example: null,
            },
          ],
          source: "offline",
          reason: null,
        },
        draught: {
          ...base,
          found: true,
          headword: "draught",
          ipa: "/drɑːft/",
          senses: [
            {
              partOfSpeech: "noun",
              gloss: "a current of air moving in a room or other enclosed space",
              example: "a cold draught from under the door",
            },
          ],
          source: "online",
          reason: null,
        },
        serendipity: {
          ...base,
          found: true,
          headword: "serendipity",
          simple:
            "It means finding valuable, pleasant things by chance, luck, or unexpected good fortune.",
          senses: [
            {
              partOfSpeech: "noun",
              gloss: "good luck in making unexpected and fortunate discoveries",
              example: null,
            },
          ],
          source: "offline",
          reason: null,
        },
        petrichor: {
          ...base,
          found: true,
          headword: "petrichor",
          ipa: "/ˈpɛtɹɪkɚ/",
          senses: [
            {
              partOfSpeech: "noun",
              gloss:
                "The distinctive scent, caused by geosmin, which accompanies the first rain after a long, warm, dry spell.",
              example: null,
            },
          ],
          source: "online",
          reason: null,
        },
        ran: {
          ...base,
          found: true,
          headword: "run",
          simple: "The simple past of run.",
          senses: [
            {
              partOfSpeech: "verb",
              gloss: "move at a speed faster than a walk",
              example: "she ran to the station",
            },
            {
              partOfSpeech: "noun",
              gloss: "a race run on foot",
              example: null,
            },
          ],
          source: "offline",
          reason: null,
        },
      };
      return fixtures[word] ?? { ...base, word };
    },
    lookupEnrichment: async (bookId, force = false) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      if (enrichmentConfig.lookupDelayMs) {
        await new Promise<void>((resolve) =>
          window.setTimeout(resolve, enrichmentConfig.lookupDelayMs),
        );
      }
      const outcome =
        enrichmentConfig.lookup?.[bookId] ??
        ({ state: "noMatch", source: "open_library", reason: "no_result" } as const);
      if (outcome.state !== "applied") {
        // A forced refresh may be asked again in the same test; the fixture is
        // intentionally stable.
        void force;
        return outcome;
      }
      const state = ensureEnrichment(book);
      const fields = outcome.fields.filter(
        (field) =>
          !(field === "description" && state.descriptionSource === "manual") &&
          !(field === "cover" && state.coverManual),
      );
      if (fields.length === 0) {
        return { state: "noMatch", source: "open_library", reason: "nothing_missing" } as const;
      }
      applyEnrichmentFields(
        book,
        state,
        fields,
        outcome.attribution,
      );
      return { ...outcome, fields };
    },
    acceptEnrichmentCandidate: async (bookId, key) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const outcome = enrichmentConfig.lookup?.[bookId];
      if (outcome?.state !== "needsReview") {
        throw { code: "candidate_expired", message: "That match is no longer available." };
      }
      const candidate = outcome.candidates.find((entry) => entry.key === key);
      if (!candidate) {
        throw { code: "candidate_expired", message: "That match is no longer available." };
      }
      const state = ensureEnrichment(book);
      const fields = [
        ...(book.description ? [] : ["description"]),
        ...(state.coverSource === "generated" ? ["cover"] : []),
      ];
      applyEnrichmentFields(
        book,
        state,
        fields,
        outcome.attribution,
      );
      return {
        state: "applied",
        source: "open_library",
        fields,
        attribution: outcome.attribution,
      } as const;
    },
    cancelEnrichment: async () => {},
    editBlurb: async (bookId, text) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const state = ensureEnrichment(book);
      const cleaned = text?.trim() ? text.trim() : null;
      book.description = cleaned;
      state.descriptionSource = cleaned ? "manual" : null;
      state.descriptionUrl = null;
      books = [...books];
    },
    revertEnrichment: async (bookId) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const state = ensureEnrichment(book);
      if (state.descriptionSource !== "manual") {
        restoreOriginal(book, state);
      }
      books = [...books];
    },
    enrichmentTargets: async (limit) =>
      books
        .filter((book) => hasGap(book, ensureEnrichment(book)))
        .slice(0, limit),
    coverChoices: async (bookId) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const state = ensureEnrichment(book);
      const current = {
        key: "current",
        source: state.coverSource ?? "generated",
        label: "Current cover",
        detail: "The cover shown in the Flip now.",
        previewDataUrl: coverDataByBook.get(bookId) ?? MOCK_COVER,
        isCurrent: true,
        isOriginal: false,
      };
      const originalSource = state.fileCoverSource ?? "generated";
      const original = {
        key: originalSource === "generated" ? "generated" : "original",
        source: originalSource,
        label:
          originalSource === "generated"
            ? "Generated plate"
            : "Cover from this book",
        detail:
          originalSource === "generated"
            ? "The generated cover used when a book has no image."
            : `The cover ${originalSource} in this book.`,
        previewDataUrl: originalCoverData.get(bookId) ?? MOCK_COVER,
        isCurrent: !state.coverManual && state.coverSource === originalSource,
        isOriginal: true,
      };
      return {
        current,
        original,
        online: enrichmentConfig.cachedCoverCandidates?.[bookId] ?? [],
        sourceLabel: enrichmentSourceLabel,
      };
    },
    lookupCoverCandidates: async (bookId) => {
      if (enrichmentConfig.lookupDelayMs) {
        await new Promise<void>((resolve) =>
          window.setTimeout(resolve, enrichmentConfig.lookupDelayMs),
        );
      }
      const configured = enrichmentConfig.coverLookup?.[bookId];
      if (configured) return configured;
      const candidates = enrichmentConfig.coverCandidates?.[bookId] ?? [];
      if (candidates.length === 0) {
        return { state: "noMatch", source: "open_library", reason: "no_cover" } as const;
      }
      return {
        state: "found",
        candidates,
        attribution: {
          label: enrichmentSourceLabel,
          url: enrichmentSourceUrl,
          fields: ["cover"],
        },
      } as const;
    },
    applyCoverChoice: async (bookId, choice, acknowledged = false) => {
      if (enrichmentConfig.applyError) throw enrichmentConfig.applyError;
      if (choice.warning && !acknowledged) {
        throw {
          code: "cover_needs_acknowledgement",
          message: choice.warning,
        };
      }
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const state = ensureEnrichment(book);
      const source = choice.source as CoverSource;
      const manual = !["embedded", "rendered", "generated"].includes(source);
      changeCover(
        book,
        state,
        source,
        choice.previewDataUrl ??
          originalCoverData.get(bookId) ??
          MOCK_COVER,
        manual,
        choice.sourceUrl ?? null,
      );
      if (manual && source !== "device") {
        state.attribution = {
          label: enrichmentSourceLabel,
          url: choice.sourceUrl ?? enrichmentSourceUrl,
          fields: ["cover"],
        };
      } else if (manual) {
        state.attribution = null;
      }
      books = [...books];
    },
    chooseDeviceCover: async (bookId) => {
      const configured = enrichmentConfig.devicePreview?.[bookId];
      if (configured !== undefined) return configured;
      return {
        token: `device-${bookId}-${nextDeviceToken++}`,
        previewDataUrl: MOCK_ALT_COVER,
        width: 600,
        height: 900,
        warning: null,
      };
    },
    applyDeviceCover: async (bookId, token, acknowledged = false) => {
      if (enrichmentConfig.applyError) throw enrichmentConfig.applyError;
      if (usedDeviceTokens.has(token)) {
        throw {
          code: "cover_token_invalid",
          message: "That cover choice has expired. Choose it again.",
        };
      }
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const preview = enrichmentConfig.devicePreview?.[bookId];
      if (preview?.warning && !acknowledged) {
        throw { code: "cover_needs_acknowledgement", message: preview.warning };
      }
      usedDeviceTokens.add(token);
      const state = ensureEnrichment(book);
      changeCover(
        book,
        state,
        "device",
        preview?.previewDataUrl ?? MOCK_ALT_COVER,
        true,
        null,
      );
      books = [...books];
    },
    resetCover: async (bookId) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) throw { code: "book_not_found", message: "That book could not be found." };
      const state = ensureEnrichment(book);
      const source = state.fileCoverSource ?? "generated";
      changeCover(
        book,
        state,
        source,
        originalCoverData.get(bookId) ?? MOCK_COVER,
        false,
        null,
      );
      if (
        state.attribution?.fields.every((field) => field === "cover") ??
        false
      ) {
        state.attribution = null;
      }
      books = [...books];
    },
    libraryStatus: async () => status(),
    chooseLibraryFolder: async () => {
      state = "ready";
      folderName = folderName ?? "PocketLibrary";
      books = seedBooks(config.books);
      for (const book of books) {
        const stored = storedReading[book.id];
        if (stored) book.readingStatus = stored.status;
      }
      labels = seedLabels(config, books);
      shelves = initialShelves(config, books);
      scanAdds = config.scanAdds ? [...config.scanAdds] : [];
      nextLabelId = Math.max(0, ...labels.map((label) => label.id)) + 1;
      return status();
    },
    rescanLibrary: async () => rescan(),
    tidyLibraryQuietly: async () => {},
    createShelf: async (widthPx) => {
      const invalid = shelfWidthError(widthPx);
      if (invalid) throw invalid;
      const shelf = appendShelf(widthPx);
      shelves = [...shelves, shelf];
      return { ...shelf };
    },
    createShelfAt: async (widthPx, ordinal) => {
      const shelf = shelfForInsert(shelves, widthPx, ordinal, nextShelfId);
      nextShelfId += 1;
      shelves = shelvesAfterInsert(shelves, shelf);
      return { ...shelf };
    },
    setShelfWidth: async (shelfId, widthPx) => {
      const invalid = shelfWidthError(widthPx);
      if (invalid) throw invalid;
      const shelf = shelves.find((candidate) => candidate.id === shelfId);
      if (!shelf) {
        throw { code: "shelf_not_found", message: "That shelf could not be found." };

      }
      const used = shelfUsedPx(booksOnShelf(shelfId));
      if (widthPx < used) throw tooNarrowError(used, widthPx);
      shelves = shelves.map((candidate) =>
        candidate.id === shelfId ? { ...candidate, widthPx } : candidate,
      );
      return widthPx;
    },
    deleteShelf: async (shelfId) => {
      const shelf = shelves.find((candidate) => candidate.id === shelfId);
      if (!shelf) {
        throw { code: "shelf_not_found", message: "That shelf could not be found." };
      }
      const row = booksOnShelf(shelfId);
      const piles = stacks.filter((stack) => stack.shelfId === shelfId);
      const objects = objectsOnShelf(shelfId);
      const refusal = shelfDeleteRefusal(
        shelves.length,
        row.length,
        piles.length,
        objects.length,
      );
      if (refusal) throw refusal;
      shelves = shelvesAfterDelete(shelves, shelfId);
    },
    shelfRoom: async (shelfId) => {
      const shelf = shelves.find((candidate) => candidate.id === shelfId);
      if (!shelf) {
        throw { code: "shelf_not_found", message: "That shelf could not be found." };
      }
      return shelfRoomOf(shelf, booksOnShelf(shelfId), objectsOnShelf(shelfId));
    },
    getDownloadNaming: async () => downloadNaming,
    setDownloadNaming: async (pattern) => {
      const trimmed = pattern.trim();
      if (!validDownloadNaming(trimmed)) {
        throw {
          code: "invalid_download_naming",
          message:
            "Choose a pattern using only {author}, {title} and {year}, with both braces.",
        };
      }
      downloadNaming = trimmed;
      writeStored(MOCK_DOWNLOAD_NAMING_KEY, downloadNaming);
      return downloadNaming;
    },
    moveBook: async (bookId, shelfId, slotIndex) => {
      if (config.moveDelayMs) {
        await new Promise((resolve) =>
          window.setTimeout(resolve, config.moveDelayMs),
        );
      }
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      const shelf = shelves.find((candidate) => candidate.id === shelfId);
      if (!shelf) {
        throw { code: "invalid_target", message: "That book cannot be placed there." };
      }
      const sameShelf = book.shelfId === shelfId;
      const targetBooks = books.filter(
        (candidate) => candidate.shelfId === shelfId && candidate.id !== bookId,
      );
      if (
        !Number.isInteger(slotIndex) ||
        slotIndex < 0 ||
        slotIndex > targetBooks.length
      ) {
        throw { code: "invalid_target", message: "That book cannot be placed there." };
      }
      if (!sameShelf) {
        // An anchored object describes this book on its current shelf;
        // carrying the book away would strand it or silently move it.
        // Refuse, naming the object — mirrors core `move_book`.
        const anchored = shelfObjects.find(
          (object) => object.bookId === bookId && object.depth !== "board",
        );
        if (anchored) {
          throw {
            code: "anchored_object",
            message: `The ${anchored.kind} stands against that book on this shelf — move it in Edit first.`,
          };
        }
        // The target's row includes its board objects: they are as real as a
        // spine, so a book cannot be dropped on top of them.
        const boardObjects = objectsOnShelf(shelfId).filter(
          (object) => object.depth === "board",
        );
        // Board objects spend their scaled widths, as rowSpend counts them.
        const used = usedPx([
          ...targetBooks.map(bookWidthPx),
          ...boardObjects.map((object) => scaledWidth(object)),
        ]);
        const items = targetBooks.length + boardObjects.length;
        const width = bookWidthPx(book);
        if (!fits(shelf.widthPx, items, used, width)) {
          throw noRoomError(items, width, shelf.widthPx, used);
        }
      }
      books = applyMove(books, shelves, bookId, shelfId, slotIndex);
    },
    deleteBook: async (bookId) => {
      if (!books.some((book) => book.id === bookId)) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      books = applyDelete(books, shelves, bookId);
      books = books.filter((book) => book.id !== bookId);
      // An object anchored to a deleted book goes with it, as the database's
      // ON DELETE CASCADE does; a board object stays.
      shelfObjects = shelfObjects.filter(
        (object) =>
          (object.bookId === null || object.bookId !== bookId) &&
          // An object resting on a pile whose base is deleted has nothing to
          // stand on; it leaves with the pile's base.
          true,
      );
      // A deletion can lower a pile or dissolve it; an object on top of a pile
      // that no longer exists goes too.
      stacks = stackBeforeDelete(stacks, bookId);
      shelfObjects = shelfObjects.filter(
        (object) =>
          object.depth !== "top" ||
          stacks.some((stack) => stack.stackId === object.bookId),
      );
      // A pose follows its book: no orphan lean or foot offset outlives the
      // binding.
      if (bookLeans.delete(bookId) || bookFootOffsets.delete(bookId)) {
        writeStored(MOCK_BOOK_LEANS_KEY, Object.fromEntries(bookLeans));
        writeStored(
          MOCK_FOOT_OFFSETS_KEY,
          Object.fromEntries(bookFootOffsets),
        );
        exposeMockSpine();
      }
    },
    listShelfObjects: async () => listShelfObjects(objectContext),
    placeShelfObject: async (shelfId, kind, depth, anchorBookId, x, afterBookId, style) => placeShelfObject(objectContext, shelfId, kind, depth, anchorBookId, x, afterBookId, style),
    updateShelfObjectPicture: async (objectId, style) => updateShelfObjectPicture(objectContext, objectId, style),
    resizeShelfObject: async (objectId, scalePct) => resizeShelfObject(objectContext, objectId, scalePct),
    // The mock runs in a browser, whose own decoders run before this seam;
    // there is no shell decoder to fall back to.
    decodePictureImage: async () => null,
    moveShelfObject: async (objectId, depth, anchorBookId, x, afterBookId, shelfId) =>
      moveShelfObject(objectContext, objectId, depth, anchorBookId, x, afterBookId, shelfId),
    removeShelfObject: async (objectId) =>
      removeShelfObject(objectContext, objectId),
    listStacks: async () => listStacks(stackContext),
    formStack: async (bookIds) => formStack(stackContext, bookIds),
    addToStack: async (bookId, stackId, position) =>
      addToStack(stackContext, bookId, stackId, position),
    moveStackBand: async (bookId, position) =>
      moveStackBand(stackContext, bookId, position),
    poseStackBand: async (bookId, yawDeg, dxPx, dzPx) =>
      poseStackBand(stackContext, bookId, yawDeg, dxPx, dzPx),
    liftStackBand: async (bookId) => liftStackBand(stackContext, bookId),
    listLabels: async () => labelUsage(),
    createLabel: async (name, colour) => {
      const trimmed = name.trim();
      if (!trimmed) {
        throw { code: "invalid_label_name", message: "A label needs a name." };
      }
      if (!LABEL_PALETTE.some((entry) => entry.colour === colour)) {
        throw {
          code: "invalid_label_colour",
          message: "Choose one of the printed label colours.",
        };
      }
      if (
        labels.some(
          (label) => label.name.toLowerCase() === trimmed.toLowerCase(),
        )
      ) {
        throw {
          code: "label_exists",
          message: "A label with that name already exists.",
        };
      }
      const label: Label = {
        id: nextLabelId++,
        name: trimmed,
        colour,
        createdAt: Math.floor(Date.now() / 1000),
      };
      labels = [...labels, label];
      return { ...label };
    },
    renameLabel: async (labelId, name) => {
      const trimmed = name.trim();
      if (!trimmed) {
        throw { code: "invalid_label_name", message: "A label needs a name." };
      }
      if (
        labels.some(
          (label) =>
            label.id !== labelId &&
            label.name.toLowerCase() === trimmed.toLowerCase(),
        )
      ) {
        throw {
          code: "label_exists",
          message: "A label with that name already exists.",
        };
      }
      const label = { ...findLabel(labelId), name: trimmed };
      updateLabelEverywhere(label);
      return { ...label };
    },
    recolourLabel: async (labelId, colour) => {
      if (!LABEL_PALETTE.some((entry) => entry.colour === colour)) {
        throw {
          code: "invalid_label_colour",
          message: "Choose one of the printed label colours.",
        };
      }
      const label = { ...findLabel(labelId), colour };
      updateLabelEverywhere(label);
      return { ...label };
    },
    deleteLabel: async (labelId) => {
      findLabel(labelId);
      labels = labels.filter((label) => label.id !== labelId);
      books = books.map((book) => ({
        ...book,
        labels: book.labels.filter((label) => label.id !== labelId),
      }));
    },
    attachLabel: async (bookId, labelId) => {
      const label = findLabel(labelId);
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      if (!book.labels.some((worn) => worn.id === labelId)) {
        book.labels = [...book.labels, { ...label }];
        books = [...books];
      }
    },
    detachLabel: async (bookId, labelId) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      book.labels = book.labels.filter((worn) => worn.id !== labelId);
      books = [...books];
    },
    readingState: async (bookId) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      const stored = storedReading[bookId];
      return {
        status: stored?.status ?? book.readingStatus,
        statusSource: stored?.statusSource ?? "auto",
        progress: stored?.progress ?? progressFor(book),
        locator: stored?.locator ?? null,
        audioPositionMs: stored?.audioPositionMs ?? null,
      };
    },
    setReadingStatus: async (bookId, nextStatus) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      const previous = storedReading[bookId];
      saveReading(bookId, {
        status: nextStatus,
        statusSource: "manual",
        progress:
          nextStatus === "finished" ? 1 : (previous?.progress ?? progressFor(book)),
        locator: previous?.locator ?? null,
        audioPositionMs: previous?.audioPositionMs ?? null,
      });
    },
    readBook: async (bookId) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      const url =
        config.bookFiles?.[bookId] ??
        (book.format === "pdf" ? MOCK_SAMPLE_PDF : MOCK_SAMPLE_EPUB);
      const response = await fetch(url);
      if (!response.ok) {
        throw { code: "read_book", message: "That book could not be read." };
      }
      return response.arrayBuffer();
    },
    recordOpen: async (bookId) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      const current = storedReading[bookId];
      if (current?.statusSource === "manual" || current?.status === "finished") {
        return;
      }
      saveReading(bookId, {
        status: "reading",
        statusSource: "auto",
        progress: current?.progress ?? 0,
        locator: current?.locator ?? null,
        audioPositionMs: current?.audioPositionMs ?? null,
      });
    },
    recordProgress: async (bookId, nextProgress, locator) => {
      const book = books.find((candidate) => candidate.id === bookId);
      if (!book) {
        throw { code: "book_not_found", message: "That book could not be found." };
      }
      const clamped = Math.max(0, Math.min(1, nextProgress));
      const current = storedReading[bookId];
      const nextStatus: ReadingStatus =
        current?.statusSource === "manual"
          ? current.status
          : clamped >= FINISHED_PROGRESS || current?.status === "finished"
            ? "finished"
            : "reading";
      saveReading(bookId, {
        status: nextStatus,
        statusSource: "auto",
        progress: clamped,
        locator: locator ?? current?.locator ?? null,
        audioPositionMs: current?.audioPositionMs ?? null,
      });
      return nextStatus;
    },
    listBookmarks: async (bookId) => [...(bookmarkStore[bookId] ?? [])],
    addBookmark: async (bookId, locator) => {
      const bookmark: Bookmark = {
        id: nextBookmarkId++,
        bookId,
        locator,
        createdAt: Math.floor(Date.now() / 1000),
      };
      bookmarkStore[bookId] = [...(bookmarkStore[bookId] ?? []), bookmark];
      writeStored(MOCK_BOOKMARKS_KEY, bookmarkStore);
      return { ...bookmark };
    },
    deleteBookmark: async (bookId, bookmarkId) => {
      bookmarkStore[bookId] = (bookmarkStore[bookId] ?? []).filter(
        (bookmark) => bookmark.id !== bookmarkId,
      );
      writeStored(MOCK_BOOKMARKS_KEY, bookmarkStore);
    },
    listAnnotations: async (bookId) => [
      ...(annotationStore[bookId] ?? []).map((annotation) => ({
        ...annotation,
      })),
    ],
    createAnnotation: async (bookId, kind, colour, note, locator) => {
      if (!locator.trim()) {
        throw {
          code: "invalid_reader_locator",
          message: "The reading position could not be saved.",
        };
      }
      const now = Math.floor(Date.now() / 1000);
      const trimmed = note?.trim() ?? "";
      const annotation: Annotation = {
        id: nextAnnotationId++,
        bookId,
        kind: trimmed ? "note" : kind === "note" ? "note" : "highlight",
        colour: colour?.trim() || null,
        note: trimmed || null,
        locator,
        createdAt: now,
        updatedAt: now,
      };
      annotationStore[bookId] = [...(annotationStore[bookId] ?? []), annotation];
      writeStored(MOCK_ANNOTATIONS_KEY, annotationStore);
      return { ...annotation };
    },
    updateAnnotation: async (bookId, annotationId, patch) => {
      const list = annotationStore[bookId] ?? [];
      const index = list.findIndex((annotation) => annotation.id === annotationId);
      if (index < 0) {
        throw {
          code: "annotation_not_found",
          message: "That annotation could not be found.",
        };
      }
      const current = list[index];
      const next: Annotation = {
        ...current,
        colour:
          patch.colour === undefined
            ? current.colour
            : patch.colour.trim() || null,
        note:
          patch.note === undefined ? current.note : patch.note.trim() || null,
        locator: patch.locator ?? current.locator,
        updatedAt: Math.floor(Date.now() / 1000),
      };
      if (patch.note !== undefined) {
        next.kind = next.note ? "note" : "highlight";
      }
      annotationStore[bookId] = list.map((annotation, at) =>
        at === index ? next : annotation,
      );
      writeStored(MOCK_ANNOTATIONS_KEY, annotationStore);
      return { ...next };
    },
    deleteAnnotation: async (bookId, annotationId) => {
      annotationStore[bookId] = (annotationStore[bookId] ?? []).filter(
        (annotation) => annotation.id !== annotationId,
      );
      writeStored(MOCK_ANNOTATIONS_KEY, annotationStore);
    },
    exportBackup: async () => {
      if ("backupExport" in config && config.backupExport === null) return null;
      return (
        config.backupExport ?? {
          fileName: "pocketlibrary-backup.pocketlibrary",
          bytes: 18_432,
          books: books.length,
        }
      );
    },
    previewBackup: async () => {
      if (config.backupError) throw config.backupError;
      const token = `mock-backup-${nextBackupToken++}`;
      pendingBackup = { token, name: "pocketlibrary-backup.pocketlibrary" };
      return {
        token,
        fileName: pendingBackup.name,
        preview: config.backupPreview ?? { matched: 3, new: 2 },
      };
    },
    importBackup: async (token, mode) => {
      if (config.backupError) throw config.backupError;
      if (!pendingBackup || pendingBackup.token !== token) {
        throw {
          code: "backup_selection_expired",
          message: "That archive is no longer selected. Choose it again.",
        };
      }
      pendingBackup = null;
      const matched = config.backupPreview?.matched ?? 3;
      const added = config.backupPreview?.new ?? 2;
      const report =
        mode === "replace"
          ? (config.backupReplaceReport ?? {
              mode,
              matched,
              new: added,
              skipped: 0,
              replaced: books.length,
            })
          : (config.backupMergeReport ?? {
              mode,
              matched,
              new: added,
              skipped: 1,
              replaced: 0,
            });
      // The native shell rescans right after an import so restored pathless
      // books are matched to files. The mock runs the same rescan seam.
      scanAdds = [...backupScanAdds];
      const scan = rescan();
      return { report, scan, scanError: null };
    },
    openBookExternally: async () => {
      throw {
        code: "unsupported",
        message: "Opening a book in another app needs the Android build.",
      };
    },
    logDiagnostic: async (level, event, message) => {
      appendMockLog(level, event, message);
    },
    diagnosticsSummary: async () => summarizeMockLog(diagnosticEntries),
    diagnosticsText: async () => mockDiagnosticsText(diagnosticEntries),
    clearDiagnostics: async () => {
      diagnosticEntries.length = 0;
      writeStored(MOCK_DIAGNOSTICS_KEY, diagnosticEntries);
    },
    sendDiagnostics: async () => {
      const size = config.diagnosticsBytes ?? 2048;
      const share =
        "diagnosticsShare" in config ? (config.diagnosticsShare ?? null) : null;
      return shareOrSaveDiagnostics(
        "pocketlibrary-diagnostics.zip",
        size,
        async () => {
          if (share) {
            appendMockLog(
              "info",
              "diagnostics.export",
              `shared pocketlibrary-diagnostics.zip (${share.bytes} bytes)`,
            );
          }
          return share;
        },
        async () => {
          if ("diagnosticsSave" in config) {
            return config.diagnosticsSave ?? null;
          }
          appendMockLog(
            "info",
            "diagnostics.export",
            `saved pocketlibrary-diagnostics.zip (${size} bytes)`,
          );
          return {
            fileName: "pocketlibrary-diagnostics.zip",
            bytes: size,
          };
        },
      );
    },
    checkForUpdate: async () => {
      updateConfig.checks = (updateConfig.checks ?? 0) + 1;
      if (updateScenario === "checkError") {
        throw (
          updateConfig.checkError ?? {
            code: "network",
            message:
              "Couldn't reach the update server. Check your connection and try again.",
          }
        );
      }
      if (updateScenario === "upToDate") {
        return {
          currentVersion: updateCurrentVersion,
          available: false,
          latestVersion: updateCurrentVersion,
          notes: null,
          pubDate: null,
          size: null,
          sha256: null,
        };
      }
      return {
        currentVersion: updateCurrentVersion,
        available: true,
        latestVersion: updateLatestVersion,
        notes:
          updateConfig.notes ??
          "Fixes shelf placement, speeds up imports and tidies the reader.",
        pubDate: updateConfig.pubDate ?? "2026-11-25T10:00:00Z",
        size: updateSize,
        sha256: updateSha256,
      };
    },
    downloadUpdate: async (onEvent) => {
      if (updateScenario === "upToDate" || updateScenario === "checkError") {
        throw { code: "noUpdate", message: "Check for updates first." };
      }
      const contentLength = updateSize;
      onEvent({
        event: "started",
        data: { contentLength, total: updateSize },
      });
      const chunks = 5;
      const chunkLength = Math.ceil(updateSize / chunks);
      let downloaded = 0;
      for (let step = 0; step < chunks; step += 1) {
        await new Promise((resolve) =>
          window.setTimeout(resolve, updateStepMs),
        );
        downloaded = Math.min(updateSize, downloaded + chunkLength);
        onEvent({
          event: "progress",
          data: { chunkLength, downloaded, contentLength },
        });
        if (updateDownloadFailuresLeft > 0 && step === 1) {
          updateDownloadFailuresLeft -= 1;
          throw (
            updateConfig.downloadError ?? {
              code: "network",
              message:
                "The download stopped before it finished. Check your connection and try again.",
            }
          );
        }
      }
      updateDownloaded = true;
      onEvent({ event: "finished", data: { bytes: updateSize } });
      return {
        version: updateLatestVersion,
        bytes: updateSize,
        sha256: updateSha256,
      };
    },
    installUpdate: async () => {
      if (!updateDownloaded) {
        throw { code: "noDownload", message: "Download the update first." };
      }
      if (updatePermissionPending) {
        updatePermissionPending = false;
        throw {
          code: "installPermission",
          message:
            "Allow PocketLibrary to install unknown apps, then try again.",
        };
      }
      return { started: true };
    },
    spineGenerate: async (bookId) => {
      noteSpineGenerate();
      const artifact = await produceSpineArtifact(bookId);
      clearQueueFailure(bookId);
      emitQueue();
      return artifact;
    },
    spineArtifact: async (bookId) => {
      const artifact = spineArtifacts.get(bookId);
      return artifact ? { ...artifact } : null;
    },
    spineCachedStrips: async () => {
      noteSpineCachedStrips();
      // Match the shell: only shelf-eligible strips cross the wire. Fallback
      // artifacts stay visible through diagnostics but are not "ready" art.
      return [...spineArtifacts.values()]
        .filter((artifact) => artifact.verdict !== "fallback")
        .map(
          (artifact): SpineCachedStrip => ({
            bookId: artifact.bookId,
            verdict: artifact.verdict,
            spineDataUrl: artifact.spineDataUrl,
          }),
        );
    },
    spineStatus: async () => {
      noteSpineStatus();
      return spineStatusValue();
    },
    spineDiagnostics: async (): Promise<SpineDiagnostics> => {
      const rows = books.map((book) => {
        const artifact = spineArtifacts.get(book.id);
        const shelfStripPresent =
          artifact !== undefined && artifact.verdict !== "fallback";
        const spineStyle = normaliseSpineStyle(
          spineStyles.get(book.id) ?? book.spineStyle ?? "art",
        );
        const paintsArt = shelfStripPresent && spineStyle === "art";
        const failure = queue.attention.find(
          (candidate) => candidate.bookId === book.id,
        );
        return {
          bookId: book.id,
          title: book.title,
          coverPresent: !(spineConfig.missingCoverIds ?? []).includes(book.id),
          artifactPresent: artifact !== undefined,
          shelfStripPresent,
          spineStyle,
          paintsArt,
          verdict: artifact?.verdict ?? null,
          shelfReason:
            artifact && !shelfStripPresent
              ? "quality gate returned fallback"
              : null,
          lastError: failure
            ? `${failure.code}: ${failure.error}`
            : null,
        };
      });
      return {
        status: spineStatusValue(),
        queue: queueSnapshot(),
        shelfReady: rows.filter((row) => row.shelfStripPresent).length,
        paintable: rows.filter((row) => row.paintsArt).length,
        artifactsPresent: rows.filter((row) => row.artifactPresent).length,
        books: rows,
      };
    },
    spineEnqueue: async (bookIds) => {
      queuedCalls.push(...bookIds);
      enqueueSpineIds(bookIds);
    },
    spineRetry: async (bookIds) => {
      queuedCalls.push(...bookIds);
      retrySpineIds(bookIds);
    },
    spineQueue: async () => queueSnapshot(),
    spinePause: async (paused) => {
      setQueuePaused(paused);
    },
    spineSetStyle: async (bookId, style) => {
      const next = normaliseSpineStyle(style);
      spineStyles.set(bookId, next);
      writeStored(
        MOCK_SPINE_STYLES_KEY,
        Object.fromEntries(spineStyles),
      );
      const book = books.find((candidate) => candidate.id === bookId);
      if (book) {
        book.spineStyle = next;
        books = [...books];
      }
      exposeMockSpine();
    },
    getBookLean: async (bookId) => latestLean(bookId),
    setBookLean: async (bookId, leanDeg) => {
      if (!Number.isFinite(leanDeg) || Math.abs(leanDeg) > 10) {
        throw {
          code: "invalid_lean",
          message: "A book can lean at most 10 degrees from upright.",
        };
      }
      if (!books.some((candidate) => candidate.id === bookId)) {
        throw {
          code: "book_not_found",
          message: "That book could not be found.",
        };
      }
      if (leanDeg === 0) bookLeans.delete(bookId);
      else bookLeans.set(bookId, leanDeg);
      writeStored(MOCK_BOOK_LEANS_KEY, Object.fromEntries(bookLeans));
      const book = books.find((candidate) => candidate.id === bookId);
      if (book) {
        book.leanDeg = leanDeg === 0 ? 0 : leanDeg;
        books = [...books];
      }
      exposeMockSpine();
    },
    getBookFootOffset: async (bookId) => latestFootOffset(bookId),
    setBookFootOffset: async (bookId, footOffset) => {
      if (!Number.isFinite(footOffset) || Math.abs(footOffset) > 600) {
        throw {
          code: "invalid_foot_offset",
          message: "A book's foot can slide at most 600 pixels from its slot.",
        };
      }
      if (!books.some((candidate) => candidate.id === bookId)) {
        throw {
          code: "book_not_found",
          message: "That book could not be found.",
        };
      }
      if (footOffset === 0) bookFootOffsets.delete(bookId);
      else bookFootOffsets.set(bookId, footOffset);
      writeStored(
        MOCK_FOOT_OFFSETS_KEY,
        Object.fromEntries(bookFootOffsets),
      );
      const book = books.find((candidate) => candidate.id === bookId);
      if (book) {
        book.footOffset = footOffset === 0 ? 0 : footOffset;
        books = [...books];
      }
      exposeMockSpine();
    },
    onSpineProgress: async (handler) => {
      progressListeners.add(handler);
      return () => progressListeners.delete(handler);
    },
    onSpineQueue: async (handler) => {
      queueListeners.add(handler);
      return () => queueListeners.delete(handler);
    },
    // Live source discovery: the mock answers from one static snapshot, so the
    // Settings section renders without touching the network.
    sourceStatus: async () => MOCK_SOURCE_STATUS,
    refreshSources: async () => MOCK_SOURCE_STATUS,
  };

  // Seeded rows behave like real queued rows: the deterministic phase walk
  // moves them without the UI having to start them first.
  for (const download of downloads) {
    if (download.state === "queued") scheduleMockDownload(download.id);
  }

  return traced(base, (method, error) => {
    appendMockLog("error", "command_failed", `${method}: ${errorText(error)}`);
  });
}
