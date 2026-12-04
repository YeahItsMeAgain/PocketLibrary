//! Audio search and the torrent queue entry point.
//!
//! The two audio catalogues run only when a search asks for audio. A torrent is
//! queued by hash; its `.torrent` is tried first so the row can show the real
//! name. The public cache is Cloudflare-sensitive, so a pasted magnet stays on
//! the row as the fallback route and the row appears even when the cache
//! refuses.

use crate::acquisition::torrent::parse_infohash;
use crate::acquisition::{SearchPage, SearchQuery, SourceReport, SourceReportState, rank_results};
use crate::diagnostics::{Level, log_event};
use crate::error::{ApiError, ApiResult, Error};
use crate::models::{BookFormat, Download, DownloadRequest, NarrationFile, ReadingStatus};

use super::Api;

impl Api {
    /// Replace the BitTorrent engine. Production installs one at open; tests
    /// hand in a transfer that finishes on demand so the landing half runs
    /// offline.
    pub fn with_torrent_engine(
        mut self,
        engine: std::sync::Arc<dyn crate::download::TorrentEngine>,
    ) -> Self {
        self.downloads = self.downloads.with_torrent_engine(engine);
        self
    }

    /// Stop a torrent sample that is still preparing. After it is in memory the
    /// engine has already stopped its session; this is then a no-op.
    pub fn cancel_audio_preview(&self, key: String) -> ApiResult<()> {
        self.downloads.cancel_audio_preview(&key);
        Ok(())
    }

    /// The narration's files in listening order, with labels and global
    /// timings, used only by the player shell.
    pub fn narration_files(&self, book_id: i64) -> ApiResult<Vec<NarrationFile>> {
        self.service
            .narration_files(book_id)
            .map_err(ApiError::from)
    }

    /// Record a listening tick, keeping the reader's page untouched.
    pub fn record_listening(
        &self,
        book_id: i64,
        position_ms: i64,
        duration_ms: i64,
    ) -> ApiResult<ReadingStatus> {
        self.service
            .record_listening(book_id, position_ms, duration_ms)
            .map_err(ApiError::from)
    }

    /// The narration reached its real end: mark the Book finished.
    pub fn finish_listening(&self, book_id: i64, position_ms: i64) -> ApiResult<()> {
        self.service
            .finish_listening(book_id, position_ms)
            .map_err(ApiError::from)
    }
}

/// Turn an info hash or a magnet link into a queued torrent download.
pub(super) async fn enqueue_torrent(api: &Api, link: &str) -> ApiResult<Download> {
    let hash = parse_infohash(link).map_err(ApiError::from)?;
    // Only a magnet the person pasted can be a fallback: the app never builds
    // one from a bare hash (ADR 0010).
    let magnet = crate::acquisition::torrent::is_magnet(link).then(|| link.trim().to_owned());
    let title = match api.torrent.fetch(&hash).await {
        Ok(meta) => {
            if !meta.is_audio() {
                return Err(ApiError::from(Error::DownloadInvalidBook));
            }
            meta.name
        }
        Err(error) => {
            let Some(magnet) = magnet.as_deref() else {
                return Err(ApiError::from(error));
            };
            // The cache is best effort. The magnet's hash and trackers are on
            // the row, so the engine can resolve the file list from the swarm;
            // the failure is recorded here and costs the row nothing.
            log_event(
                Level::Warn,
                "torrent.cache",
                &format!(
                    "torrent {hash}: the .torrent cache refused ({error}); queuing the magnet so the swarm can resolve the file list"
                ),
            );
            crate::acquisition::torrent::magnet_title(magnet)
                .unwrap_or_else(|| format!("Torrent {}", &hash[..hash.len().min(8)]))
        }
    };
    let mut mirror_urls = vec![api.torrent.cache_url(&hash)];
    mirror_urls.extend(magnet);
    let request = DownloadRequest {
        md5: format!("torrent:{hash}"),
        title,
        authors: Vec::new(),
        year: None,
        format: BookFormat::Audio,
        source: "torrent".to_owned(),
        mirror_urls,
        cover_url: None,
    };
    api.downloads.enqueue(request).map_err(ApiError::from)
}

