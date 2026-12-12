//! Typed errors for the core catalog.

use serde::Serialize;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong in the catalog service.
#[derive(Debug, Error)]
pub enum Error {
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("file system error: {0}")]
    Io(#[from] std::io::Error),

    #[error("database schema version {found} is newer than this app supports ({supported})")]
    UnsupportedSchema { found: i64, supported: i64 },

    #[error("the backup archive is corrupt: {message}")]
    ArchiveCorrupt { message: String },

    #[error("backup format version {found} is not supported (this app supports {supported})")]
    ArchiveUnsupportedVersion { found: i64, supported: i64 },

    #[error("this file is not a PocketLibrary backup")]
    ArchiveWrongSchema,

    #[error("library folder is unavailable: {message}")]
    SourceUnavailable { message: String },

    #[error("catalog service lock was poisoned")]
    LockPoisoned,

    #[error("book {id} does not exist")]
    BookNotFound { id: i64 },

    #[error("a shelf width must be greater than zero")]
    InvalidShelfWidth,

    #[error("a download naming pattern cannot be empty")]
    InvalidDownloadNaming,

    #[error("book {book_id} cannot move to shelf {shelf_id} slot {slot_index}")]
    InvalidTarget {
        book_id: i64,
        shelf_id: i64,
        slot_index: i64,
    },

    #[error("shelf {id} does not exist")]
    ShelfNotFound { id: i64 },

    #[error("shelf position {ordinal} does not exist")]
    InvalidShelfOrdinal { ordinal: i64 },

    #[error("shelf {id} is out of room: {needs_px} px is needed and {free_px} px is free")]
    ShelfFull {
        id: i64,
        needs_px: i64,
        free_px: i64,
    },

    /// Placing over an occupied anchored depth would bump its occupant onto
    /// a board with no room for it. Same `shelf_full` code as [`Error::ShelfFull`],
    /// but the message names the bumped occupant and ITS width — the numbers
    /// are the occupant's, never the incoming object's.
    #[error(
        "shelf {id} has no room to take the bumped {kind}: {needs_px} px is needed and {free_px} px is free"
    )]
    ObjectBumpFull {
        id: i64,
        kind: String,
        needs_px: i64,
        free_px: i64,
    },

    #[error("shelf {id} holds {used_px} px of books, which does not fit {requested_px} px")]
    ShelfTooNarrow {
        id: i64,
        used_px: i64,
        requested_px: i64,
    },

    #[error("the last shelf cannot be deleted")]
    LastShelf,

    #[error("shelf {id} is not empty: {books} books, {stacks} stacks and {objects} objects remain")]
    ShelfNotEmpty {
        id: i64,
        books: i64,
        stacks: i64,
        objects: i64,
    },

    #[error("book {book_id} is not on shelf {shelf_id}, so no object can stand against it")]
    ObjectAnchor { book_id: i64, shelf_id: i64 },

    #[error("a {kind} stands against book {book_id} on this shelf")]
    AnchoredObject { book_id: i64, kind: String },

    #[error("shelf object {id} does not exist")]
    ShelfObjectNotFound { id: i64 },

    #[error("a framed picture needs a bounded picture, crop and frame")]
    InvalidObjectPicture,

    #[error("an object scale must be between 40% and 200% of its catalogue size")]
    InvalidObjectScale,

    #[error("a {kind} on the board would overlap {other} by {overlap_px} px")]
    ObjectOverlap {
        kind: String,
        other: String,
        overlap_px: i64,
    },

    #[error(
        "a {kind} on top would overlap the {other} by {overlap_px} px; set it beside it along the pile"
    )]
    ObjectTopOverlap {
        kind: String,
        other: String,
        overlap_px: i64,
    },

    #[error("a {kind} on top needs {needs_px} px and {free_px} px is free on the pile top")]
    ObjectTopFull {
        kind: String,
        needs_px: i64,
        free_px: i64,
    },

    #[error("a stack needs at least two books lying flat")]
    StackTooShort,

    #[error("book {book_id} is already in a stack; lift it out before forming another")]
    AlreadyStacked { book_id: i64 },

    #[error("a stack must be formed from books on one shelf")]
    StackNeedsOneShelf,

    #[error("stack {id} does not exist")]
    StackNotFound { id: i64 },

    #[error("a band pose is outside the camera's range")]
    InvalidBandPose,

    #[error("a stack paints {height_px} px, taller than the shelf head's {max_px} px")]
    StackTooTall { height_px: i64, max_px: i64 },

    #[error("label {id} does not exist")]
    LabelNotFound { id: i64 },

    #[error("label name {name:?} is already used")]
    LabelExists { name: String },

    #[error("a label needs a non-empty name")]
    InvalidLabelName,

    #[error("label colour {colour:?} is not in the fixed palette")]
    InvalidLabelColour { colour: String },

    #[error("a book needs a title of 500 characters or fewer")]
    InvalidBookTitle,

    #[error("a page count must be greater than zero")]
    InvalidPageCount,

    #[error("a lean of {lean_deg} degrees is outside ±{max}")]
    InvalidLean { lean_deg: f64, max: f64 },

    #[error("a foot offset of {foot_offset} px is outside ±{max}")]
    InvalidFootOffset { foot_offset: f64, max: f64 },

    #[error("a reader locator cannot be empty")]
    InvalidReaderLocator,

    #[error("bookmark {id} does not exist")]
    BookmarkNotFound { id: i64 },

    #[error("annotation {id} does not exist")]
    AnnotationNotFound { id: i64 },

    #[error("annotation kind {kind:?} is not a highlight or note")]
    InvalidAnnotationKind { kind: String },

    #[error("a search needs at least one term")]
    EmptySearch,

    #[error("the network is unavailable")]
    Offline,

    #[error("no Libgen mirror answered after {attempts} attempts")]
    AllMirrorsFailed { attempts: usize },

    #[error("Libgen mirror {mirror} returned an unrecognised page")]
    MirrorFormatChanged { mirror: String },

    #[error("Memory of the World answered HTTP {status}")]
    MotwHttp { status: u16 },

    #[error("Memory of the World did not answer: {message}")]
    MotwUnavailable { message: String },

    #[error("Memory of the World returned data this app cannot read: {message}")]
    MotwFormatChanged { message: String },

    #[error("the download mirror failed: {message}")]
    DownloadMirrorFailed { message: String },

    #[error("the audiobook source did not answer: {message}")]
    AudioSourceUnavailable { message: String },

    #[error("part {part} of the narration could not be fetched: {message}")]
    AudioPartUnavailable { part: usize, message: String },

    #[error("that is not a BitTorrent info hash or magnet link: {message}")]
    TorrentInvalidHash { message: String },

    #[error("the torrent metadata could not be read: {message}")]
    TorrentFormatChanged { message: String },

    #[error("the .torrent could not be fetched: {message}")]
    TorrentUnavailable { message: String },

    #[error("this build has no BitTorrent engine: {message}")]
    TorrentEngineUnavailable { message: String },

    #[error("a torrent download never uploads")]
    TorrentUploadDisabled,

    #[error("the download key expired")]
    DownloadExpiredKey,

    #[error("the downloaded file was truncated")]
    DownloadTruncated,

    #[error("the downloaded file is not a valid {format}")]
    DownloadWrongMagic { format: String },

    #[error("the downloaded file could not be written: {message}")]
    DownloadDisk { message: String },

    #[error("a library file could not be moved: {message}")]
    LibraryFile { message: String },

    #[error("this file is already in the library")]
    DownloadDuplicate { book_id: i64 },

    #[error("download {id} does not exist")]
    DownloadNotFound { id: i64 },

    #[error("the downloaded file could not be read as a book")]
    DownloadInvalidBook,

    #[error("online details are unavailable: {message}")]
    EnrichmentUnavailable { code: String, message: String },

    #[error("that enrichment candidate is no longer available")]
    EnrichmentCandidateExpired,

    #[error("that cover can no longer be used")]
    CoverTokenInvalid,

    #[error("the cover could not be written")]
    CoverWriteFailed,

    #[error("the image could not be used: {message}")]
    CoverRejected { message: String },

    #[error("{message}")]
    CoverNeedsAcknowledgement { message: String },

    #[error("book {book_id} already has a narration")]
    NarrationPresent { book_id: i64 },

    #[error("book {book_id} has no narration")]
    NarrationMissing { book_id: i64 },

    #[error("book {book_id} cannot be paired with book {other_id}")]
    InvalidPairing { book_id: i64, other_id: i64 },
}

