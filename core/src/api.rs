//! The transport-agnostic command API.
//!
//! This is the primary seam: Tauri commands wrap these methods, and integration
//! tests drive the same methods against a temporary database. Nothing here
//! depends on Tauri.

use std::path::Path;
use std::sync::Arc;

mod audio;
mod library;
mod pairing;

use crate::acquisition::{
    ArchiveProvider, AudioPreview, CoverCache, CoverSize, IpaudioProvider, LibgenProvider,
    LibgenResult, MotwProvider, ResultCover, SearchPage, SearchQuery, SourceReport,
    SourceReportState, SourceStatus, TorrentProvider, rank_results, torrent::parse_infohash,
};
use crate::backup::{BackupPreview, BackupReport, ImportMode};
use crate::download::{DownloadManager, DownloadSink, RqbitEngine};
use crate::enrichment::{EnrichmentService, MetadataProvider};
use crate::error::{ApiError, ApiResult, Result};
use crate::models::{
    Annotation, AnnotationKind, AppInfo, Book, BookDetail, BookEdit, Bookmark, CoverChoices,
    CoverLookupOutcome, CoverOption, DeviceCoverPreview, Download, DownloadRequest, EnrichmentMode,
    EnrichmentOutcome, EnrichmentSettings, Label, LabelUsage, LibraryStatus, Narration,
    ReadingState, ReadingStatus, Room, ScanReport, Shelf, ShelfObject, ShelfObjectDepth,
    ShelfObjectKind, ShelfObjectStyle, ShelfStack, SpineStyle, StackBand,
};
use crate::service::Service;
use crate::source::FileSource;

/// Handle to the catalog command API.
pub struct Api {
    service: Arc<Service>,
    acquisition: LibgenProvider,
    motw: MotwProvider,
    archive: ArchiveProvider,
    ipaudio: IpaudioProvider,
    torrent: TorrentProvider,
    downloads: DownloadManager,
    enrichment: Arc<EnrichmentService>,
    cover_cache: CoverCache,
}

