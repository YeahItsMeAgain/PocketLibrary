//! Memory of the World through the real download queue.
//!
//! The provider's search, mapping and covers are covered by `tests/motw.rs`.
//! This file covers the one path that was merged unverified: a MOTW row chosen
//! from search, enqueued through [`Api::enqueue_download`] exactly as the UI
//! does, and fetched by the download queue into a sink.
//!
//! The offline tests point the provider and the queue at a local fake host and
//! never touch the internet. The `#[ignore]`d tests are the live harness:
//!
//! ```text
//! cargo test --manifest-path core/Cargo.toml --test motw_download -- --ignored --nocapture
//! ```
//!
//! They make one search and one file request per book against
//! `library.memoryoftheworld.org`, with the provider's honest User-Agent, and
//! keep the landed bytes under `.scratch/motw-dl/downloads/` so `unzip -l` and
//! `pdfinfo` can inspect them.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use pocketlibrary_core::{
    Api, BookFormat, Download, DownloadPhase, DownloadRequest, DownloadSink, DownloadState, Error,
    LibgenProvider, LibgenResult, MirrorLink, MotwProvider, SearchQuery,
};
use tempfile::TempDir;

const EPUB: &[u8] = include_bytes!("../../test-assets/sample.epub");
const PDF: &[u8] = include_bytes!("../../test-assets/sample.pdf");
const MOTW_HOST: &str = "library.memoryoftheworld.org";

#[derive(Clone, Debug)]
struct TestRequest {
    request_line: String,
    path: String,
    headers: HashMap<String, String>,
}

impl TestRequest {
    fn range(&self) -> Option<&str> {
        self.headers.get("range").map(String::as_str)
    }
}

#[derive(Clone)]
struct Reply {
    status: u16,
    reason: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// A different Content-Length than the body's, to model a cut-off transfer.
    declared_length: Option<usize>,
    /// Slices the body so progress moves in visible steps.
    chunks: usize,
    chunk_delay_ms: u64,
    body_delay_ms: u64,
}

impl Reply {
    fn new(status: u16, reason: &'static str, content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            reason,
            headers: vec![("Content-Type".into(), content_type.into())],
            body,
            declared_length: None,
            chunks: 0,
            chunk_delay_ms: 0,
            body_delay_ms: 0,
        }
    }

    fn json(body: String) -> Self {
        Self::new(200, "OK", "application/json", body.into_bytes())
    }

    fn file(content_type: &str, body: &[u8]) -> Self {
        Self::new(200, "OK", content_type, body.to_vec())
    }

    fn file_in_steps(content_type: &str, body: &[u8]) -> Self {
        Self {
            chunks: 8,
            chunk_delay_ms: 30,
            body_delay_ms: 60,
            ..Self::file(content_type, body)
        }
    }

    fn truncated(content_type: &str, body: &[u8], declared: usize) -> Self {
        Self {
            declared_length: Some(declared),
            ..Self::file(content_type, body)
        }
    }

    fn partial(content_type: &str, body: &[u8], start: usize, total: usize) -> Self {
        let end = start + body.len() - 1;
        let mut reply = Self::new(206, "Partial Content", content_type, body.to_vec());
        reply.headers.push((
            "Content-Range".into(),
            format!("bytes {start}-{end}/{total}"),
        ));
        reply
    }
}

struct TestServer {
    base: String,
    requests: Arc<Mutex<Vec<TestRequest>>>,
}

impl TestServer {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(TestRequest) -> Reply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake host");
        let port = listener.local_addr().expect("address").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        let handler = Arc::new(handler);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                let seen = Arc::clone(&seen);
                let handler = Arc::clone(&handler);
                thread::spawn(move || handle(stream, handler, seen));
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            requests,
        }
    }

    fn host(&self) -> &str {
        self.base.trim_start_matches("http://")
    }

    fn requests(&self) -> Vec<TestRequest> {
        self.requests.lock().expect("requests").clone()
    }

    fn paths(&self) -> Vec<String> {
        self.requests()
            .into_iter()
            .map(|request| request.path)
            .collect()
    }
}