impl Error {
    /// Stable, machine-readable code for the command API wire contract.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Database(_) => "database",
            Self::Io(_) => "io",
            Self::UnsupportedSchema { .. } => "unsupported_schema",
            Self::ArchiveCorrupt { .. } => "archive_corrupt",
            Self::ArchiveUnsupportedVersion { .. } => "archive_unsupported_version",
            Self::ArchiveWrongSchema => "archive_wrong_schema",
            Self::SourceUnavailable { .. } => "library_unavailable",
            Self::LockPoisoned => "lock",
            Self::BookNotFound { .. } => "book_not_found",
            Self::InvalidShelfWidth => "invalid_shelf_width",
            Self::InvalidDownloadNaming => "invalid_download_naming",
            Self::InvalidTarget { .. } => "invalid_target",
            Self::ShelfNotFound { .. } => "shelf_not_found",
            Self::InvalidShelfOrdinal { .. } => "invalid_shelf_ordinal",
            Self::ShelfFull { .. } => "shelf_full",
            Self::ObjectBumpFull { .. } => "shelf_full",
            Self::ShelfTooNarrow { .. } => "shelf_too_narrow",
            Self::LastShelf => "last_shelf",
            Self::ShelfNotEmpty { .. } => "shelf_not_empty",
            Self::ObjectAnchor { .. } => "invalid_object_anchor",
            Self::AnchoredObject { .. } => "anchored_object",
            Self::ShelfObjectNotFound { .. } => "shelf_object_not_found",
            Self::InvalidObjectPicture => "invalid_object_picture",
            Self::InvalidObjectScale => "invalid_object_scale",
            Self::ObjectOverlap { .. } => "object_overlap",
            Self::ObjectTopOverlap { .. } => "object_top_overlap",
            Self::ObjectTopFull { .. } => "object_top_full",
            Self::StackTooShort => "stack_too_short",
            Self::AlreadyStacked { .. } => "already_stacked",
            Self::StackNeedsOneShelf => "stack_needs_one_shelf",
            Self::StackNotFound { .. } => "stack_not_found",
            Self::InvalidBandPose => "invalid_band_pose",
            Self::StackTooTall { .. } => "stack_too_tall",
            Self::LabelNotFound { .. } => "label_not_found",
            Self::LabelExists { .. } => "label_exists",
            Self::InvalidLabelName => "invalid_label_name",
            Self::InvalidLabelColour { .. } => "invalid_label_colour",
            Self::InvalidBookTitle => "invalid_title",
            Self::InvalidPageCount => "invalid_page_count",
            Self::InvalidLean { .. } => "invalid_lean",
            Self::InvalidFootOffset { .. } => "invalid_foot_offset",
            Self::InvalidReaderLocator => "invalid_reader_locator",
            Self::BookmarkNotFound { .. } => "bookmark_not_found",
            Self::AnnotationNotFound { .. } => "annotation_not_found",
            Self::InvalidAnnotationKind { .. } => "invalid_annotation_kind",
            Self::EmptySearch => "empty_search",
            Self::Offline => "offline",
            Self::AllMirrorsFailed { .. } => "all_mirrors_failed",
            Self::MirrorFormatChanged { .. } => "mirror_format_changed",
            Self::MotwHttp { .. } => "motw_http",
            Self::MotwUnavailable { .. } => "motw_unavailable",
            Self::MotwFormatChanged { .. } => "motw_format_changed",
            Self::DownloadMirrorFailed { .. } => "mirror_failed",
            Self::AudioSourceUnavailable { .. } => "audio_source_unavailable",
            Self::AudioPartUnavailable { .. } => "audio_part_unavailable",
            Self::TorrentInvalidHash { .. } => "torrent_invalid_hash",
            Self::TorrentFormatChanged { .. } => "torrent_format_changed",
            Self::TorrentUnavailable { .. } => "torrent_unavailable",
            Self::TorrentEngineUnavailable { .. } => "torrent_engine_unavailable",
            Self::TorrentUploadDisabled => "torrent_upload_disabled",
            Self::DownloadExpiredKey => "expired_key",
            Self::DownloadTruncated => "truncated_file",
            Self::DownloadWrongMagic { .. } => "wrong_magic",
            Self::DownloadDisk { .. } => "disk",
            Self::LibraryFile { .. } => "library_file",
            Self::DownloadDuplicate { .. } => "duplicate",
            Self::DownloadNotFound { .. } => "download_not_found",
            Self::DownloadInvalidBook => "invalid_book",
            Self::EnrichmentUnavailable { code, .. } => match code.as_str() {
                "offline" => "offline",
                "timeout" => "timeout",
                "rate_limited" => "rate_limited",
                "unauthorized" => "unauthorized",
                "forbidden" => "forbidden",
                "not_found" => "not_found",
                "malformed" => "source_error",
                "too_large" | "bad_content_type" => "bad_cover",
                _ => "source_error",
            },
            Self::EnrichmentCandidateExpired => "candidate_expired",
            Self::CoverTokenInvalid => "cover_token_invalid",
            Self::CoverWriteFailed => "cover_write_failed",
            Self::CoverRejected { .. } => "cover_rejected",
            Self::CoverNeedsAcknowledgement { .. } => "cover_needs_acknowledgement",
            Self::NarrationPresent { .. } => "narration_present",
            Self::NarrationMissing { .. } => "narration_missing",
            Self::InvalidPairing { .. } => "invalid_pairing",
        }
    }

    /// Stable user-facing text. Details (which may contain paths) stay in logs.
    fn user_message(&self) -> &str {
        match self {
            Self::Database(_) => "The library database could not be updated.",
            Self::Io(_) => "A file operation failed.",
            Self::UnsupportedSchema { .. } => {
                "This library was created by a newer version of PocketLibrary."
            }
            Self::ArchiveCorrupt { .. } => "That backup file is damaged and cannot be restored.",
            Self::ArchiveUnsupportedVersion { .. } => {
                "This backup was made by a different version of PocketLibrary."
            }
            Self::ArchiveWrongSchema => "That file is not a PocketLibrary backup.",
            Self::SourceUnavailable { .. } => {
                "The library folder is unavailable. Reconnect it and try again."
            }
            Self::LockPoisoned => "The library is busy. Please try again.",
            Self::BookNotFound { .. } => "That book could not be found.",
            Self::InvalidShelfWidth => "A shelf needs a width of at least one pixel.",
            Self::InvalidDownloadNaming => "Choose a pattern for downloaded file names.",
            Self::InvalidTarget { .. } => "That book cannot be placed there.",
            Self::ShelfNotFound { .. } => "That shelf could not be found.",
            Self::InvalidShelfOrdinal { .. } => "That shelf position does not exist.",
            Self::ShelfFull { .. } => "That shelf has no room left for this book.",
            Self::ObjectBumpFull { .. } => {
                "That shelf has no room left for the piece it would bump."
            }
            Self::ShelfTooNarrow { .. } => "That shelf is too narrow for the books already on it.",
            Self::LastShelf => "The last shelf cannot be deleted.",
            Self::ShelfNotEmpty { .. } => "That shelf is not empty.",
            Self::ObjectAnchor { .. } => "That book is not on the shelf the object is standing on.",
            Self::AnchoredObject { .. } => "A decoration stands against that book on this shelf.",
            Self::ShelfObjectNotFound { .. } => "That shelf object could not be found.",
            Self::InvalidObjectPicture => {
                "That picture can't be framed: choose a smaller photo or a gentler crop."
            }
            Self::InvalidObjectScale => {
                "A shelf piece can be sized from 40% to 200% of its catalogue size."
            }
            Self::ObjectOverlap { .. } => {
                "That spot is already taken on the board: stand it beside the piece or book it would overlap."
            }
            Self::ObjectTopOverlap { .. } => {
                "That spot on top is already taken: stand it beside the piece it would overlap along the pile."
            }
            Self::ObjectTopFull { .. } => "That pile top has no room left for this piece.",
            Self::StackTooShort => "A stack needs at least two books lying flat.",
            Self::AlreadyStacked { .. } => "That book is already in a stack.",
            Self::StackNeedsOneShelf => "A stack is made from books on one shelf.",
            Self::StackNotFound { .. } => "That stack could not be found.",
            Self::InvalidBandPose => "That band cannot be turned or shifted that far.",
            Self::StackTooTall { .. } => "That pile is taller than the shelf head.",
            Self::LabelNotFound { .. } => "That label could not be found.",
            Self::LabelExists { .. } => "A label with that name already exists.",
            Self::InvalidLabelName => "A label needs a name.",
            Self::InvalidLabelColour { .. } => "Choose one of the printed label colours.",
            Self::InvalidBookTitle => "A book needs a title of 500 characters or fewer.",
            Self::InvalidPageCount => "Page count must be greater than zero.",
            Self::InvalidLean { .. } => "A book can lean at most 10 degrees from upright.",
            Self::InvalidFootOffset { .. } => {
                "A book's foot can slide at most 600 pixels from its slot."
            }
            Self::InvalidReaderLocator => "The reading position could not be saved.",
            Self::BookmarkNotFound { .. } => "That bookmark could not be found.",
            Self::AnnotationNotFound { .. } => "That annotation could not be found.",
            Self::InvalidAnnotationKind { .. } => "That annotation could not be saved.",
            Self::EmptySearch => "Enter a title, author, ISBN or MD5 to search.",
            Self::Offline => {
                "No network connection. Libgen search needs a connection; your shelf is still available."
            }
            Self::AllMirrorsFailed { .. } => {
                "Every Libgen mirror refused or timed out. Try again in a moment."
            }
            Self::MirrorFormatChanged { .. } => {
                "A Libgen mirror answered, but its results could not be read."
            }
            Self::MotwHttp { .. } => {
                "Memory of the World refused the search. Try again in a moment."
            }
            Self::MotwUnavailable { .. } => {
                "Memory of the World did not answer. Libgen results are unaffected."
            }
            Self::MotwFormatChanged { .. } => {
                "Memory of the World answered, but its results could not be read."
            }
            Self::DownloadMirrorFailed { .. } => {
                "The download mirror refused or timed out. Try again."
            }
            Self::AudioSourceUnavailable { .. } => {
                "The audiobook catalogue did not answer. Try again in a moment."
            }
            Self::AudioPartUnavailable { .. } => {
                "A part of this narration could not be fetched. Retry; the parts already here are kept."
            }
            Self::TorrentInvalidHash { .. } => {
                "Paste a 40-character BitTorrent info hash or a magnet link."
            }
            Self::TorrentFormatChanged { .. } => {
                "That .torrent file could not be read. The hash may be incomplete."
            }
            Self::TorrentUnavailable { .. } => {
                "The .torrent for that hash could not be fetched. Try again in a moment."
            }
            Self::TorrentEngineUnavailable { .. } => {
                "This build cannot finish a torrent download yet. The .torrent was fetched and the download is staged; the BitTorrent engine is not included."
            }
            Self::TorrentUploadDisabled => "Torrent downloads never upload or seed.",
            Self::DownloadExpiredKey => "The download key expired. Try again to mint a fresh one.",
            Self::DownloadTruncated => {
                "The file arrived incomplete. Retry to resume where it stopped."
            }
            Self::DownloadWrongMagic { .. } => {
                "The mirror sent a file that is not the requested book."
            }
            Self::DownloadDisk { .. } => "The book could not be written to the library folder.",
            Self::LibraryFile { .. } => "A library file could not be moved.",
            Self::DownloadDuplicate { .. } => "That book is already in your library.",
            Self::DownloadNotFound { .. } => "That download could not be found.",
            Self::DownloadInvalidBook => "The downloaded file could not be read as a book.",
            Self::EnrichmentUnavailable { message, .. } => message,
            Self::EnrichmentCandidateExpired => {
                "That match is no longer available. Look the book up again."
            }
            Self::CoverTokenInvalid => "That cover choice has expired. Choose it again.",
            Self::CoverWriteFailed => "The cover could not be saved. The old cover is unchanged.",
            Self::CoverRejected { message } => message,
            Self::CoverNeedsAcknowledgement { .. } => {
                "Confirm that you want to use this low-resolution or landscape image."
            }
            Self::NarrationPresent { .. } => "That Book already has a narration. Unpair it first.",
            Self::NarrationMissing { .. } => "That Book has no narration to unpair.",
            Self::InvalidPairing { .. } => {
                "That narration cannot be paired with this Book. A PDF, a Book that is itself audio, or the same Book cannot take it."
            }
        }
    }
}