pub(super) async fn search_audio(api: &Api, query: SearchQuery) -> ApiResult<SearchPage> {
    query.validate().map_err(ApiError::from)?;
    let bay = crate::acquisition::audiobookbay::shared();
    let (archive, ipaudio, bay) = match bay {
        Some(provider) => {
            let (archive, ipaudio, bay) = tokio::join!(
                api.archive.search(&query),
                api.ipaudio.search(&query),
                provider.search(&query)
            );
            (archive, ipaudio, Some(bay))
        }
        None => {
            let (archive, ipaudio) =
                tokio::join!(api.archive.search(&query), api.ipaudio.search(&query));
            (archive, ipaudio, None)
        }
    };

    let mut outcomes: Vec<(&str, &str, std::result::Result<SearchPage, ApiError>)> = vec![
        (
            crate::acquisition::archive::PROVIDER_ID,
            crate::acquisition::archive::PROVIDER_LABEL,
            archive.map_err(ApiError::from),
        ),
        (
            crate::acquisition::ipaudio::PROVIDER_ID,
            crate::acquisition::ipaudio::PROVIDER_LABEL,
            ipaudio.map_err(ApiError::from),
        ),
    ];
    let bay_installed = bay.is_some();
    if let Some(result) = bay {
        outcomes.push((
            crate::acquisition::audiobookbay::PROVIDER_ID,
            crate::acquisition::audiobookbay::PROVIDER_LABEL,
            result.map_err(ApiError::from),
        ));
    }

    let mut reports = Vec::with_capacity(outcomes.len() + usize::from(!bay_installed));
    let mut pages = Vec::new();
    let mut first_error: Option<ApiError> = None;
    for (id, label, result) in outcomes {
        match result {
            Ok(page) => {
                reports.push(SourceReport {
                    id: id.to_owned(),
                    label: label.to_owned(),
                    state: SourceReportState::Ok,
                    count: page.results.len(),
                    error: None,
                    ignored: crate::acquisition::ignored_fields(id, &query),
                });
                pages.push(page);
            }
            Err(error) => {
                reports.push(SourceReport {
                    id: id.to_owned(),
                    label: label.to_owned(),
                    state: SourceReportState::Failed,
                    count: 0,
                    error: Some(error.message.clone()),
                    ignored: crate::acquisition::ignored_fields(id, &query),
                });
                first_error.get_or_insert(error);
            }
        }
    }
    if !bay_installed {
        // The compiled audio fan-out exists, but no provider is installed in
        // this process. Say so instead of pretending the source answered.
        reports.push(SourceReport {
            id: crate::acquisition::audiobookbay::PROVIDER_ID.to_owned(),
            label: crate::acquisition::audiobookbay::PROVIDER_LABEL.to_owned(),
            state: SourceReportState::Skipped,
            count: 0,
            error: None,
            ignored: crate::acquisition::ignored_fields(
                crate::acquisition::audiobookbay::PROVIDER_ID,
                &query,
            ),
        });
    }

    let Some(mut merged) = pages.first().cloned() else {
        return Err(first_error.unwrap_or(ApiError {
            code: "audio_source_unavailable",
            message: "Every audiobook source refused or timed out. Try again in a moment."
                .to_owned(),
        }));
    };
    pages.remove(0);
    for page in pages {
        merged.results.extend(page.results);
        merged.total = merged.total.saturating_add(page.total);
        merged.total_is_exact = false;
        merged.on_page_before_filters = merged
            .on_page_before_filters
            .saturating_add(page.on_page_before_filters);
        merged.rows_returned = merged.rows_returned.max(page.rows_returned);
        merged.unsupported_rows = merged
            .unsupported_rows
            .saturating_add(page.unsupported_rows);
        merged.filters_applied = merged.filters_applied || page.filters_applied;
        merged.source_mirror = format!("{} and {}", merged.source_mirror, page.source_mirror);
    }
    rank_results(&mut merged.results, &query);
    merged.sources = reports;
    Ok(merged)
}

/// Merge a text page and an audio page for a `Both` search.
pub(super) fn merge_pages(
    mut text: SearchPage,
    audio: SearchPage,
    query: &SearchQuery,
) -> SearchPage {
    text.results.extend(audio.results);
    text.total = text.total.saturating_add(audio.total);
    text.total_is_exact = false;
    text.on_page_before_filters = text
        .on_page_before_filters
        .saturating_add(audio.on_page_before_filters);
    text.rows_returned = text.rows_returned.max(audio.rows_returned);
    text.unsupported_rows = text.unsupported_rows.saturating_add(audio.unsupported_rows);
    text.filters_applied = text.filters_applied || audio.filters_applied;
    text.source_mirror = format!("{} and {}", text.source_mirror, audio.source_mirror);
    text.sources.extend(audio.sources);
    rank_results(&mut text.results, query);
    text
}
