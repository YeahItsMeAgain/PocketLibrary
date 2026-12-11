use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use futures_util::StreamExt as _;

use crate::asset_copy;

use super::staging::part_path;
use super::storage::{check_storage, required_bytes};

/// A streamed pack download body. Errors are already-contextualised strings.
pub(crate) type PackStream =
    Pin<Box<dyn futures_util::Stream<Item = Result<Vec<u8>, String>> + Send>>;

/// The HTTP seam the fetcher runs over, so tests can script status codes and
/// chunks without a network — the same injected-seam style as
/// `asset_copy::AssetSource`. `range_from` is `Some(offset)` only for a
/// resume request; the transport answers with the status actually received
/// (206 for a partial body, 200 when a server ignores the range).
pub(crate) trait PackTransport: Send + Sync {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> Pin<Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>>;
}

/// The real transport: the download client the alignment bundle already used,
/// shared unchanged (identity encoding, bounded redirects, long timeout).
pub(crate) struct WreqTransport {
    client: wreq::Client,
}

impl WreqTransport {
    pub(crate) fn new() -> Result<Self, String> {
        let client = wreq::Client::builder()
            .http1_only()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(600))
            .redirect(wreq::redirect::Policy::limited(8))
            .build()
            .map_err(|error| format!("build download client: {error}"))?;
        Ok(Self { client })
    }
}

impl PackTransport for WreqTransport {
    fn fetch<'a>(
        &'a self,
        url: &'a str,
        range_from: Option<u64>,
    ) -> Pin<Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>>
    {
        Box::pin(async move {
            let url = url.to_owned();
            let mut request = self
                .client
                .get(&url)
                .header(wreq::header::ACCEPT_ENCODING, "identity");
            if let Some(from) = range_from.filter(|from| *from > 0) {
                request = request.header(wreq::header::RANGE, format!("bytes={from}-"));
            }
            let response = request
                .send()
                .await
                .map_err(|error| format!("download {url}: {error}"))?;
            let status = response.status().as_u16();
            let label = url.clone();
            let stream = response.bytes_stream().map(move |chunk| {
                chunk
                    .map(|bytes| bytes.to_vec())
                    .map_err(|error| format!("download {label}: {error}"))
            });
            let stream: PackStream = Box::pin(stream);
            Ok((status, stream))
        })
    }
}

enum FetchFailure {
    /// The bytes arrived complete but not identical to the pinned hash.
    HashMismatch(String),
    /// Anything else (network, short read, cancel, status): `.part` is kept.
    Other(String),
}

/// Download one file to its hash-keyed `.part`, resuming by Range when a
/// usable `.part` is already there. A Range-ignoring server (200 instead of
/// 206) restarts the file from zero rather than appending the whole body to
/// the partial one. Progress is reported as `already_done + part bytes`.
/// Cancellation keeps the `.part` for a later resume.
///
/// Hash mismatch is the one failure that does not keep the `.part`: the
/// corrupt bytes are deleted and the download retried exactly once, then a
/// retryable error is surfaced. A corrupted source is therefore never
/// adopted.
pub(crate) async fn fetch_file_with_retry<T: PackTransport + ?Sized>(
    transport: &T,
    label: &str,
    url: &str,
    part: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    already_done: u64,
) -> Result<(), String> {
    let mut attempt = 0u32;
    loop {
        attempt += 1;
        match fetch_once(
            transport,
            label,
            url,
            part,
            expected_bytes,
            expected_sha256,
            cancel,
            progress,
            already_done,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(FetchFailure::Other(message)) => return Err(message),
            Err(FetchFailure::HashMismatch(message)) => {
                let _ = fs::remove_file(part);
                if attempt >= 2 {
                    return Err(format!(
                        "{message}; the downloaded bytes did not match their pinned hash \
                         after one retry — please try downloading again"
                    ));
                }
            }
        }
    }
}