impl Api {
    /// Open (creating if needed) the catalog database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        // The audio fan-out has no per-Api slot for AudiobookBay. The real
        // application constructor installs the shared provider once; the test
        // constructors below (`open_with_search`, `open_with_audio_sources`,
        // and their siblings) deliberately leave it uninstalled.
        crate::acquisition::audiobookbay::install_production();
        let path = path.as_ref();
        let cache = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("source-discovery.json");
        Self::build(
            path,
            LibgenProvider::new()?.with_discovery_cache(cache),
            None,
            None,
            None,
        )
    }

    /// Open with an explicit search provider. Integration tests use this to
    /// point the five mirrors at a local fake HTTP server.
    pub fn open_with_search(path: impl AsRef<Path>, acquisition: LibgenProvider) -> Result<Self> {
        let path = path.as_ref();
        Self::build(path, acquisition, None, None, None)
    }

    /// Open with explicit search and second-catalogue providers. Tests use a
    /// local fake server in place of Memory of the World.
    pub fn open_with_search_and_motw(
        path: impl AsRef<Path>,
        acquisition: LibgenProvider,
        motw: MotwProvider,
    ) -> Result<Self> {
        let path = path.as_ref();
        Self::build(path, acquisition, None, Some(motw), None)
    }

    /// Open with the two audio catalogues pointed at local fakes.
    pub fn open_with_audio_sources(
        path: impl AsRef<Path>,
        acquisition: LibgenProvider,
        archive: ArchiveProvider,
        ipaudio: IpaudioProvider,
    ) -> Result<Self> {
        let path = path.as_ref();
        Self::build(path, acquisition, None, None, Some((archive, ipaudio)))
    }

    /// Open with an explicit metadata provider. Tests inject deterministic
    /// candidates and never touch the network.
    pub fn open_with_enrichment(
        path: impl AsRef<Path>,
        provider: Arc<dyn MetadataProvider>,
    ) -> Result<Self> {
        crate::acquisition::audiobookbay::install_production();
        let path = path.as_ref();
        Self::build(path, LibgenProvider::new()?, Some(provider), None, None)
    }

    /// Open with both seams injected.
    pub fn open_with_search_and_enrichment(
        path: impl AsRef<Path>,
        acquisition: LibgenProvider,
        provider: Arc<dyn MetadataProvider>,
    ) -> Result<Self> {
        let path = path.as_ref();
        Self::build(path, acquisition, Some(provider), None, None)
    }

    fn build(
        path: &Path,
        acquisition: LibgenProvider,
        provider: Option<Arc<dyn MetadataProvider>>,
        motw: Option<MotwProvider>,
        audio: Option<(ArchiveProvider, IpaudioProvider)>,
    ) -> Result<Self> {
        let service = Arc::new(Service::open(path)?);
        let temp_dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .join("downloads");
        let downloads = DownloadManager::new(Arc::clone(&service), temp_dir.clone())?
            // The BitTorrent engine is lazy: it opens no socket until a torrent
            // row actually starts, and it stages under the same data directory.
            .with_torrent_engine(Arc::new(RqbitEngine::new(temp_dir)));
        let enrichment = match provider {
            Some(provider) => EnrichmentService::new(Arc::clone(&service), provider),
            None => EnrichmentService::production(Arc::clone(&service))?,
        };
        let cover_cache = CoverCache::new(
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .join("acquisition-covers"),
        );
        let (archive, ipaudio) = match audio {
            Some(pair) => pair,
            None => (ArchiveProvider::new()?, IpaudioProvider::new()?),
        };
        Ok(Self {
            service,
            acquisition,
            motw: match motw {
                Some(motw) => motw,
                None => MotwProvider::new()?,
            },
            archive,
            ipaudio,
            torrent: TorrentProvider::new()?,
            downloads,
            enrichment: Arc::new(enrichment),
            cover_cache,
        })
    }

    /// Replace the torrent metadata client. Tests point it at a local stub.
    pub fn with_torrent_provider(mut self, torrent: TorrentProvider) -> Self {
        self.torrent = torrent;
        self
    }

    /// Drop the BitTorrent engine. Tests use this to keep the queue off the
    /// swarm while they exercise the metadata half; `build` always installs one.
    pub fn without_torrent_engine(mut self) -> Self {
        self.downloads.remove_torrent_engine();
        self
    }

    /// The persisted online-details mode and source description.
    pub fn enrichment_settings(&self) -> ApiResult<EnrichmentSettings> {
        self.enrichment.settings().map_err(ApiError::from)
    }

    /// Persist Off, Ask or Automatic. There is no key and no provider choice.
    pub fn set_enrichment_mode(&self, mode: EnrichmentMode) -> ApiResult<EnrichmentSettings> {
        self.enrichment.set_mode(mode).map_err(ApiError::from)
    }

    /// Look up one book. `force` bypasses the cache and TTL.
    pub async fn lookup_enrichment(
        &self,
        book_id: i64,
        force: bool,
    ) -> ApiResult<EnrichmentOutcome> {
        self.enrichment
            .lookup(book_id, force)
            .await
            .map_err(ApiError::from)
    }

    /// Accept one reviewed candidate, only for fields that are still gaps.
    pub async fn accept_enrichment_candidate(
        &self,
        book_id: i64,
        key: &str,
    ) -> ApiResult<EnrichmentOutcome> {
        self.enrichment
            .accept_candidate(book_id, key)
            .await
            .map_err(ApiError::from)
    }

    /// Invalidate an in-flight lookup; its late result writes nothing.
    pub fn cancel_enrichment(&self, book_id: i64) -> ApiResult<()> {
        self.enrichment.cancel(book_id).map_err(ApiError::from)
    }

    /// Save a reader-edited blurb; `None` clears it and the manual marker.
    pub fn edit_blurb(&self, book_id: i64, text: Option<&str>) -> ApiResult<()> {
        self.enrichment
            .edit_blurb(book_id, text)
            .map_err(ApiError::from)
    }

    /// Remove online-derived blurb and cover, restoring the file's own values.
    pub fn revert_enrichment(&self, book_id: i64) -> ApiResult<()> {
        self.enrichment.revert(book_id).map_err(ApiError::from)
    }

    /// Local cover choices, the current cover and any cached online list.
    pub fn cover_choices(&self, book_id: i64) -> ApiResult<CoverChoices> {
        self.enrichment
            .cover_choices(book_id)
            .map_err(ApiError::from)
    }

    /// Explicit "Find covers"; opening the chooser makes no request.
    pub async fn lookup_cover_candidates(&self, book_id: i64) -> ApiResult<CoverLookupOutcome> {
        self.enrichment
            .lookup_cover_candidates(book_id)
            .await
            .map_err(ApiError::from)
    }

    /// Apply one chooser choice. This is the only path that may replace a real
    /// embedded or rendered cover.
    pub async fn apply_cover_choice(
        &self,
        book_id: i64,
        choice: CoverOption,
        acknowledged: bool,
    ) -> ApiResult<()> {
        self.enrichment
            .apply_cover_choice(book_id, &choice, acknowledged)
            .await
            .map_err(ApiError::from)
    }

    /// Stage a device image and return an opaque token plus a preview.
    pub fn prepare_device_cover(
        &self,
        book_id: i64,
        bytes: &[u8],
    ) -> ApiResult<DeviceCoverPreview> {
        self.enrichment
            .prepare_device_cover(book_id, bytes)
            .map_err(ApiError::from)
    }

    /// Apply a previously staged device image. A stale token is rejected.
    pub async fn apply_device_cover(
        &self,
        book_id: i64,
        token: &str,
        acknowledged: bool,
    ) -> ApiResult<()> {
        let choice = CoverOption {
            key: format!("device:{token}"),
            source: "device".to_owned(),
            label: "Cover from this device".to_owned(),
            detail: None,
            preview_data_url: None,
            is_current: false,
            is_original: false,
            candidate_key: None,
            provider_cover_key: None,
            source_url: None,
            warning: None,
        };
        self.enrichment
            .apply_cover_choice(book_id, &choice, acknowledged)
            .await
            .map_err(ApiError::from)
    }

    /// Restore the file cover, or the generated plate when there is none.
    pub fn reset_cover(&self, book_id: i64) -> ApiResult<()> {
        self.enrichment.reset_cover(book_id).map_err(ApiError::from)
    }

    /// The capped foreground queue for "Fill missing details".
    pub fn enrichment_targets(&self, limit: usize) -> ApiResult<Vec<Book>> {
        self.service
            .enrichment_targets(limit)
            .map_err(ApiError::from)
    }

    /// Search Libgen through the production provider.
    pub async fn search_libgen(&self, query: SearchQuery) -> ApiResult<SearchPage> {
        self.acquisition
            .search(&query)
            .await
            .map_err(ApiError::from)
    }

    /// Search Libgen and Memory of the World, then merge the pages.
    ///
    /// Memory of the World is part of every text search; there is no setting
    /// that removes it. Partial success is success: a dead Memory of the World
    /// still returns Libgen's page with a failed source report, and a dead
    /// Libgen still returns MOTW's page. The command only fails when every
    /// selected source fails.
    ///
    /// A query whose media filter asks for audio is answered by the Internet
    /// Archive and the ipaudio network instead of the book catalogues. `Both`
    /// merges the two kinds, each with its own source reports.
    pub async fn search_catalog(&self, query: SearchQuery) -> ApiResult<SearchPage> {
        let wants_audio = query.wants_audio();
        let wants_books = query.wants_books();
        if wants_audio && !wants_books {
            return self.search_audio(query).await;
        }
        if !wants_audio {
            return self.search_text_catalog(query).await;
        }

        let text = self.search_text_catalog(query.clone()).await;
        let audio = self.search_audio(query.clone()).await;
        match (text, audio) {
            (Ok(text), Ok(audio)) => Ok(audio::merge_pages(text, audio, &query)),
            (Ok(text), Err(_)) => Ok(text),
            (Err(_), Ok(audio)) => Ok(audio),
            (Err(error), Err(_)) => Err(error),
        }
    }

    /// Search the Internet Archive and the ipaudio network.
    pub async fn search_audio(&self, query: SearchQuery) -> ApiResult<SearchPage> {
        audio::search_audio(self, query).await
    }

    /// The opening seconds of one audio row, fetched over a bounded range.
    ///
    /// This never enqueues a download and never writes to the library. A row
    /// with no playable part (a torrent, an unknown source) says so instead.
    pub async fn audio_preview(
        &self,
        result: LibgenResult,
        seconds: u32,
    ) -> ApiResult<AudioPreview> {
        self.downloads
            .preview_audio(&result, seconds)
            .await
            .map_err(ApiError::from)
    }

    /// Libgen plus Memory of the World, with their source reports.
    async fn search_text_catalog(&self, query: SearchQuery) -> ApiResult<SearchPage> {
        // The source has no ISBN/MD5 route and no combined text field; skipping
        // it keeps an identifier search honest instead of guessing.
        let motw_applicable = !query.is_empty()
            && query.isbn.trim().is_empty()
            && query.md5.trim().is_empty()
            && !(query.title.trim().is_empty()
                && query.author.trim().is_empty()
                && query.query.trim().is_empty());

        let libgen = self.acquisition.search(&query);
        let motw = async {
            if motw_applicable {
                Some(self.motw.search(&query).await)
            } else {
                None
            }
        };
        let (libgen, motw) = tokio::join!(libgen, motw);

        let mut reports = Vec::with_capacity(2);
        let mut libgen_error: Option<ApiError> = None;
        let libgen_page = match libgen {
            Ok(page) => {
                reports.push(SourceReport {
                    id: "libgen".to_owned(),
                    label: "Libgen".to_owned(),
                    state: SourceReportState::Ok,
                    count: page.on_page_before_filters.max(page.results.len()),
                    error: None,
                    ignored: crate::acquisition::ignored_fields("libgen", &query),
                });
                Some(page)
            }
            Err(error) => {
                let error = ApiError::from(error);
                reports.push(SourceReport {
                    id: "libgen".to_owned(),
                    label: "Libgen".to_owned(),
                    state: SourceReportState::Failed,
                    count: 0,
                    error: Some(error.message.clone()),
                    ignored: crate::acquisition::ignored_fields("libgen", &query),
                });
                libgen_error = Some(error);
                None
            }
        };

        let motw_page = match motw {
            None => {
                reports.push(SourceReport {
                    id: crate::acquisition::motw::PROVIDER_ID.to_owned(),
                    label: crate::acquisition::motw::PROVIDER_LABEL.to_owned(),
                    state: SourceReportState::Skipped,
                    count: 0,
                    error: None,
                    ignored: crate::acquisition::ignored_fields(
                        crate::acquisition::motw::PROVIDER_ID,
                        &query,
                    ),
                });
                None
            }
            Some(Ok(page)) => {
                reports.push(SourceReport {
                    id: crate::acquisition::motw::PROVIDER_ID.to_owned(),
                    label: crate::acquisition::motw::PROVIDER_LABEL.to_owned(),
                    state: SourceReportState::Ok,
                    count: page.on_page_before_filters.max(page.results.len()),
                    error: None,
                    ignored: crate::acquisition::ignored_fields(
                        crate::acquisition::motw::PROVIDER_ID,
                        &query,
                    ),
                });
                Some(page)
            }
            Some(Err(error)) => {
                reports.push(SourceReport {
                    id: crate::acquisition::motw::PROVIDER_ID.to_owned(),
                    label: crate::acquisition::motw::PROVIDER_LABEL.to_owned(),
                    state: SourceReportState::Failed,
                    count: 0,
                    error: Some(ApiError::from(error).message),
                    ignored: crate::acquisition::ignored_fields(
                        crate::acquisition::motw::PROVIDER_ID,
                        &query,
                    ),
                });
                None
            }
        };

        match (libgen_page, motw_page) {
            (Some(mut libgen), Some(motw)) => {
                libgen.results.extend(motw.results);
                rank_results(&mut libgen.results, &query);
                libgen.total = libgen.total.saturating_add(motw.total);
                libgen.total_is_exact = false;
                libgen.on_page_before_filters = libgen
                    .on_page_before_filters
                    .saturating_add(motw.on_page_before_filters);
                libgen.rows_returned = libgen.rows_returned.max(motw.rows_returned);
                libgen.unsupported_rows = libgen
                    .unsupported_rows
                    .saturating_add(motw.unsupported_rows);
                libgen.filters_applied = libgen.filters_applied || motw.filters_applied;
                libgen.source_mirror =
                    format!("{} and {}", libgen.source_mirror, motw.source_mirror);
                libgen.sources = reports;
                Ok(libgen)
            }
            (Some(mut libgen), None) => {
                libgen.sources = reports;
                Ok(libgen)
            }
            (None, Some(mut motw)) => {
                motw.sources = reports;
                Ok(motw)
            }
            (None, None) => Err(libgen_error.unwrap_or(ApiError {
                code: "all_mirrors_failed",
                message: "Every selected source refused or timed out. Try again in a moment."
                    .to_owned(),
            })),
        }
    }

    /// The cached domain-discovery view. Read-only and never waits on network.
    pub fn source_status(&self) -> SourceStatus {
        self.acquisition.source_status()
    }

    /// Refresh discovery now, whether or not the cached snapshot is fresh.
    /// A failure is reported in `lastError`, not as an error.
    pub async fn refresh_sources(&self) -> SourceStatus {
        self.acquisition.refresh_sources().await
    }

    /// The cover preview for one search result, as a data URL.
    ///
    /// `size` is `thumb` (row) or `full` (sheet). A row with no cover answers
    /// `none`; an unreachable mirror answers `unavailable` and is retryable.
    /// Neither is an error, and neither changes search health.
    pub async fn result_cover(
        &self,
        md5: &str,
        cover_url: Option<&str>,
        size: &str,
    ) -> ApiResult<ResultCover> {
        if MotwProvider::is_result_key(md5) {
            return Ok(self
                .motw
                .cover(md5, cover_url, CoverSize::parse(size))
                .await);
        }
        if ArchiveProvider::is_result_key(md5) {
            return Ok(self
                .archive
                .cover(md5, cover_url, CoverSize::parse(size))
                .await);
        }
        if IpaudioProvider::is_result_key(md5) {
            return Ok(self
                .ipaudio
                .cover(md5, cover_url, CoverSize::parse(size))
                .await);
        }
        Ok(self
            .acquisition
            .result_cover(md5, cover_url, CoverSize::parse(size), &self.cover_cache)
            .await)
    }

    /// Queue a search result for download.
    ///
    /// A row whose key is already `torrent:<hash>` is a torrent result: the
    /// queue is given the public `.torrent` URL if the caller did not supply
    /// one, so the same command works for a result and for a pasted hash.
    pub fn enqueue_download(&self, request: DownloadRequest) -> ApiResult<Download> {
        let mut request = request;
        if let Some(hash) = request.md5.strip_prefix("torrent:") {
            let hash = parse_infohash(hash).map_err(ApiError::from)?;
            request.md5 = format!("torrent:{hash}");
            if request.mirror_urls.is_empty() {
                request.mirror_urls = vec![self.torrent.cache_url(&hash)];
            }
            request.source = "torrent".to_owned();
        }
        self.downloads.enqueue(request).map_err(ApiError::from)
    }

    /// Turn an info hash or a magnet link into a queued torrent download.
    ///
    /// The `.torrent` is fetched here so the queue row carries the real name and
    /// the failure happens before a row exists. A magnet is accepted as input;
    /// this app never generates one.
    pub async fn enqueue_torrent(&self, link: &str) -> ApiResult<Download> {
        audio::enqueue_torrent(self, link).await
    }

    /// Every download row, newest first.
    pub fn list_downloads(&self) -> ApiResult<Vec<Download>> {
        self.downloads.list().map_err(ApiError::from)
    }

    /// Cancel a queued or running download.
    pub fn cancel_download(&self, id: i64) -> ApiResult<()> {
        self.downloads.cancel(id).map_err(ApiError::from)
    }

    /// Put a failed or cancelled download back in the queue.
    pub fn retry_download(&self, id: i64) -> ApiResult<Download> {
        self.downloads.retry(id).map_err(ApiError::from)
    }

    /// Return interrupted rows to the queue before the first process run.
    pub fn recover_downloads(&self) -> ApiResult<()> {
        self.service.recover_downloads().map_err(ApiError::from)
    }

    /// Run the queue to completion, two files at a time.
    pub async fn process_downloads(&self, sink: &dyn DownloadSink) -> ApiResult<()> {
        self.downloads.process(sink).await.map_err(ApiError::from)
    }

    /// Identity and schema information for the running app.
    pub fn app_info(&self) -> ApiResult<AppInfo> {
        self.service.app_info().map_err(ApiError::from)
    }

    /// Export catalogue metadata and optional covers as a `.pocketlibrary`
    /// archive. Book files are never included.
    pub fn export_backup(&self) -> ApiResult<Vec<u8>> {
        self.service.export_backup().map_err(ApiError::from)
    }

    /// Inspect an archive without changing the library.
    pub fn preview_backup(&self, bytes: &[u8]) -> ApiResult<BackupPreview> {
        self.service.preview_backup(bytes).map_err(ApiError::from)
    }

    /// Apply an archive as a merge or a replace.
    pub fn import_backup(&self, bytes: &[u8], mode: ImportMode) -> ApiResult<BackupReport> {
        self.service
            .import_backup(bytes, mode)
            .map_err(ApiError::from)
    }

    /// Every book known to the library, in shelf order.
    pub fn list_books(&self) -> ApiResult<Vec<Book>> {
        self.service.list_books().map_err(ApiError::from)
    }

    /// One book by id, with its labels.
    pub fn book(&self, id: i64) -> ApiResult<Book> {
        self.service.book(id).map_err(ApiError::from)
    }

    /// The recording attached to a book, when it has one.
    pub fn narration(&self, book_id: i64) -> ApiResult<Option<Narration>> {
        self.service.narration(book_id).map_err(ApiError::from)
    }

    /// The narration identity and chapter paths the alignment worker needs.
    /// Paths stay inside the shell.
    pub fn alignment_source(
        &self,
        book_id: i64,
    ) -> ApiResult<Option<crate::align::AlignmentSource>> {
        self.service
            .alignment_source(book_id)
            .map_err(ApiError::from)
    }

    /// Every shelf in ordinal order.
    pub fn list_shelves(&self) -> ApiResult<Vec<Shelf>> {
        self.service.list_shelves().map_err(ApiError::from)
    }

    /// One book plus a data-URL cover, for the detail panel.
    ///
    /// `source` lets a missing cover cache be rebuilt from the real file.
    pub fn get_book_detail(
        &self,
        id: i64,
        source: Option<&dyn FileSource>,
    ) -> ApiResult<BookDetail> {
        self.service
            .get_book_detail(id, source)
            .map_err(ApiError::from)
    }

    /// Apply reader edits to a book's title, authors or page count.
    ///
    /// Only the supplied fields change; the refreshed detail is returned so the
    /// caller can re-render immediately.
    pub fn update_book(&self, book_id: i64, changes: BookEdit) -> ApiResult<BookDetail> {
        self.service
            .update_book(book_id, &changes)
            .map_err(ApiError::from)
    }

    /// Reconcile the catalog with the chosen library folder.
    pub fn scan(&self, source: &dyn FileSource) -> ApiResult<ScanReport> {
        self.service.scan(source).map_err(ApiError::from)
    }

    /// Add a shelf at the end of the wall.
    pub fn create_shelf(&self, width_px: i64) -> ApiResult<Shelf> {
        self.service.create_shelf(width_px).map_err(ApiError::from)
    }

    /// Insert a shelf at one ordinal, shifting later shelves up. This restores
    /// a deleted shelf exactly where it stood.
    pub fn create_shelf_at(&self, width_px: i64, ordinal: i64) -> ApiResult<Shelf> {
        self.service
            .create_shelf_at(width_px, ordinal)
            .map_err(ApiError::from)
    }

    /// Resize one shelf. A width smaller than its contents is refused.
    pub fn set_shelf_width(&self, shelf_id: i64, width_px: i64) -> ApiResult<i64> {
        self.service
            .set_shelf_width(shelf_id, width_px)
            .map_err(ApiError::from)
    }

    /// Delete one empty shelf and close the gap in the wall's ordinals.
    ///
    /// The last shelf is refused, as is any shelf still holding a book, a
    /// pile or an object; the refusal carries the counts.
    pub fn delete_shelf(&self, shelf_id: i64) -> ApiResult<()> {
        self.service.delete_shelf(shelf_id).map_err(ApiError::from)
    }

    /// How much of one shelf its books and board objects have spent.
    pub fn shelf_room(&self, shelf_id: i64) -> ApiResult<Room> {
        self.service.shelf_room(shelf_id).map_err(ApiError::from)
    }

    /// Every object standing on any shelf.
    pub fn list_shelf_objects(&self) -> ApiResult<Vec<ShelfObject>> {
        self.service.list_shelf_objects().map_err(ApiError::from)
    }

    /// Stand a new object on a shelf at one depth. `book_id` is the book a
    /// `behind`/`front` object overlaps; a `board` object has none.
    pub fn place_shelf_object(
        &self,
        shelf_id: i64,
        kind: ShelfObjectKind,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: i64,
    ) -> ApiResult<ShelfObject> {
        self.place_shelf_object_after(shelf_id, kind, depth, book_id, x, None)
    }

    /// Place an object, naming the book a **board** object stands after.
    pub fn place_shelf_object_after(
        &self,
        shelf_id: i64,
        kind: ShelfObjectKind,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: i64,
        after_book_id: Option<i64>,
    ) -> ApiResult<ShelfObject> {
        self.service
            .place_shelf_object_after(shelf_id, kind, depth, book_id, x, after_book_id)
            .map_err(ApiError::from)
    }

    /// Place a styled object (a cat print variant, or a framed photo with its
    /// picture and dressing from the Edit picture page).
    #[allow(clippy::too_many_arguments)]
    pub fn place_shelf_object_styled(
        &self,
        shelf_id: i64,
        kind: ShelfObjectKind,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: i64,
        after_book_id: Option<i64>,
        style: ShelfObjectStyle,
    ) -> ApiResult<ShelfObject> {
        self.service
            .place_shelf_object_styled(shelf_id, kind, depth, book_id, x, after_book_id, style)
            .map_err(ApiError::from)
    }

    /// Re-dress a framed photo from its Edit picture page.
    pub fn update_shelf_object_picture(
        &self,
        object_id: i64,
        style: ShelfObjectStyle,
    ) -> ApiResult<ShelfObject> {
        self.service
            .update_shelf_object_picture(object_id, style)
            .map_err(ApiError::from)
    }

    /// Set an object's uniform scale, percent of catalogue size (40..=200).
    pub fn resize_shelf_object(&self, object_id: i64, scale_pct: i64) -> ApiResult<ShelfObject> {
        self.service
            .resize_shelf_object(object_id, scale_pct)
            .map_err(ApiError::from)
    }

    /// Move an object to another depth or another book at the same depth.
    pub fn move_shelf_object(
        &self,
        object_id: i64,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: Option<i64>,
    ) -> ApiResult<ShelfObject> {
        self.move_shelf_object_after(object_id, depth, book_id, x, None)
    }

    /// Move an object, optionally naming the book a board object follows.
    pub fn move_shelf_object_after(
        &self,
        object_id: i64,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: Option<i64>,
        after_book_id: Option<i64>,
    ) -> ApiResult<ShelfObject> {
        self.service
            .move_shelf_object_after(object_id, depth, book_id, x, after_book_id)
            .map_err(ApiError::from)
    }

    /// Move an object to another shelf (`None` keeps its shelf), at a depth
    /// named against the target shelf, atomically with the shelf change.
    #[allow(clippy::too_many_arguments)]
    pub fn move_shelf_object_to_shelf(
        &self,
        object_id: i64,
        shelf_id: Option<i64>,
        depth: ShelfObjectDepth,
        book_id: Option<i64>,
        x: Option<i64>,
        after_book_id: Option<i64>,
    ) -> ApiResult<ShelfObject> {
        self.service
            .move_shelf_object_to_shelf(object_id, shelf_id, depth, book_id, x, after_book_id)
            .map_err(ApiError::from)
    }

    /// Take one object off the shelf.
    pub fn remove_shelf_object(&self, object_id: i64) -> ApiResult<()> {
        self.service
            .remove_shelf_object(object_id)
            .map_err(ApiError::from)
    }

    /// Every stack on every shelf, bands bottom-first.
    pub fn list_stacks(&self) -> ApiResult<Vec<ShelfStack>> {
        self.service.list_stacks().map_err(ApiError::from)
    }

    /// Lay `book_ids` flat as one pile, bottom-first.
    pub fn form_stack(&self, book_ids: &[i64]) -> ApiResult<ShelfStack> {
        self.service.form_stack(book_ids).map_err(ApiError::from)
    }

    /// Lay a standing book onto an existing pile at `position`.
    pub fn add_to_stack(
        &self,
        book_id: i64,
        stack_id: i64,
        position: i64,
    ) -> ApiResult<ShelfStack> {
        self.service
            .add_to_stack(book_id, stack_id, position)
            .map_err(ApiError::from)
    }

    /// Move one band to a new bottom-first position in its pile.
    pub fn move_stack_band(&self, book_id: i64, position: i64) -> ApiResult<ShelfStack> {
        self.service
            .move_stack_band(book_id, position)
            .map_err(ApiError::from)
    }

    /// Set one band's turn and stagger.
    pub fn pose_stack_band(
        &self,
        book_id: i64,
        yaw_deg: f64,
        dx_px: f64,
        dz_px: f64,
    ) -> ApiResult<StackBand> {
        self.service
            .pose_stack_band(book_id, yaw_deg, dx_px, dz_px)
            .map_err(ApiError::from)
    }

    /// Stand one band back up; a lone remaining band is stood up too.
    pub fn lift_stack_band(&self, book_id: i64) -> ApiResult<()> {
        self.service
            .lift_stack_band(book_id)
            .map_err(ApiError::from)
    }

    /// The pattern used to name downloaded files.
    pub fn download_naming(&self) -> ApiResult<String> {
        self.service.download_naming().map_err(ApiError::from)
    }

    /// Persist a new download naming pattern.
    pub fn set_download_naming(&self, pattern: &str) -> ApiResult<String> {
        self.service
            .set_download_naming(pattern)
            .map_err(ApiError::from)
    }

    /// The chosen playback speed; 1.0 until the listener changes it.
    pub fn playback_speed(&self) -> ApiResult<f64> {
        self.service.playback_speed().map_err(ApiError::from)
    }

    /// Remember the listener's playback speed for the next service start.
    pub fn set_playback_speed(&self, speed: f64) -> ApiResult<f64> {
        self.service
            .set_playback_speed(speed)
            .map_err(ApiError::from)
    }

    /// The chosen sleep-timer length, when the listener has chosen one.
    pub fn sleep_timer_minutes(&self) -> ApiResult<Option<i64>> {
        self.service.sleep_timer_minutes().map_err(ApiError::from)
    }

    /// Remember the sleep-timer choice; `None` turns it off.
    pub fn set_sleep_timer_minutes(&self, minutes: Option<i64>) -> ApiResult<Option<i64>> {
        self.service
            .set_sleep_timer_minutes(minutes)
            .map_err(ApiError::from)
    }

    /// Persist the presentation style for one book's generated spine.
    pub fn set_spine_style(&self, book_id: i64, style: SpineStyle) -> ApiResult<()> {
        self.service
            .set_spine_style(book_id, style)
            .map_err(ApiError::from)
    }

    /// The reader-set lean for one book, in signed degrees; `0` is upright.
    pub fn book_lean(&self, book_id: i64) -> ApiResult<f64> {
        self.service.book_lean(book_id).map_err(ApiError::from)
    }

    /// Persist a reader-set lean, or clear it with `0`.
    ///
    /// A signed angle within ±10° is stored; anything beyond is refused so the
    /// shelf never renders a smaller angle than the reader asked for.
    pub fn set_book_lean(&self, book_id: i64, lean_deg: f64) -> ApiResult<()> {
        self.service
            .set_book_lean(book_id, lean_deg)
            .map_err(ApiError::from)
    }

    /// The reader-set foot offset for one book, in scene px; `0` is flush.
    pub fn book_foot_offset(&self, book_id: i64) -> ApiResult<f64> {
        self.service
            .book_foot_offset(book_id)
            .map_err(ApiError::from)
    }

    /// Persist a reader-set foot offset, or clear it with `0`.
    ///
    /// A value within ±600 px is stored; anything beyond is refused so the
    /// shelf never renders a foot closer to its slot than the reader left it.
    pub fn set_book_foot_offset(&self, book_id: i64, foot_offset: f64) -> ApiResult<()> {
        self.service
            .set_book_foot_offset(book_id, foot_offset)
            .map_err(ApiError::from)
    }

    /// Move a book to a shelf and final slot index.
    ///
    /// The book keeps its identity, reading state, labels and progress; only
    /// its shelf and slot change.
    pub fn move_book(&self, book_id: i64, shelf_id: i64, slot_index: i64) -> ApiResult<()> {
        self.service
            .move_book(book_id, shelf_id, slot_index)
            .map_err(ApiError::from)
    }

    /// Remember the chosen library folder token and display name.
    pub fn set_library_folder(&self, uri: &str, name: &str) -> ApiResult<()> {
        self.service
            .set_library_folder(uri, name)
            .map_err(ApiError::from)
    }

    /// The persisted library folder token, if one was chosen.
    pub fn library_folder(&self) -> ApiResult<Option<String>> {
        self.service.library_folder().map_err(ApiError::from)
    }

    /// Build the UI-facing folder state from a grant check.
    pub fn library_status(&self, grant_valid: bool) -> ApiResult<LibraryStatus> {
        self.service
            .library_status(grant_valid)
            .map_err(ApiError::from)
    }

    /// A book's reading position, defaulting to unread.
    pub fn reading_state(&self, id: i64) -> ApiResult<ReadingState> {
        self.service.reading_state(id).map_err(ApiError::from)
    }

    /// The narration position stored for one Book, when it is an audio one.
    pub fn audio_position(&self, book_id: i64) -> ApiResult<Option<i64>> {
        self.service.audio_position(book_id).map_err(ApiError::from)
    }

    /// The Book and millisecond the listener last left, for a resume.
    pub fn last_audio_position(&self) -> ApiResult<Option<(i64, i64)>> {
        self.service.last_audio_position().map_err(ApiError::from)
    }

    /// Set a book's reading status, progress and locator.
    pub fn set_reading_state(
        &self,
        id: i64,
        status: ReadingStatus,
        progress: f64,
        locator: Option<&str>,
    ) -> ApiResult<()> {
        self.service
            .set_reading_state(id, status, progress, locator)
            .map_err(ApiError::from)
    }

    /// Every label.
    pub fn list_labels(&self) -> ApiResult<Vec<Label>> {
        self.service.list_labels().map_err(ApiError::from)
    }

    /// Create a reusable label.
    pub fn create_label(&self, name: &str, colour: &str) -> ApiResult<Label> {
        self.service
            .create_label(name, colour)
            .map_err(ApiError::from)
    }

    /// Every label with how many books wear it.
    pub fn label_usage(&self) -> ApiResult<Vec<LabelUsage>> {
        self.service.label_usage().map_err(ApiError::from)
    }

    /// Rename a label.
    pub fn rename_label(&self, label_id: i64, name: &str) -> ApiResult<Label> {
        self.service
            .rename_label(label_id, name)
            .map_err(ApiError::from)
    }

    /// Recolour a label from the fixed palette.
    pub fn recolour_label(&self, label_id: i64, colour: &str) -> ApiResult<Label> {
        self.service
            .recolour_label(label_id, colour)
            .map_err(ApiError::from)
    }

    /// Delete a label and its associations, touching no book.
    pub fn delete_label(&self, label_id: i64) -> ApiResult<()> {
        self.service.delete_label(label_id).map_err(ApiError::from)
    }

    /// Attach a label to a book.
    pub fn attach_label(&self, book_id: i64, label_id: i64) -> ApiResult<()> {
        self.service
            .attach_label(book_id, label_id)
            .map_err(ApiError::from)
    }

    /// Detach a label from a book.
    pub fn detach_label(&self, book_id: i64, label_id: i64) -> ApiResult<()> {
        self.service
            .detach_label(book_id, label_id)
            .map_err(ApiError::from)
    }

    /// Labels worn by one book.
    pub fn labels_for_book(&self, book_id: i64) -> ApiResult<Vec<Label>> {
        self.service
            .labels_for_book(book_id)
            .map_err(ApiError::from)
    }

    /// Book ids matching all selected labels and the optional status.
    pub fn filter_books(
        &self,
        label_ids: &[i64],
        status: Option<ReadingStatus>,
    ) -> ApiResult<Vec<i64>> {
        self.service
            .filter_books(label_ids, status)
            .map_err(ApiError::from)
    }

    /// Set a manual reading status that later auto updates cannot override.
    pub fn set_reading_status(&self, book_id: i64, status: ReadingStatus) -> ApiResult<()> {
        self.service
            .set_reading_status(book_id, status)
            .map_err(ApiError::from)
    }

    /// The book's library-relative path, used only by the shell to read bytes.
    pub fn book_path(&self, book_id: i64) -> ApiResult<String> {
        self.service.book_path(book_id).map_err(ApiError::from)
    }

    /// The narration's library-relative path, used only by the player shell.
    pub fn narration_path(&self, book_id: i64) -> ApiResult<Option<String>> {
        self.service.narration_path(book_id).map_err(ApiError::from)
    }

    /// Every library-relative file of a Book and its narration set, so the
    /// shell can remove them all after the usual Delete confirmation.
    pub fn book_files(&self, book_id: i64) -> ApiResult<Vec<String>> {
        self.service.book_files(book_id).map_err(ApiError::from)
    }

    /// Forget a book and compact its shelf. The shell deletes the file first.
    pub fn delete_book(&self, book_id: i64) -> ApiResult<()> {
        self.service.delete_book(book_id).map_err(ApiError::from)
    }

    /// Every live bookmark for a book.
    pub fn list_bookmarks(&self, book_id: i64) -> ApiResult<Vec<Bookmark>> {
        self.service.list_bookmarks(book_id).map_err(ApiError::from)
    }

    /// Add a bookmark from the reader's versioned locator JSON.
    pub fn add_bookmark(&self, book_id: i64, locator: &str) -> ApiResult<Bookmark> {
        self.service
            .add_bookmark(book_id, locator)
            .map_err(ApiError::from)
    }

    /// Delete one bookmark.
    pub fn delete_bookmark(&self, book_id: i64, bookmark_id: i64) -> ApiResult<()> {
        self.service
            .delete_bookmark(book_id, bookmark_id)
            .map_err(ApiError::from)
    }

    /// Every highlight and note for a book, oldest first.
    pub fn list_annotations(&self, book_id: i64) -> ApiResult<Vec<Annotation>> {
        self.service
            .list_annotations(book_id)
            .map_err(ApiError::from)
    }

    /// Create a highlight or note with a Readium-shaped locator.
    pub fn create_annotation(
        &self,
        book_id: i64,
        kind: AnnotationKind,
        colour: Option<&str>,
        note: Option<&str>,
        locator: &str,
    ) -> ApiResult<Annotation> {
        self.service
            .create_annotation(book_id, kind, colour, note, locator)
            .map_err(ApiError::from)
    }

    /// Update colour, note or a repaired locator. `None` keeps a field.
    pub fn update_annotation(
        &self,
        book_id: i64,
        annotation_id: i64,
        colour: Option<&str>,
        note: Option<&str>,
        locator: Option<&str>,
    ) -> ApiResult<Annotation> {
        self.service
            .update_annotation(book_id, annotation_id, colour, note, locator)
            .map_err(ApiError::from)
    }

    /// Delete one highlight or note, leaving bookmarks alone.
    pub fn delete_annotation(&self, book_id: i64, annotation_id: i64) -> ApiResult<()> {
        self.service
            .delete_annotation(book_id, annotation_id)
            .map_err(ApiError::from)
    }

    /// The reader's auto-on-open operation (wired in ticket 07).
    pub fn record_open(&self, book_id: i64) -> ApiResult<()> {
        self.service.record_open(book_id).map_err(ApiError::from)
    }

    /// Record reading progress; >=98% or the last page finishes the book.
    pub fn record_progress(
        &self,
        book_id: i64,
        progress: f64,
        locator: Option<&str>,
    ) -> ApiResult<ReadingStatus> {
        self.service
            .record_progress(book_id, progress, locator)
            .map_err(ApiError::from)
    }
}
