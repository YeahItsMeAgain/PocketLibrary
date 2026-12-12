/**
 * The Tauri adapter: every platform method forwards to an `invoke` command.
 */
import { Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import {
  ALIGN_PROGRESS_EVENT,
  ALIGN_QUEUE_EVENT,
} from "../alignSpec";
import {
  SPINE_PROGRESS_EVENT,
  SPINE_QUEUE_EVENT,
} from "../spineSpec";
import {
  asArrayBuffer,
  errorText,
  shareOrSaveDiagnostics,
  traced,
  type SavedDiagnostics,
  type SharedDiagnostics,
} from "./shared";
import type {
  AlignProgress,
  AlignStatus,
  AlignmentArtifact,
  Annotation,
  AppInfo,
  AudioPreview,
  BackupExport,
  BackupImport,
  BackupSelection,
  Book,
  BookDetail,
  Bookmark,
  CoverChoices,
  CoverLookupOutcome,
  DefineOutcome,
  DeviceCoverPreview,
  DiagnosticsSummary,
  Download,
  DownloadedUpdate,
  EnrichmentOutcome,
  EnrichmentSettings,
  Invoke,
  Label,
  LabelUsage,
  LibraryStatus,
  Narration,
  NarrationCandidate,
  PackStatus,
  PairNarrationOutcome,
  TextCandidate,
  PlaybackState,
  Platform,
  SourceStatus,
  ReadingState,
  ReadingStatus,
  ResultCover,
  Room,
  ScanReport,
  SearchPage,
  Shelf,
  ShelfObject,
  ShelfStack,
  StackBand,
  SpineArtifact,
  SpineCachedStrip,
  SpineDiagnostics,
  SpineProgress,
  SpineQueueState,
  SpineStatus,
  UpdateCheck,
  UpdateDownloadEvent,
  UpdateInstallResult,
} from "./types";

/** Base64 for a byte string, chunked so a full-size photo cannot blow the call stack. */
function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk));
  }
  return btoa(binary);
}

/**
 * Build the Tauri adapter around an invoke function.
 *
 * Injecting the function lets tests drive the real adapter without a device.
 */