fn handle(
    mut stream: TcpStream,
    handler: Arc<dyn Fn(TestRequest) -> Reply + Send + Sync>,
    seen: Arc<Mutex<Vec<TestRequest>>>,
) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    }
    let text = String::from_utf8_lossy(&buffer).into_owned();
    let mut lines = text.lines();
    let request_line = lines.next().unwrap_or_default().to_owned();
    let path = request_line
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let request = TestRequest {
        request_line,
        path,
        headers,
    };
    seen.lock().expect("requests").push(request.clone());

    let reply = handler(request);
    let length = reply.declared_length.unwrap_or(reply.body.len());
    let mut response = format!("HTTP/1.1 {} {}\r\n", reply.status, reply.reason);
    response.push_str(&format!("Content-Length: {length}\r\n"));
    response.push_str("Accept-Ranges: bytes\r\nConnection: close\r\n");
    for (name, value) in reply.headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
    if reply.body_delay_ms > 0 {
        thread::sleep(Duration::from_millis(reply.body_delay_ms));
    }
    let steps = reply.chunks.max(1);
    let step = reply.body.len().div_ceil(steps).max(1);
    for part in reply.body.chunks(step) {
        let _ = stream.write_all(part);
        let _ = stream.flush();
        if reply.chunk_delay_ms > 0 {
            thread::sleep(Duration::from_millis(reply.chunk_delay_ms));
        }
    }
}

#[derive(Default)]
struct FakeSink {
    files: Mutex<HashMap<String, Vec<u8>>>,
}

impl FakeSink {
    fn file(&self, name: &str) -> Option<Vec<u8>> {
        let files = self.files.lock().expect("files");
        files.get(name).cloned().or_else(|| {
            files
                .iter()
                .find(|(path, _)| path.rsplit_once('/').is_some_and(|(_, leaf)| leaf == name))
                .map(|(_, bytes)| bytes.clone())
        })
    }

    fn is_empty(&self) -> bool {
        self.files.lock().expect("files").is_empty()
    }
}

impl DownloadSink for FakeSink {
    fn list_root(&self) -> pocketlibrary_core::Result<Vec<String>> {
        Ok(self
            .files
            .lock()
            .expect("files")
            .keys()
            .filter(|name| !name.contains('/'))
            .cloned()
            .collect())
    }