async fn fetch_once<T: PackTransport + ?Sized>(
    transport: &T,
    label: &str,
    url: &str,
    part: &Path,
    expected_bytes: u64,
    expected_sha256: &str,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    already_done: u64,
) -> Result<(), FetchFailure> {
    let mut existing = fs::metadata(part).map(|meta| meta.len()).unwrap_or(0);
    if existing > expected_bytes {
        let _ = fs::remove_file(part);
        existing = 0;
    }
    if existing == expected_bytes && existing > 0 {
        // A complete `.part` from an interrupted run: trust it only if it
        // verifies, otherwise it enters the delete-and-retry-once path.
        return match asset_copy::verify_file(part, expected_bytes, expected_sha256) {
            Ok(()) => {
                progress.store(already_done.saturating_add(existing), Ordering::SeqCst);
                Ok(())
            }
            Err(error) => Err(FetchFailure::HashMismatch(error)),
        };
    }

    let range_from = (existing > 0).then_some(existing);
    let (status, mut stream) = transport
        .fetch(url, range_from)
        .await
        .map_err(FetchFailure::Other)?;
    let mut restart = false;
    match status {
        206 => {}
        200..=299 => {
            // The server ignored the range: restart honestly from zero.
            restart = existing > 0;
        }
        _ => {
            return Err(FetchFailure::Other(format!(
                "download {label} answered {status}"
            )));
        }
    }

    let mut options = fs::OpenOptions::new();
    options.create(true);
    if restart || existing == 0 {
        options.write(true).truncate(true);
    } else {
        options.append(true);
    }
    let mut out = options
        .open(part)
        .map_err(|error| FetchFailure::Other(format!("open {}: {error}", part.display())))?;
    if restart {
        existing = 0;
    }
    progress.store(already_done.saturating_add(existing), Ordering::SeqCst);

    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::SeqCst) {
            return Err(FetchFailure::Other("cancelled".to_owned()));
        }
        let chunk = chunk.map_err(FetchFailure::Other)?;
        out.write_all(&chunk)
            .map_err(|error| FetchFailure::Other(format!("write {}: {error}", part.display())))?;
        existing = existing.saturating_add(chunk.len() as u64);
        progress.store(already_done.saturating_add(existing), Ordering::SeqCst);
    }
    out.flush()
        .map_err(|error| FetchFailure::Other(format!("flush {}: {error}", part.display())))?;

    if existing != expected_bytes {
        return Err(FetchFailure::Other(format!(
            "{label} ended at {existing} bytes, expected {expected_bytes}"
        )));
    }
    match asset_copy::verify_file(part, expected_bytes, expected_sha256) {
        Ok(()) => Ok(()),
        Err(error) if error.contains("sha256 mismatch") => Err(FetchFailure::HashMismatch(error)),
        Err(error) => Err(FetchFailure::Other(error)),
    }
}

