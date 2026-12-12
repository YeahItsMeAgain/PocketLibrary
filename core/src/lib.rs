//! PocketLibrary core: the SQLite catalog behind the command API.
//!
//! This crate deliberately has no Tauri dependency so it can be built and
//! tested on a headless host.

pub mod acquisition;
pub mod align;
pub mod align_anchor;
pub mod align_cache;
pub mod align_queue;
pub mod align_text;
mod api;
mod audio_chapters;
mod backup;
mod backup_objects;
mod backup_shelves;
mod backup_stacks;
mod cover;
pub mod diagnostics;
pub mod dictionary;
mod download;
mod enrichment;
mod error;
mod identity;
pub mod library_layout;
mod metadata;
mod migrations;
mod models;
mod service;
pub mod shelf_room;
mod source;
pub mod spine_cache;
pub mod spine_queue;
pub mod spine_strip;
pub mod spine_width;
pub mod stack_pose;
pub mod updates;

pub use acquisition::{
    ArchiveProvider, AudioPart, AudioPreview, CoverCache, CoverSize, IpaudioProvider,
    LibgenProvider, LibgenResult, MediaFilter, MediaKind, MirrorHealth, MirrorLink, MotwProvider,
    PAGE_SIZE, ResultCover, SearchPage, SearchQuery, SourceDomainView, SourceGroup, SourceReport,
    SourceReportState, SourceState, SourceStatus, TorrentProvider,
    torrent::{parse_infohash, parse_torrent},
};
pub use api::Api;
pub use audio_chapters::Timeline;
pub use backup::{
    BACKUP_EXTENSION, BACKUP_FORMAT_VERSION, BackupPreview, BackupReport, ImportMode,
};
pub use dictionary::{
    DefineMissReason, DefineOutcome, DefineSense, DefineSource, Dictionary, DictionaryError,
    DictionaryResult, define_word, normalise_word,
};
pub use download::{
    COPY_CHUNK, DownloadManager, DownloadSink, TorrentEngine, TorrentFailure, TorrentPhase,
    TorrentPlan, TorrentPreviewClip, TorrentPreviewFailure, TorrentPreviewPhase,
    TorrentPreviewProgress, TorrentPreviewTransfer, TorrentProgress, TorrentSource,
    TorrentTransfer, copy_in_chunks, proposed_filename, unique_filename,
};
pub use enrichment::{
    BATCH_LIMIT, EnrichmentService, LookupRequest, MetadataProvider, OpenLibraryProvider,
    ProviderCandidate, ProviderError, ProviderErrorKind, ProviderResult, ProviderSupplement,
    SOURCE_INTERNET_ARCHIVE, SOURCE_LABEL, SOURCE_OPEN_LIBRARY, SOURCE_URL, find_isbn,
    normalise_isbn, normalise_title,
};
pub use error::{ApiError, ApiResult, Error, Result};
pub use identity::{
    QUICK_SPAN, content_hash, quick_key, quick_key_from_parts, set_content_hash, set_quick_key,
};
pub use library_layout::{TidyFailure, TidyProgress, TidyReport};
pub use models::{
    Annotation, AnnotationKind, AppInfo, Book, BookDetail, BookEdit, BookEnrichmentState,
    BookFormat, Bookmark, CoverChoices, CoverLookupOutcome, CoverOption, CoverSource,
    DeviceCoverPreview, Download, DownloadPhase, DownloadRequest, DownloadState,
    EnrichmentAttribution, EnrichmentCandidate, EnrichmentMode, EnrichmentOutcome,
    EnrichmentSettings, Label, LabelUsage, Landing, LibraryState, LibraryStatus,
    MAX_BOOK_LEAN_DEGREES, MAX_BOOK_TITLE_LENGTH, MAX_FOOT_OFFSET_PX, Narration,
    NarrationCandidate, NarrationChapter, NarrationFile, NarrationIssue, NarrationIssueReason,
    NarrationShape, OBJECT_SCALE_DEFAULT_PCT, OBJECT_SCALE_MAX_PCT, OBJECT_SCALE_MIN_PCT,
    PairNarrationOutcome, Placement, ReadingState, ReadingStatus, Room, ScanIssue, ScanIssueReason,
    ScanReport, Shelf, ShelfObject, ShelfObjectDepth, ShelfObjectKind, ShelfObjectSize,
    ShelfObjectStyle, ShelfPhotoFinish, ShelfPrintVariant, ShelfStack, SpineStyle, StackBand,
    TextCandidate, object_scaled_size_px, object_size_px,
};
pub use service::DEFAULT_DOWNLOAD_NAMING;
pub use source::{FileSource, QuickBytes, SourceEntry, SourceKind};

/// The schema version this build knows how to create and read.
pub const SCHEMA_VERSION: i64 = 23;

/// User-facing application name.
pub const APP_NAME: &str = "PocketLibrary";