    fn list_dir(&self, dir: &str) -> pocketlibrary_core::Result<Vec<String>> {
        Ok(self
            .files
            .lock()
            .expect("files")
            .keys()
            .filter_map(|name| {
                let (parent, leaf) = name.rsplit_once('/').unwrap_or(("", name));
                (parent == dir).then(|| leaf.to_owned())
            })
            .collect())
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> pocketlibrary_core::Result<()> {
        self.files
            .lock()
            .expect("files")
            .insert(name.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn write_file_from_path(&self, name: &str, source: &Path) -> pocketlibrary_core::Result<()> {
        let mut bytes = Vec::new();
        pocketlibrary_core::copy_in_chunks(source, |chunk| {
            bytes.extend_from_slice(chunk);
            Ok(())
        })?;
        self.write_file(name, &bytes)
    }
}

fn database() -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("library.db");
    (dir, path)
}

fn dead_libgen() -> LibgenProvider {
    LibgenProvider::with_mirrors(vec!["http://127.0.0.1:1".into()]).expect("libgen provider")
}

fn api_with_motw(path: &Path, motw: MotwProvider) -> Api {
    let api = Api::open_with_search_and_motw(path, dead_libgen(), motw).expect("api");
    api.set_motw_enabled(true).expect("enable motw");
    api
}

fn format_of(extension: &str) -> BookFormat {
    match extension {
        "epub" => BookFormat::Epub,
        "pdf" => BookFormat::Pdf,
        other => panic!("unsupported format {other}"),
    }
}

fn format_label(format: BookFormat) -> &'static str {
    match format {
        BookFormat::Epub => "EPUB",
        BookFormat::Pdf => "PDF",
        BookFormat::Audio => unreachable!("this source does not serve audio"),
    }
}

/// The same envelope `src/search/SearchView.tsx` builds: prefer `ads.php`
/// mirrors, otherwise send every mirror the result printed.
fn request_for(row: &LibgenResult) -> DownloadRequest {
    let ads: Vec<String> = row
        .mirrors
        .iter()
        .filter(|link| link.url.contains("ads.php"))
        .map(|link| link.url.clone())
        .collect();
    DownloadRequest {
        md5: row.md5.clone(),
        title: row.title.clone(),
        authors: row.authors.clone(),
        year: row.year,
        format: format_of(&row.extension),
        source: row.source.clone(),
        mirror_urls: if ads.is_empty() {
            row.mirrors.iter().map(|link| link.url.clone()).collect()
        } else {
            ads
        },
        cover_url: None,
    }
}

fn download_by_id(api: &Api, id: i64) -> Download {
    let mut downloads = api.list_downloads().expect("list");
    let index = downloads
        .iter()
        .position(|download| download.id == id)
        .expect("download row");
    downloads.remove(index)
}

fn run(api: &Api, sink: &dyn DownloadSink) {
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(api.process_downloads(sink))
        .expect("process queue");
}

/// One book with both supported formats, as the host's JSON would answer it.
fn search_json(epub_size: usize, pdf_size: usize) -> String {
    format!(
        r#"{{"_items":[{{
          "_id":"7874cd8b-de8b-5995-a622-7c3970bd4d2c",
          "title":"Orwell and Empire",
          "authors":["Douglas Kerr"],
          "publisher":"Edinburgh University Press",
          "pubdate":"2022-03-01T05:00:00Z",
          "languages":["eng"],
          "library_url":"/files/test/",
          "cover_url":null,
          "formats":[
            {{"format":"epub","dir_path":"Douglas Kerr/Orwell and Empire (4184)/",
              "file_name":"Orwell and Empire - Douglas Kerr.epub","size":{epub_size}}},
            {{"format":"pdf","dir_path":"Douglas Kerr/Orwell and Empire (4184)/",
              "file_name":"Orwell and Empire - Douglas Kerr.pdf","size":{pdf_size}}}
          ]
        }}],"_meta":{{"total":1,"page":1,"max_results":25}}}}"#
    )
}

fn fake_motw(server: &TestServer) -> MotwProvider {
    MotwProvider::with_base(server.base.clone()).expect("motw provider")
}

fn is_search(path: &str) -> bool {
    path.starts_with("/search/")
}

fn is_epub(path: &str) -> bool {
    path.ends_with(".epub")
}

fn is_pdf(path: &str) -> bool {
    path.ends_with(".pdf")
}

#[derive(Debug)]
struct Sample {
    at: Duration,
    phase: Option<DownloadPhase>,
    bytes: u64,
    total: Option<u64>,
}

/// Poll one row the way the UI polls it.
fn watch(api: &Api, id: i64) -> Vec<Sample> {
    watch_rows(api, &[id]).remove(&id).expect("samples")
}