/// Guard, then fetch one file into its hash-keyed `.part` inside `staging`,
/// returning the `.part` path. The guard runs before the staging directory
/// or `.part` is created, so a refused download leaves nothing behind.
/// `available` is the injected free-space answer (see `available_bytes`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn download_part<T: PackTransport + ?Sized>(
    transport: &T,
    label: &str,
    url: &str,
    staging: &Path,
    local_name: &str,
    expected_bytes: u64,
    expected_sha256: &str,
    installed_bytes: u64,
    incoming_bytes: u64,
    available: Option<u64>,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    already_done: u64,
) -> Result<PathBuf, String> {
    check_storage(available, required_bytes(installed_bytes, incoming_bytes))?;
    fs::create_dir_all(staging)
        .map_err(|error| format!("create {}: {error}", staging.display()))?;
    let part = part_path(staging, local_name, expected_sha256);
    fetch_file_with_retry(
        transport,
        label,
        url,
        &part,
        expected_bytes,
        expected_sha256,
        cancel,
        progress,
        already_done,
    )
    .await?;
    Ok(part)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use crate::packs::STORAGE_HEADROOM;

    use std::collections::VecDeque;
    use std::pin::Pin as StdPin;

    struct FakeResponse {
        status: u16,
        chunks: Vec<Result<Vec<u8>, String>>,
    }

    /// Scripted transport: records every range request and plays back the
    /// queued responses in order.
    struct FakeTransport {
        responses: Mutex<VecDeque<FakeResponse>>,
        requests: Mutex<Vec<Option<u64>>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<FakeResponse>) -> Self {
            Self {
                responses: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<Option<u64>> {
            self.requests.lock().expect("requests").clone()
        }
    }

    impl PackTransport for FakeTransport {
        fn fetch<'a>(
            &'a self,
            _url: &'a str,
            range_from: Option<u64>,
        ) -> StdPin<
            Box<dyn std::future::Future<Output = Result<(u16, PackStream), String>> + Send + 'a>,
        > {
            self.requests.lock().expect("requests").push(range_from);
            let response = self
                .responses
                .lock()
                .expect("responses")
                .pop_front()
                .expect("fake transport ran out of scripted responses");
            Box::pin(async move {
                let stream: PackStream = Box::pin(futures_util::stream::iter(response.chunks));
                Ok((response.status, stream))
            })
        }
    }

    const CONTENT: &[u8] = b"0123456789abcdef";
    const WRONG: &[u8] = b"0123456789abcdeX";

    fn fetch(
        transport: &FakeTransport,
        part: &Path,
        cancel: &AtomicBool,
        progress: &AtomicU64,
    ) -> Result<(), String> {
        let sha = asset_copy::sha256_hex(CONTENT);
        tauri::async_runtime::block_on(fetch_file_with_retry(
            transport,
            "model",
            "https://example.test/model",
            part,
            CONTENT.len() as u64,
            &sha,
            cancel,
            progress,
            0,
        ))
    }

    #[test]
    fn fetcher_resumes_a_part_by_range_and_reports_progress() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, &CONTENT[..6]).expect("partial part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 206,
            chunks: vec![Ok(CONTENT[6..10].to_vec()), Ok(CONTENT[10..].to_vec())],
        }]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("resume");

        assert_eq!(transport.requests(), vec![Some(6)]);
        assert_eq!(fs::read(&part).unwrap(), CONTENT);
        assert_eq!(progress.load(Ordering::SeqCst), CONTENT.len() as u64);
    }

    #[test]
    fn fetcher_restarts_when_the_server_ignores_the_range() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, b"XXXXXX").expect("stale part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 200,
            chunks: vec![Ok(CONTENT.to_vec())],
        }]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("restart from zero");

        assert_eq!(transport.requests(), vec![Some(6)]);
        assert_eq!(
            fs::read(&part).unwrap(),
            CONTENT,
            "the whole body replaces the partial file instead of appending"
        );
    }

    #[test]
    fn a_complete_part_is_reused_without_network_only_when_it_verifies() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, CONTENT).expect("complete part");
        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("verified part reused");
        assert!(transport.requests().is_empty(), "no request was made");
    }

    #[test]
    fn hash_mismatch_deletes_the_part_and_retries_once() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        let transport = FakeTransport::new(vec![
            FakeResponse {
                status: 200,
                chunks: vec![Ok(WRONG.to_vec())],
            },
            FakeResponse {
                status: 200,
                chunks: vec![Ok(CONTENT[..8].to_vec()), Ok(CONTENT[8..].to_vec())],
            },
        ]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        fetch(&transport, &part, &cancel, &progress).expect("retry succeeds");

        assert_eq!(
            transport.requests(),
            vec![None, None],
            "the retry starts fresh because the corrupt part was deleted"
        );
        assert_eq!(fs::read(&part).unwrap(), CONTENT);
    }

    #[test]
    fn hash_mismatch_twice_surfaces_a_retryable_error_and_keeps_nothing() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        let transport = FakeTransport::new(vec![
            FakeResponse {
                status: 200,
                chunks: vec![Ok(WRONG.to_vec())],
            },
            FakeResponse {
                status: 200,
                chunks: vec![Ok(b"fedcba9876543210".to_vec())],
            },
        ]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = fetch(&transport, &part, &cancel, &progress)
            .expect_err("a corrupted source is never adopted");
        assert!(error.contains("pinned hash"), "unexpected error: {error}");
        assert!(
            error.contains("try downloading again"),
            "error must be retryable: {error}"
        );
        assert_eq!(transport.requests().len(), 2, "exactly one retry");
        assert!(!part.exists(), "the corrupt part was deleted");
    }

    #[test]
    fn cancel_keeps_the_part_for_a_later_resume() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        fs::write(&part, &CONTENT[..6]).expect("partial part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 206,
            chunks: vec![Ok(CONTENT[6..].to_vec())],
        }]);
        let cancel = AtomicBool::new(true);
        let progress = AtomicU64::new(0);

        let error = fetch(&transport, &part, &cancel, &progress).expect_err("cancelled");
        assert_eq!(error, "cancelled");
        assert_eq!(fs::read(&part).unwrap(), CONTENT[..6]);
    }

    #[test]
    fn a_short_read_keeps_the_part_so_the_next_attempt_resumes() {
        let temp = tempfile::tempdir().expect("tempdir");
        let part = temp.path().join("model.part");
        let transport = FakeTransport::new(vec![FakeResponse {
            status: 200,
            chunks: vec![Ok(CONTENT[..8].to_vec())],
        }]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);

        let error = fetch(&transport, &part, &cancel, &progress).expect_err("short read");
        assert!(
            error.contains("ended at 8 bytes"),
            "unexpected error: {error}"
        );
        assert_eq!(fs::read(&part).unwrap(), CONTENT[..8]);
    }

    #[test]
    fn the_storage_guard_refuses_before_the_part_grows() {
        let temp = tempfile::tempdir().expect("tempdir");
        let staging = temp.path().join("staging");
        let transport = FakeTransport::new(vec![]);
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let sha = asset_copy::sha256_hex(CONTENT);

        let error = tauri::async_runtime::block_on(download_part(
            &transport,
            "model",
            "https://example.test/model",
            &staging,
            "model.onnx",
            CONTENT.len() as u64,
            &sha,
            100,
            61,
            Some(100 + STORAGE_HEADROOM),
            &cancel,
            &progress,
            0,
        ))
        .expect_err("room for only part of the pack must be refused");
        assert!(error.contains("MB free"), "unexpected error: {error}");
        assert!(transport.requests().is_empty(), "no request was made");
        assert!(
            !staging.exists(),
            "not even the staging directory was created"
        );
    }
}