export function createTauriPlatform(call: Invoke): Platform {
  const base: Platform = {
    appInfo: () => call<AppInfo>("app_info"),
    searchLibgen: (query) => call<SearchPage>("search_libgen", { query }),
    searchCatalog: (query) => call<SearchPage>("search_catalog", { query }),
    audioPreview: (result, seconds) =>
      call<AudioPreview>("audio_preview", { result, seconds }),
    cancelAudioPreview: (key) => call<void>("cancel_audio_preview", { key }),
    sourceStatus: () => call<SourceStatus>("source_status"),
    refreshSources: () => call<SourceStatus>("refresh_sources"),
    resultCover: (md5, coverUrl, size = "thumb") =>
      call<ResultCover>("result_cover", { md5, coverUrl, size }),
    enqueueDownload: (request) =>
      call<Download>("enqueue_download", { request }),
    listDownloads: () => call<Download[]>("list_downloads"),
    cancelDownload: (id) => call<void>("cancel_download", { id }),
    retryDownload: (id) => call<Download>("retry_download", { id }),
    downloadServiceStart: (downloadId, title, totalBytes) =>
      call<void>("start_download", { downloadId, title, totalBytes }),
    downloadServiceProgress: (bytes, totalBytes) =>
      call<void>("update_progress", { bytes, totalBytes }),
    downloadServiceFinish: (message) =>
      call<void>("finish_download", { message }),
    downloadServiceStop: () => call<void>("stop_download"),
    listBooks: () => call<Book[]>("list_books"),
    listShelves: () => call<Shelf[]>("list_shelves"),
    getBookDetail: (id) => call<BookDetail>("get_book_detail", { id }),
    narration: (bookId) =>
      call<Narration | null>("narration", { bookId }),
    narrationCandidates: (bookId) =>
      call<NarrationCandidate[]>("narration_candidates", { bookId }),
    textCandidates: (narrationBookId) =>
      call<TextCandidate[]>("text_candidates", { narrationBookId }),
    pairNarration: (bookId, narrationBookId, confirm = false) =>
      call<PairNarrationOutcome>("pair_narration", {
        bookId,
        narrationBookId,
        confirm,
      }),
    unpairNarration: (bookId) =>
      call<number>("unpair_narration", { bookId }),
    relinkNarration: (bookId) =>
      call<ScanReport>("relink_narration", { bookId }),
    playbackPlay: (bookId, positionMs) =>
      call<PlaybackState>("playback_play", { bookId, positionMs }),
    playbackPause: () => call<PlaybackState>("playback_pause"),
    playbackStop: () => call<PlaybackState>("playback_stop"),
    playbackSeek: (positionMs) =>
      call<PlaybackState>("playback_seek", { positionMs }),
    playbackSetSpeed: (speed) =>
      call<PlaybackState>("playback_set_speed", { speed }),
    playbackSetSleepTimer: (minutes) =>
      call<PlaybackState>("playback_set_sleep_timer", { minutes }),
    playbackState: () => call<PlaybackState>("playback_state"),
    playbackPosition: () => call<PlaybackState>("playback_position"),
    playbackKeepScreenOn: (on) =>
      call<void>("playback_keep_screen_on", { on }),
    onPlayback: (handler) =>
      listen<PlaybackState>("playback://state", (event) =>
        handler(event.payload),
      ),
    alignStatus: () => call<AlignStatus>("align_status"),
    alignPause: (paused) => call<void>("align_pause", { paused }),
    alignStop: () => call<void>("align_stop"),
    alignBook: (bookId) => call<void>("align_book", { bookId }),
    alignArtifact: (bookId) =>
      call<AlignmentArtifact | null>("align_artifact", { bookId }),
    onAlignQueue: (handler) =>
      listen<AlignStatus>(ALIGN_QUEUE_EVENT, (event) =>
        handler(event.payload),
      ),
    onAlignProgress: (handler) =>
      listen<AlignProgress>(ALIGN_PROGRESS_EVENT, (event) =>
        handler(event.payload),
      ),
    editBook: (bookId, changes) =>
      call<BookDetail>("edit_book", { bookId, changes }),
    enrichmentSettings: () =>
      call<EnrichmentSettings>("enrichment_settings"),
    setEnrichmentMode: (mode) =>
      call<EnrichmentSettings>("set_enrichment_mode", { mode }),
    lookupEnrichment: (bookId, force = false) =>
      call<EnrichmentOutcome>("lookup_enrichment", { bookId, force }),
    defineWord: (word) => call<DefineOutcome>("define_word", { word }),
    acceptEnrichmentCandidate: (bookId, key) =>
      call<EnrichmentOutcome>("accept_enrichment_candidate", { bookId, key }),
    cancelEnrichment: (bookId) =>
      call<void>("cancel_enrichment", { bookId }),
    editBlurb: (bookId, text) =>
      call<void>("edit_blurb", { bookId, text }),
    revertEnrichment: (bookId) =>
      call<void>("revert_enrichment", { bookId }),
    enrichmentTargets: (limit) =>
      call<Book[]>("enrichment_targets", { limit }),
    coverChoices: (bookId) =>
      call<CoverChoices>("cover_choices", { bookId }),
    lookupCoverCandidates: (bookId) =>
      call<CoverLookupOutcome>("lookup_cover_candidates", { bookId }),
    applyCoverChoice: (bookId, choice, acknowledged = false) =>
      call<void>("apply_cover_choice", { bookId, choice, acknowledged }),
    chooseDeviceCover: (bookId) =>
      call<DeviceCoverPreview | null>("choose_device_cover", { bookId }),
    applyDeviceCover: (bookId, token, acknowledged = false) =>
      call<void>("apply_device_cover", { bookId, token, acknowledged }),
    resetCover: (bookId) => call<void>("reset_cover", { bookId }),
    libraryStatus: () => call<LibraryStatus>("library_status"),
    chooseLibraryFolder: () =>
      call<LibraryStatus>("choose_library_folder"),
    rescanLibrary: () => call<ScanReport>("rescan_library"),
    tidyLibraryQuietly: () => call<void>("tidy_library_quietly"),
    createShelf: (widthPx) => call<Shelf>("create_shelf", { widthPx }),
    createShelfAt: (widthPx, ordinal) =>
      call<Shelf>("create_shelf_at", { widthPx, ordinal }),
    setShelfWidth: (shelfId, widthPx) =>
      call<number>("set_shelf_width", { shelfId, widthPx }),
    deleteShelf: (shelfId) => call<void>("delete_shelf", { shelfId }),
    shelfRoom: (shelfId) => call<Room>("shelf_room", { shelfId }),
    listShelfObjects: () => call<ShelfObject[]>("list_shelf_objects"),
    placeShelfObject: (
      shelfId,
      kind,
      depth,
      anchorBookId,
      x = 0,
      afterBookId = null,
      style,
    ) =>
      call<ShelfObject>("place_shelf_object", {
        shelfId,
        kind,
        depth,
        bookId: anchorBookId,
        x,
        afterBookId,
        printVariant: style?.printVariant ?? null,
        finish: style?.finish ?? null,
        mat: style?.mat ?? null,
        // INTEGER columns on the core side: a fractional pan/crop from a
        // drag would fail command deserialization before the core ever
        // saw it, so the wire rounds here as the last seam.
        cropZoom:
          style?.cropZoom == null ? null : Math.round(style.cropZoom),
        panX: style?.panX == null ? null : Math.round(style.panX),
        panY: style?.panY == null ? null : Math.round(style.panY),
        imageDataUrl: style?.imageDataUrl ?? null,
      }),
    updateShelfObjectPicture: (objectId, style) =>
      call<ShelfObject>("update_shelf_object_picture", {
        objectId,
        finish: style.finish ?? null,
        mat: style.mat ?? null,
        cropZoom: style.cropZoom == null ? null : Math.round(style.cropZoom),
        panX: style.panX == null ? null : Math.round(style.panX),
        panY: style.panY == null ? null : Math.round(style.panY),
        imageDataUrl: style.imageDataUrl ?? null,
      }),
    resizeShelfObject: (objectId, scalePct) =>
      call<ShelfObject>("resize_shelf_object", {
        objectId,
        scalePct: Math.round(scalePct),
      }),
    decodePictureImage: (bytes, maxEdge = 640) =>
      call<string | null>("decode_picture_image", {
        dataBase64: bytesToBase64(bytes),
        maxEdge,
      }),
    moveShelfObject: (objectId, depth, anchorBookId, x, afterBookId = null, shelfId = null) =>
      call<ShelfObject>("move_shelf_object", {
        objectId,
        depth,
        bookId: anchorBookId,
        x,
        afterBookId,
        shelfId,
      }),
    removeShelfObject: (objectId) =>
      call<void>("remove_shelf_object", { objectId }),
    listStacks: () => call<ShelfStack[]>("list_stacks"),
    formStack: (bookIds) => call<ShelfStack>("form_stack", { bookIds }),
    addToStack: (bookId, stackId, position) =>
      call<ShelfStack>("add_to_stack", { bookId, stackId, position }),
    moveStackBand: (bookId, position) =>
      call<ShelfStack>("move_stack_band", { bookId, position }),
    poseStackBand: (bookId, yawDeg, dxPx, dzPx) =>
      call<StackBand>("pose_stack_band", { bookId, yawDeg, dxPx, dzPx }),
    liftStackBand: (bookId) => call<void>("lift_stack_band", { bookId }),
    getDownloadNaming: () => call<string>("get_download_naming"),
    setDownloadNaming: (pattern) =>
      call<string>("set_download_naming", { pattern }),
    moveBook: (bookId, shelfId, slotIndex) =>
      call<void>("move_book", { bookId, shelfId, slotIndex }),
    deleteBook: (bookId, deleteFile = true) =>
      call<void>("delete_book", { bookId, deleteFile }),
    listLabels: () => call<LabelUsage[]>("label_usage"),
    createLabel: (name, colour) =>
      call<Label>("create_label", { name, colour }),
    renameLabel: (labelId, name) =>
      call<Label>("rename_label", { labelId, name }),
    recolourLabel: (labelId, colour) =>
      call<Label>("recolour_label", { labelId, colour }),
    deleteLabel: (labelId) => call<void>("delete_label", { labelId }),
    attachLabel: (bookId, labelId) =>
      call<void>("attach_label", { bookId, labelId }),
    detachLabel: (bookId, labelId) =>
      call<void>("detach_label", { bookId, labelId }),
    readingState: (bookId) =>
      call<ReadingState>("reading_state", { bookId }),
    setReadingStatus: (bookId, status) =>
      call<void>("set_reading_status", { bookId, status }),
    readBook: async (bookId) => {
      const bytes = await call<ArrayBuffer>("read_book", { bookId });
      return asArrayBuffer(bytes as ArrayBuffer | number[]);
    },
    recordOpen: (bookId) => call<void>("record_open", { bookId }),
    recordProgress: (bookId, progress, locator) =>
      call<ReadingStatus>("record_progress", { bookId, progress, locator }),
    listBookmarks: (bookId) =>
      call<Bookmark[]>("list_bookmarks", { bookId }),
    addBookmark: (bookId, locator) =>
      call<Bookmark>("add_bookmark", { bookId, locator }),
    deleteBookmark: (bookId, bookmarkId) =>
      call<void>("delete_bookmark", { bookId, bookmarkId }),
    listAnnotations: (bookId) =>
      call<Annotation[]>("list_annotations", { bookId }),
    createAnnotation: (bookId, kind, colour, note, locator) =>
      call<Annotation>("create_annotation", {
        bookId,
        kind,
        colour,
        note,
        locator,
      }),
    updateAnnotation: (bookId, annotationId, patch) =>
      call<Annotation>("update_annotation", {
        bookId,
        annotationId,
        ...patch,
      }),
    deleteAnnotation: (bookId, annotationId) =>
      call<void>("delete_annotation", { bookId, annotationId }),
    exportBackup: () =>
      call<BackupExport | null>("export_backup"),
    previewBackup: () =>
      call<BackupSelection | null>("preview_backup"),
    importBackup: (token, mode) =>
      call<BackupImport>("import_backup", { token, mode }),
    openBookExternally: (bookId) =>
      call<void>("open_book_externally", { bookId }),
    logDiagnostic: (level, event, message) =>
      call<void>("log_diagnostic", { level, event, message }),
    diagnosticsSummary: () =>
      call<DiagnosticsSummary>("diagnostics_summary"),
    diagnosticsText: () => call<string>("diagnostics_text"),
    clearDiagnostics: () => call<void>("clear_diagnostics"),
    sendDiagnostics: () =>
      shareOrSaveDiagnostics(
        "pocketlibrary-diagnostics.zip",
        0,
        () => call<SharedDiagnostics | null>("share_diagnostics"),
        () => call<SavedDiagnostics | null>("save_diagnostics"),
      ),
    checkForUpdate: () => call<UpdateCheck>("updates_check"),
    downloadUpdate: async (onEvent) => {
      const channel = new Channel<UpdateDownloadEvent>();
      channel.onmessage = onEvent;
      return call<DownloadedUpdate>("updates_download", {
        onEvent: channel,
      });
    },
    installUpdate: () =>
      call<UpdateInstallResult>("updates_install"),
    spineGenerate: (bookId) =>
      call<SpineArtifact>("spine_generate", { bookId }),
    spineArtifact: (bookId) =>
      call<SpineArtifact | null>("spine_artifact", { bookId }),
    spineCachedStrips: () =>
      call<SpineCachedStrip[]>("spine_cached_strips"),
    spineStatus: () => call<SpineStatus>("spine_status"),
    spineDiagnostics: () =>
      call<SpineDiagnostics>("spine_diagnostics"),
    spineEnqueue: (bookIds) =>
      call<void>("spine_enqueue", { bookIds }),
    spineRetry: (bookIds) =>
      call<void>("spine_retry", { bookIds }),
    spineQueue: () => call<SpineQueueState>("spine_queue"),
    spinePause: (paused) => call<void>("spine_pause", { paused }),
    spineSetStyle: (bookId, style) =>
      call<void>("spine_set_style", { bookId, style }),
    getBookLean: (bookId) =>
      call<number>("get_book_lean", { bookId }),
    setBookLean: (bookId, leanDeg) =>
      call<void>("set_book_lean", { bookId, leanDeg }),
    getBookFootOffset: (bookId) =>
      call<number>("get_book_foot_offset", { bookId }),
    setBookFootOffset: (bookId, footOffset) =>
      call<void>("set_book_foot_offset", { bookId, footOffset }),
    onSpineQueue: (handler) =>
      listen<SpineQueueState>(SPINE_QUEUE_EVENT, (event) =>
        handler(event.payload),
      ),
    onSpineProgress: (handler) =>
      listen<SpineProgress>(SPINE_PROGRESS_EVENT, (event) =>
        handler(event.payload),
      ),
    packStatus: () => call<PackStatus[]>("pack_status"),
    packDownload: (bundleId, allowMetered) =>
      call<PackStatus>("pack_download", { bundleId, allowMetered }),
    packPause: (bundleId) =>
      call<PackStatus>("pack_pause", { bundleId }),
    packCancel: (bundleId) =>
      call<PackStatus>("pack_cancel", { bundleId }),
  };
  return traced(base, (method, error) => {
    void call("log_diagnostic", {
      level: "error",
      event: "command_failed",
      message: `${method}: ${errorText(error)}`,
    }).catch(() => {});
  });
}