/// Poll several rows together so a row that finishes early is not missed
/// while another row is being watched.
fn watch_rows(api: &Api, ids: &[i64]) -> HashMap<i64, Vec<Sample>> {
    let start = Instant::now();
    let mut samples: HashMap<i64, Vec<Sample>> = HashMap::new();
    loop {
        let rows = api.list_downloads().expect("list");
        let mut all_terminal = true;
        for id in ids {
            let row = rows
                .iter()
                .find(|download| download.id == *id)
                .expect("download row");
            all_terminal &= matches!(
                row.state,
                DownloadState::Completed | DownloadState::Failed | DownloadState::Cancelled
            );
            samples.entry(*id).or_default().push(Sample {
                at: start.elapsed(),
                phase: row.phase,
                bytes: row.bytes,
                total: row.total_bytes,
            });
        }
        if all_terminal {
            return samples;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn assert_progress(samples: &[Sample], total: u64) {
    let mut seen = 0u64;
    for sample in samples {
        assert!(
            sample.bytes >= seen,
            "progress went backwards: {seen} -> {} ({samples:?})",
            sample.bytes
        );
        seen = sample.bytes;
    }
    assert!(
        samples
            .iter()
            .any(|sample| sample.phase == Some(DownloadPhase::Downloading)),
        "the downloading phase was visible"
    );
    for sample in samples {
        if sample.phase == Some(DownloadPhase::Downloading) {
            assert_eq!(
                sample.total,
                Some(total),
                "the total is known before the body streams"
            );
            assert!(sample.bytes <= total);
        }
    }
}

// ---------------------------------------------------------------------------
// Offline: the queue itself
// ---------------------------------------------------------------------------

#[test]
fn a_motw_row_declares_a_direct_file_so_the_queue_fetches_it_without_an_ads_page() {
    let server = TestServer::start(|request| {
        if is_search(&request.path) {
            Reply::json(search_json(EPUB.len(), PDF.len()))
        } else if is_epub(&request.path) {
            Reply::file_in_steps("application/epub+zip", EPUB)
        } else {
            Reply::file_in_steps("application/pdf", PDF)
        }
    });
    let (_dir, path) = database();
    let api = Arc::new(api_with_motw(&path, fake_motw(&server)));
    let sink = Arc::new(FakeSink::default());

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(SearchQuery {
            title: "Orwell and Empire".into(),
            ..SearchQuery::default()
        }))
        .expect("search");
    assert_eq!(page.results.len(), 2, "one EPUB row and one PDF row");
    assert!(
        page.results.iter().all(|row| row.source == server.host()),
        "rows carry the fake host"
    );

    let ids: Vec<i64> = page
        .results
        .iter()
        .map(|row| api.enqueue_download(request_for(row)).expect("enqueue").id)
        .collect();

    let worker_api = Arc::clone(&api);
    let worker_sink = Arc::clone(&sink);
    let worker = thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .expect("runtime")
            .block_on(worker_api.process_downloads(&*worker_sink))
            .expect("process queue");
    });
    let samples = watch_rows(&api, &ids);
    worker.join().expect("worker");

    let downloads: Vec<Download> = ids.iter().map(|id| download_by_id(&api, *id)).collect();
    for download in &downloads {
        assert_eq!(
            download.state,
            DownloadState::Completed,
            "{}: {:?}",
            download.title,
            download.error
        );
        assert_eq!(download.phase, None);
        assert!(download.book_id.is_some());
        let expected = match download.format {
            BookFormat::Epub => EPUB,
            BookFormat::Pdf => PDF,
            BookFormat::Audio => unreachable!("this source does not serve audio"),
        };
        assert_eq!(download.bytes, expected.len() as u64);
        let name = download.filename.clone().expect("filename");
        let bytes = sink.file(&name).expect("landed bytes");
        assert_eq!(bytes, expected, "{name} holds the served bytes");
        assert_eq!(
            bytes.len() as u64,
            download.total_bytes.expect("declared total"),
            "size matches what the provider declared"
        );
    }
    for (id, download) in ids.iter().zip(&downloads) {
        let samples = samples.get(id).expect("samples");
        assert_progress(samples, download.bytes);
        assert!(
            samples.iter().any(|sample| sample.bytes > 0),
            "progress left zero: {samples:?}"
        );
    }

    // The regression this test locks in: a direct `/files/…` URL must be handed
    // straight to the file client. The old resolver fetched it with the page
    // client, looked for a `get.php` link in the book, and failed the row.
    let paths = server.paths();
    assert_eq!(
        paths.iter().filter(|path| is_search(path)).count(),
        1,
        "one search: {paths:?}"
    );
    assert_eq!(
        paths.iter().filter(|path| is_epub(path)).count(),
        1,
        "one EPUB file request, not a page fetch plus a file fetch: {paths:?}"
    );
    assert_eq!(
        paths.iter().filter(|path| is_pdf(path)).count(),
        1,
        "one PDF file request: {paths:?}"
    );
    assert!(
        paths
            .iter()
            .all(|path| !path.contains("ads.php") && !path.contains("get.php")),
        "no Libgen landing page is involved: {paths:?}"
    );
    for request in server
        .requests()
        .into_iter()
        .filter(|request| !is_search(&request.path))
    {
        assert!(
            request.request_line.ends_with("HTTP/1.1"),
            "the file client is HTTP/1.1: {}",
            request.request_line
        );
        assert_eq!(
            request.headers.get("accept-encoding").map(String::as_str),
            Some("identity"),
            "no transfer encoding that hides the true size"
        );
    }
}

