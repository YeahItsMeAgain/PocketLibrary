//! Audio search and the torrent queue entry point.
//!
//! The two audio catalogues run only when a search asks for audio. A torrent is
//! queued by hash; its `.torrent` is fetched before a row exists so the queue can
//! show the real name and the failure happens up front.

use crate::acquisition::torrent::parse_infohash;
use crate::acquisition::{SearchPage, SearchQuery, SourceReport, SourceReportState, rank_results};
use crate::error::{ApiError, ApiResult, Error};
use crate::models::{BookFormat, Download, DownloadRequest};

use super::Api;

/// Turn an info hash or a magnet link into a queued torrent download.
pub(super) async fn enqueue_torrent(api: &Api, link: &str) -> ApiResult<Download> {
    let hash = parse_infohash(link).map_err(ApiError::from)?;
    let meta = api.torrent.fetch(&hash).await.map_err(ApiError::from)?;
    if !meta.is_audio() {
        return Err(ApiError::from(Error::DownloadInvalidBook));
    }
    let request = DownloadRequest {
        md5: format!("torrent:{hash}"),
        title: meta.name,
        authors: Vec::new(),
        year: None,
        format: BookFormat::Audio,
        source: "torrent".to_owned(),
        mirror_urls: vec![api.torrent.cache_url(&hash)],
    };
    api.downloads.enqueue(request).map_err(ApiError::from)
}

pub(super) async fn search_audio(api: &Api, query: SearchQuery) -> ApiResult<SearchPage> {
    query.validate().map_err(ApiError::from)?;
    let (archive, ipaudio) = tokio::join!(api.archive.search(&query), api.ipaudio.search(&query));

    let mut reports = Vec::with_capacity(2);
    let mut archive_error: Option<ApiError> = None;
    let archive_page = match archive {
        Ok(page) => {
            reports.push(SourceReport {
                id: crate::acquisition::archive::PROVIDER_ID.to_owned(),
                label: crate::acquisition::archive::PROVIDER_LABEL.to_owned(),
                state: SourceReportState::Ok,
                count: page.results.len(),
                error: None,
                ignored: crate::acquisition::ignored_fields(
                    crate::acquisition::archive::PROVIDER_ID,
                    &query,
                ),
            });
            Some(page)
        }
        Err(error) => {
            let error = ApiError::from(error);
            reports.push(SourceReport {
                id: crate::acquisition::archive::PROVIDER_ID.to_owned(),
                label: crate::acquisition::archive::PROVIDER_LABEL.to_owned(),
                state: SourceReportState::Failed,
                count: 0,
                error: Some(error.message.clone()),
                ignored: crate::acquisition::ignored_fields(
                    crate::acquisition::archive::PROVIDER_ID,
                    &query,
                ),
            });
            archive_error = Some(error);
            None
        }
    };

    let ipaudio_page = match ipaudio {
        Ok(page) => {
            reports.push(SourceReport {
                id: crate::acquisition::ipaudio::PROVIDER_ID.to_owned(),
                label: crate::acquisition::ipaudio::PROVIDER_LABEL.to_owned(),
                state: SourceReportState::Ok,
                count: page.results.len(),
                error: None,
                ignored: crate::acquisition::ignored_fields(
                    crate::acquisition::ipaudio::PROVIDER_ID,
                    &query,
                ),
            });
            Some(page)
        }
        Err(error) => {
            let error = ApiError::from(error);
            reports.push(SourceReport {
                id: crate::acquisition::ipaudio::PROVIDER_ID.to_owned(),
                label: crate::acquisition::ipaudio::PROVIDER_LABEL.to_owned(),
                state: SourceReportState::Failed,
                count: 0,
                error: Some(error.message.clone()),
                ignored: crate::acquisition::ignored_fields(
                    crate::acquisition::ipaudio::PROVIDER_ID,
                    &query,
                ),
            });
            None
        }
    };

    match (archive_page, ipaudio_page) {
        (Some(mut archive), Some(ipaudio)) => {
            archive.results.extend(ipaudio.results);
            archive.total = archive.total.saturating_add(ipaudio.total);
            archive.total_is_exact = false;
            archive.on_page_before_filters = archive
                .on_page_before_filters
                .saturating_add(ipaudio.on_page_before_filters);
            archive.rows_returned = archive.rows_returned.max(ipaudio.rows_returned);
            archive.filters_applied = archive.filters_applied || ipaudio.filters_applied;
            archive.source_mirror =
                format!("{} and {}", archive.source_mirror, ipaudio.source_mirror);
            rank_results(&mut archive.results, &query);
            archive.sources = reports;
            Ok(archive)
        }
        (Some(mut archive), None) => {
            archive.sources = reports;
            Ok(archive)
        }
        (None, Some(mut ipaudio)) => {
            ipaudio.sources = reports;
            Ok(ipaudio)
        }
        (None, None) => Err(archive_error.unwrap_or(ApiError {
            code: "audio_source_unavailable",
            message: "Every audiobook source refused or timed out. Try again in a moment."
                .to_owned(),
        })),
    }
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
