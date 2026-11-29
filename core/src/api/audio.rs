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