#[test]
fn a_truncated_motw_file_is_detected_then_retry_resumes_with_range() {
    let server = TestServer::start(|request| {
        if let Some(range) = request.range() {
            let start = range
                .strip_prefix("bytes=")
                .and_then(|value| value.strip_suffix('-'))
                .and_then(|value| value.parse::<usize>().ok())
                .expect("range start");
            Reply::partial("application/epub+zip", &EPUB[start..], start, EPUB.len())
        } else {
            // Promise the full length, send the first 500 bytes, hang up.
            Reply::truncated("application/epub+zip", &EPUB[..500], EPUB.len())
        }
    });
    let (_dir, path) = database();
    let api = api_with_motw(&path, fake_motw(&server));
    let sink = FakeSink::default();
    let download = api
        .enqueue_download(request_for(&plain_row(
            "motw:truncated-case:epub",
            BookFormat::Epub,
            &format!("{}/files/test/book.epub", server.base),
        )))
        .expect("enqueue");
    run(&api, &sink);

    let failed = download_by_id(&api, download.id);
    assert_eq!(failed.state, DownloadState::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("truncated_file"));
    assert_eq!(failed.bytes, 500, "the resume point is kept");
    assert_eq!(failed.phase, None);
    assert!(failed.finished_at.is_some());
    assert!(
        sink.is_empty(),
        "a partial book is never written to the shelf"
    );

    api.retry_download(download.id).expect("retry");
    run(&api, &sink);

    let completed = download_by_id(&api, download.id);
    assert_eq!(
        completed.state,
        DownloadState::Completed,
        "{:?}",
        completed.error
    );
    assert_eq!(completed.bytes, EPUB.len() as u64);
    let name = completed.filename.clone().expect("filename");
    assert_eq!(sink.file(&name), Some(EPUB.to_vec()));
    assert!(
        server
            .requests()
            .iter()
            .any(|request| request.range() == Some("bytes=500-")),
        "the retry asked for the rest instead of starting over"
    );
}

#[test]
fn an_unreachable_motw_host_fails_the_row_with_a_typed_error() {
    let (_dir, path) = database();
    let api = api_with_motw(
        &path,
        MotwProvider::with_base("http://127.0.0.1:1").expect("motw provider"),
    );
    let sink = FakeSink::default();
    let download = api
        .enqueue_download(request_for(&plain_row(
            "motw:unreachable-case:epub",
            BookFormat::Epub,
            // Nothing listens on port 1.
            "http://127.0.0.1:1/files/test/book.epub",
        )))
        .expect("enqueue");
    run(&api, &sink);

    let failed = download_by_id(&api, download.id);
    assert_eq!(failed.state, DownloadState::Failed);
    assert_eq!(failed.error_code.as_deref(), Some("offline"));
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|message| message.contains("network is unavailable")),
        "{:?}",
        failed.error
    );
    assert!(failed.finished_at.is_some());
    assert!(sink.is_empty());
    assert_eq!(api.list_books().expect("books").len(), 0);
}