/// An error returned by the command API: a stable code plus a readable message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        let code = error.code();
        // Keep the detailed cause (SAF text, paths, SQL) in logs, never on the
        // wire. A room refusal is the one exception: its numbers are part of
        // the answer ("needs 34 px, 12 px free"), and "full" on its own is what
        // made the old behaviour feel arbitrary. Pixels are not private.
        eprintln!("pocketlibrary error ({code}): {error}");
        let message = match error {
            Error::ShelfFull {
                needs_px, free_px, ..
            } => format!(
                "That shelf has no room left: it needs {needs_px} px and has {free_px} px free."
            ),
            Error::ObjectBumpFull {
                kind,
                needs_px,
                free_px,
                ..
            } => format!(
                "Standing here would push the {kind} onto a full board: it needs {needs_px} px and has {free_px} px free."
            ),
            Error::ShelfTooNarrow {
                used_px,
                requested_px,
                ..
            } => format!(
                "That shelf already holds {used_px} px of books, more than the {requested_px} px asked for."
            ),
            Error::ShelfNotEmpty {
                books,
                stacks,
                objects,
                ..
            } => {
                let mut parts = Vec::new();
                if books > 0 {
                    parts.push(counted(books, "book", "books"));
                }
                if stacks > 0 {
                    parts.push(counted(stacks, "stack", "stacks"));
                }
                if objects > 0 {
                    parts.push(counted(objects, "object", "objects"));
                }
                format!("That shelf is not empty: {} still on it.", parts.join(", "))
            }
            Error::ObjectAnchor { .. } => {
                "That book is not on the shelf the object is standing on.".to_owned()
            }
            Error::AnchoredObject { kind, .. } => {
                format!(
                    "The {kind} stands against that book on this shelf — move it in Edit first."
                )
            }
            Error::ObjectOverlap {
                kind,
                other,
                overlap_px,
            } => format!(
                "A {kind} on the board would overlap {other} by {overlap_px} px; stand it beside it."
            ),
            Error::ObjectTopOverlap {
                kind,
                other,
                overlap_px,
            } => {
                format!(
                    "A {kind} on top would overlap the {other} by {overlap_px} px; set it beside it along the pile."
                )
            }
            Error::ObjectTopFull {
                kind,
                needs_px,
                free_px,
            } => format!(
                "That pile top has no room left for a {kind}: it needs {needs_px} px and has {free_px} px free."
            ),
            other => other.user_message().to_owned(),
        };
        Self { code, message }
    }
}

/// One counted noun in a refusal, e.g. `1 book` or `2 books`.
fn counted(count: i64, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

pub type ApiResult<T> = std::result::Result<T, ApiError>;