fn plain_row(md5: &str, format: BookFormat, url: &str) -> LibgenResult {
    LibgenResult {
        md5: md5.into(),
        title: "Orwell and Empire".into(),
        authors: vec!["Douglas Kerr".into()],
        publisher: None,
        year: Some(2022),
        language: None,
        pages: None,
        size_text: String::new(),
        size_bytes: Some(match format {
            BookFormat::Epub => EPUB.len() as u64,
            BookFormat::Pdf => PDF.len() as u64,
            BookFormat::Audio => unreachable!("this source does not serve audio"),
        }),
        extension: match format {
            BookFormat::Epub => "epub".into(),
            BookFormat::Pdf => "pdf".into(),
            BookFormat::Audio => unreachable!("this source does not serve audio"),
        },
        file_id: None,
        cover_url: None,
        source: MOTW_HOST.into(),
        mirrors: vec![MirrorLink {
            label: format!("Memory of the World ({})", format_label(format)),
            url: url.into(),
        }],
        ..LibgenResult::default()
    }
}

// ---------------------------------------------------------------------------
// Live: the production host, a handful of user-initiated requests
// ---------------------------------------------------------------------------

struct FileSink {
    dir: PathBuf,
}

impl FileSink {
    fn new(dir: PathBuf) -> Self {
        fs::create_dir_all(&dir).expect("landing directory");
        Self { dir }
    }
}

impl DownloadSink for FileSink {
    fn list_root(&self) -> pocketlibrary_core::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.dir).expect("read landing directory") {
            let entry = entry.expect("entry");
            if entry.file_type().expect("type").is_file()
                && let Some(name) = entry.file_name().to_str()
            {
                names.push(name.to_owned());
            }
        }
        Ok(names)
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> pocketlibrary_core::Result<()> {
        let target = self.dir.join(name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| Error::Io(std::io::Error::new(error.kind(), error.to_string())))?;
        }
        fs::write(&target, bytes)
            .map_err(|error| Error::Io(std::io::Error::new(error.kind(), error.to_string())))
    }

    fn write_file_from_path(&self, name: &str, source: &Path) -> pocketlibrary_core::Result<()> {
        // A live harness lands real books into a real folder; the kernel copy is
        // the same destination the SAF sink writes, without a whole-file Vec.
        let target = self.dir.join(name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| Error::Io(std::io::Error::new(error.kind(), error.to_string())))?;
        }
        fs::copy(source, &target)
            .map(|_| ())
            .map_err(|error| Error::Io(std::io::Error::new(error.kind(), error.to_string())))
    }
}

fn live_landing() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.scratch/motw-dl/downloads")
}

fn live_api(path: &Path) -> Api {
    api_with_motw(path, MotwProvider::new().expect("production motw"))
}

fn live_row(page: &pocketlibrary_core::SearchPage, extension: &str) -> LibgenResult {
    page.results
        .iter()
        .find(|row| row.source == MOTW_HOST && row.extension == extension)
        .unwrap_or_else(|| panic!("a live {extension} row"))
        .clone()
}

/// The production search picks one EPUB and one PDF, then both go through
/// `enqueue_download` + `process_downloads` with the real host.
///
/// Three requests total: one search, two files. The host's `robots.txt` is
/// `Disallow: /`; this is a user-initiated harness, not a crawl.
#[test]
#[ignore = "live network: one search and two user-initiated file downloads"]
fn live_motw_epub_and_pdf_download_through_the_queue() {
    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("library.db");
    let api = Arc::new(live_api(&path));
    let landing = live_landing();
    let sink = Arc::new(FileSink::new(landing.clone()));

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(SearchQuery {
            title: "Orwell and Empire".into(),
            ..SearchQuery::default()
        }))
        .expect("live search");
    let rows = [live_row(&page, "epub"), live_row(&page, "pdf")];

    for row in &rows {
        let queued = api.enqueue_download(request_for(row)).expect("enqueue");
        let worker_api = Arc::clone(&api);
        let worker_sink = Arc::clone(&sink);
        let worker = thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(worker_api.process_downloads(&*worker_sink))
                .expect("process queue");
        });
        let samples = watch(&api, queued.id);
        worker.join().expect("worker");

        let download = download_by_id(&api, queued.id);
        assert_eq!(
            download.state,
            DownloadState::Completed,
            "{} ({}) failed: {:?}",
            download.title,
            format_label(download.format),
            download.error
        );

        let name = download.filename.clone().expect("filename");
        let landed = fs::read(landing.join(&name)).expect("landed file");
        assert!(!landed.is_empty());
        let magic_ok = match download.format {
            BookFormat::Epub => landed.starts_with(b"PK\x03\x04"),
            BookFormat::Pdf => landed.starts_with(b"%PDF-"),
            BookFormat::Audio => unreachable!("this source does not serve audio"),
        };
        assert!(magic_ok, "{name} has the wrong magic bytes");
        let declared = row.size_bytes.expect("the provider declares a size");
        assert_eq!(
            landed.len() as u64,
            declared,
            "{name} is {} bytes but the provider declared {declared}",
            landed.len()
        );
        assert_eq!(download.total_bytes, Some(declared));
        assert_progress(&samples, declared);
        assert!(
            samples
                .iter()
                .any(|sample| sample.bytes > 0 && sample.bytes < declared),
            "intermediate progress was observed"
        );

        let first_byte = samples.iter().find(|sample| sample.bytes > 0).unwrap().at;
        let done = samples.last().unwrap().at;
        eprintln!(
            "LIVE {}: {} bytes, first progress at {:?}, done at {:?}, {:.2} MB/s, file {}",
            format_label(download.format),
            landed.len(),
            first_byte,
            done,
            landed.len() as f64 / 1_000_000.0 / done.as_secs_f64(),
            landing.join(&name).display()
        );
    }
}

/// A retry must resume a partial MOTW file with `Range` on the real host.
///
/// Run this after the full live test: it seeds half of the landed EPUB into a
/// fresh queue's `.part` file, then makes one 206 request for the rest.
#[test]
#[ignore = "live network: one user-initiated range request"]
fn live_motw_resume_continues_a_partial_file() {
    let landing = live_landing();
    let source = fs::read_dir(&landing)
        .expect("run the full live test first")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "epub").then_some(path)
        })
        .next()
        .expect("a live EPUB from the full test");
    let whole = fs::read(&source).expect("full file");
    let prefix = whole.len() / 2;

    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("library.db");
    let api = Arc::new(live_api(&path));
    let sink = Arc::new(FileSink::new(landing.clone()));

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(SearchQuery {
            title: "Orwell and Empire".into(),
            ..SearchQuery::default()
        }))
        .expect("live search");
    let row = live_row(&page, "epub");
    let queued = api.enqueue_download(request_for(&row)).expect("enqueue");

    let part = path
        .parent()
        .expect("database parent")
        .join("downloads")
        .join(format!("{}.part", queued.id));
    fs::create_dir_all(part.parent().expect("part parent")).expect("part dir");
    fs::write(&part, &whole[..prefix]).expect("seed partial file");

    let worker_api = Arc::clone(&api);
    let worker_sink = Arc::clone(&sink);
    let worker = thread::spawn(move || {
        tokio::runtime::Runtime::new()
            .expect("runtime")
            .block_on(worker_api.process_downloads(&*worker_sink))
            .expect("process queue");
    });
    let samples = watch(&api, queued.id);
    worker.join().expect("worker");

    let completed = download_by_id(&api, queued.id);
    assert_eq!(
        completed.state,
        DownloadState::Completed,
        "{:?}",
        completed.error
    );
    assert_eq!(completed.bytes, whole.len() as u64);
    let first_progress = samples
        .iter()
        .find(|sample| sample.bytes > 0)
        .expect("any progress");
    assert!(
        first_progress.bytes >= prefix as u64,
        "the queue resumed from the seeded {prefix} bytes instead of restarting; \
         first progress was {}",
        first_progress.bytes
    );
    // The row may land under a collision-numbered name if the full test is
    // still on disk; compare bytes, not names.
    let landed = match completed.filename.as_deref() {
        Some(name) => fs::read(landing.join(name)).expect("resumed file"),
        None => panic!("resumed row has a filename"),
    };
    assert_eq!(landed, whole, "the resumed file is byte-identical");
    eprintln!(
        "LIVE RESUME: seeded {prefix} of {}, landed {} bytes",
        whole.len(),
        landed.len()
    );
}
