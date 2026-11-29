//! Offline tests for the audio acquisition routes: Internet Archive search and
//! resolve, the ipaudio parts contract, multi-part landing and the torrent
//! metadata seam. Every request goes to a local stub; no test uses the network.

mod common;

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use common::{FakeDir, minimal_epub, minimal_mp3, mp3_duration_ms};
use pocketlibrary_core::{
    Api, ArchiveProvider, AudioPart, AudioPreview, BookFormat, DownloadRequest, DownloadSink,
    DownloadState, IpaudioProvider, LibgenProvider, LibgenResult, MediaFilter, MediaKind,
    NarrationShape, ResultCover, SearchQuery, TorrentProvider, parse_infohash, parse_torrent,
};
use tempfile::TempDir;

// ---------------------------------------------------------------------------
// Local HTTP stub
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Request {
    path: String,
    headers: HashMap<String, String>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    fn range(&self) -> Option<(u64, Option<u64>)> {
        let value = self.header("range")?;
        let rest = value.strip_prefix("bytes=")?;
        let (start, end) = rest.split_once('-')?;
        let start: u64 = start.trim().parse().ok()?;
        let end = end.trim();
        Some((
            start,
            if end.is_empty() {
                None
            } else {
                end.parse().ok()
            },
        ))
    }
}

struct Reply {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    delay_ms: u64,
}

impl Reply {
    fn json(body: impl Into<String>) -> Self {
        Self::bytes("application/json", body.into().into_bytes())
    }

    fn bytes(content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type,
            headers: Vec::new(),
            body,
            delay_ms: 0,
        }
    }

    fn status(status: u16, reason: &'static str) -> Self {
        Self {
            status,
            reason,
            content_type: "text/plain",
            headers: Vec::new(),
            body: Vec::new(),
            delay_ms: 0,
        }
    }

    fn delayed(mut self, delay_ms: u64) -> Self {
        self.delay_ms = delay_ms;
        self
    }

    fn with_header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }
}

struct Stub {
    base: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

fn start<F>(handler: F) -> Stub
where
    F: Fn(&Request) -> Reply + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let base = format!("http://{}", listener.local_addr().expect("local address"));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&requests);
    let handler: Arc<dyn Fn(&Request) -> Reply + Send + Sync> = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let requests = Arc::clone(&recorded);
            let handler = Arc::clone(&handler);
            thread::spawn(move || {
                let _ = serve(stream, &requests, handler);
            });
        }
    });
    Stub { base, requests }
}

fn serve(
    mut stream: TcpStream,
    requests: &Mutex<Vec<Request>>,
    handler: Arc<dyn Fn(&Request) -> Reply + Send + Sync>,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let text = String::from_utf8_lossy(&buffer);
    let mut lines = text.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let _method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/").to_owned();
    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let request = Request { path, headers };
    requests.lock().expect("requests").push(request.clone());
    let reply = handler(&request);
    if reply.delay_ms > 0 {
        thread::sleep(Duration::from_millis(reply.delay_ms));
    }
    let mut response = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reply.reason,
        reply.content_type,
        reply.body.len()
    );
    for (name, value) in &reply.headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str("\r\n");
    stream.write_all(response.as_bytes())?;
    stream.write_all(&reply.body)?;
    stream.flush()
}

fn with_handler<F, T>(handler: F, body: impl FnOnce(Stub) -> T) -> T
where
    F: Fn(&Request) -> Reply + Send + Sync + 'static,
{
    body(start(handler))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[derive(Default)]
struct FakeSink {
    files: Mutex<HashMap<String, Vec<u8>>>,
}

impl FakeSink {
    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.files.lock().expect("files").keys().cloned().collect();
        names.sort();
        names
    }

    fn file(&self, name: &str) -> Option<Vec<u8>> {
        self.files.lock().expect("files").get(name).cloned()
    }
}

impl DownloadSink for FakeSink {
    fn list_root(&self) -> pocketlibrary_core::Result<Vec<String>> {
        Ok(self.names())
    }

    fn write_file(&self, name: &str, bytes: &[u8]) -> pocketlibrary_core::Result<()> {
        self.files
            .lock()
            .expect("files")
            .insert(name.to_owned(), bytes.to_vec());
        Ok(())
    }
}

fn database() -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("library.db");
    (dir, path)
}

fn api(path: &Path) -> Api {
    let provider =
        LibgenProvider::with_mirrors(vec!["http://127.0.0.1:1".into()]).expect("provider");
    Api::open_with_search(path, provider).expect("api")
}

fn run(api: &Api, sink: &dyn DownloadSink) {
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(api.process_downloads(sink))
        .expect("process queue");
}

fn audio_request(md5: &str, title: &str, mirror_urls: Vec<String>) -> DownloadRequest {
    DownloadRequest {
        md5: md5.to_owned(),
        title: title.to_owned(),
        authors: vec!["Alice Feeney".into()],
        year: Some(2021),
        format: BookFormat::Audio,
        source: "archive.org".to_owned(),
        mirror_urls,
    }
}

fn range_or_full(bytes: &[u8], request: &Request, content_type: &'static str) -> Reply {
    let Some((start, end)) = request.range() else {
        return Reply::bytes(content_type, bytes.to_vec());
    };
    let start = start.min(bytes.len() as u64) as usize;
    let end = end
        .map(|end| (end as usize).min(bytes.len().saturating_sub(1)))
        .unwrap_or(bytes.len().saturating_sub(1));
    if start > end || bytes.is_empty() {
        return Reply::status(416, "Range Not Satisfiable")
            .with_header("Content-Range", format!("bytes */{}", bytes.len()));
    }
    let body = bytes[start..=end].to_vec();
    Reply {
        status: 206,
        reason: "Partial Content",
        content_type,
        headers: vec![(
            "Content-Range".to_owned(),
            format!("bytes {start}-{end}/{}", bytes.len()),
        )],
        body,
        delay_ms: 0,
    }
}

/// A probe body that claims a much longer file. Search fixtures need to pass
/// the audiobook size/duration floor without allocating tens of megabytes.
fn range_with_total(
    bytes: &[u8],
    request: &Request,
    content_type: &'static str,
    total: u64,
) -> Reply {
    let Some((start, end)) = request.range() else {
        return Reply::bytes(content_type, bytes.to_vec());
    };
    let start = start.min(bytes.len() as u64) as usize;
    let end = end
        .map(|end| (end as usize).min(bytes.len().saturating_sub(1)))
        .unwrap_or(bytes.len().saturating_sub(1));
    if start > end || bytes.is_empty() {
        return Reply::status(416, "Range Not Satisfiable");
    }
    let body = bytes[start..=end].to_vec();
    Reply {
        status: 206,
        reason: "Partial Content",
        content_type,
        headers: vec![(
            "Content-Range".to_owned(),
            format!("bytes {start}-{end}/{total}"),
        )],
        body,
        delay_ms: 0,
    }
}

fn host_of(request: &Request) -> String {
    request
        .header("host")
        .map(str::to_owned)
        .unwrap_or_else(|| "127.0.0.1".to_owned())
}

/// Rebuild the library folder the sink just wrote, so a landed set can be
/// scanned exactly as the next app launch would scan it.
fn sink_as_dir(sink: &FakeSink) -> FakeDir {
    let mut source = FakeDir::new();
    let mut folders: Vec<String> = Vec::new();
    for name in sink.names() {
        if let Some((folder, _)) = name.split_once('/')
            && !folders.iter().any(|seen| seen == folder)
        {
            folders.push(folder.to_owned());
            source = source.dir(folder);
        }
        source = source.file_with(&name, sink.file(&name).expect("landed file"));
    }
    source
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

#[test]
fn a_search_can_be_narrowed_to_audio_and_book_rows_are_dropped() {
    let mut query = SearchQuery {
        title: "orwell".into(),
        media: MediaFilter::Audio,
        ..SearchQuery::default()
    };
    let book = pocketlibrary_core::LibgenResult {
        title: "A Book".into(),
        extension: "epub".into(),
        ..Default::default()
    };
    let audio = pocketlibrary_core::LibgenResult {
        title: "A Recording".into(),
        extension: "mp3".into(),
        media: MediaKind::Set,
        ..Default::default()
    };
    assert!(!query.matches_filters(&book));
    assert!(query.matches_filters(&audio));

    query.media = MediaFilter::Books;
    assert!(query.matches_filters(&book));
    assert!(!query.matches_filters(&audio));

    query.media = MediaFilter::Both;
    assert!(query.matches_filters(&book));
    assert!(query.matches_filters(&audio));
}

#[test]
fn archive_search_maps_the_audio_contract() {
    with_handler(
        |request| {
            if request.path.starts_with("/advancedsearch.php") {
                Reply::json(
                    r#"{"response":{"numFound":2,"docs":[
                      {"identifier":"art_of_war_librivox","title":"The Art of War",
                       "creator":"Sun Tzu","runtime":"1:12:14","item_size":"100000000",
                       "language":"eng","date":"2006-01-01"},
                      {"identifier":"other","title":["Other Book"],"creator":["A","B"],
                       "runtime":"1:02:00"}
                    ]}}"#,
                )
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let provider = ArchiveProvider::with_base(stub.base.clone()).expect("provider");
            let query = SearchQuery {
                title: "The Art of War".into(),
                media: MediaFilter::Audio,
                ..SearchQuery::default()
            };
            let page = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(provider.search(&query))
                .expect("search");
            assert_eq!(page.results.len(), 2);
            assert_eq!(page.total, 2);
            let row = &page.results[0];
            assert_eq!(row.md5, "ia:art_of_war_librivox");
            assert_eq!(row.media, MediaKind::File);
            assert_eq!(row.duration_seconds, Some(4334));
            assert_eq!(row.size_bytes, Some(100_000_000));
            assert_eq!(row.authors, vec!["Sun Tzu"]);
            assert_eq!(row.extension, "audio");
            assert!(
                row.mirrors[0]
                    .url
                    .ends_with("/metadata/art_of_war_librivox")
            );
            assert_eq!(
                row.cover_url.as_deref(),
                Some(format!("{}/services/img/art_of_war_librivox", stub.base).as_str())
            );
            assert_eq!(page.results[1].authors, vec!["A", "B"]);
        },
    );
}

#[test]
fn archive_rows_are_ranked_by_the_title_not_the_provider_order() {
    with_handler(
        |request| {
            if request.path.starts_with("/advancedsearch.php") {
                Reply::json(
                    r#"{"response":{"numFound":4,"docs":[
                      {"identifier":"zzz","title":"An Unrelated Podcast"},
                      {"identifier":"ready-player-one-ernest-cline","title":"Ready Player One Ernest Cline"},
                      {"identifier":"ready-player-one","title":"Ready Player One"},
                      {"identifier":"ready-player-two","title":"Ready Player Two"}
                    ]}}"#,
                )
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let provider = ArchiveProvider::with_base(stub.base.clone()).expect("provider");
            let query = SearchQuery {
                title: "Ready Player One".into(),
                media: MediaFilter::Audio,
                ..SearchQuery::default()
            };
            let page = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(provider.search(&query))
                .expect("search");
            let titles: Vec<&str> = page.results.iter().map(|row| row.title.as_str()).collect();
            assert_eq!(
                titles,
                vec![
                    "Ready Player One",
                    "Ready Player One Ernest Cline",
                    "Ready Player Two",
                    "An Unrelated Podcast",
                ]
            );
        },
    );
}

#[test]
fn ipaudio_reports_parts_total_bytes_and_implied_bitrate() {
    let parts = [minimal_mp3("one", 3), minimal_mp3("two", 4)];
    let totals = [20_000_000u64, 25_000_000u64];
    let fixture = parts.clone();
    with_handler(
        move |request| {
            if request.path.starts_with("/wp-json/wp/v2/search") {
                Reply::json(
                    r#"[{"id":1947,"title":"Ready Player One","url":"http://example/1947"}]"#,
                )
            } else if request.path.starts_with("/wp-json/wp/v2/posts/1947") {
                let host = host_of(request);
                Reply::json(format!(
                    r#"{{"content":{{"rendered":"<figure><img src=\"/wp-content/uploads/cover.jpg\"></figure><audio src=\"http://{host}/parts/01.mp3\"></audio><audio src=\"http://{host}/parts/02.mp3\"></audio>"}}}}"#
                ))
            } else if request.path.starts_with("/parts/01.mp3") {
                range_with_total(&fixture[0], request, "audio/mpeg", totals[0])
            } else if request.path.starts_with("/parts/02.mp3") {
                range_with_total(&fixture[1], request, "audio/mpeg", totals[1])
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let provider = IpaudioProvider::with_bases(vec![stub.base.clone()]).expect("provider");
            let query = SearchQuery {
                title: "Ready Player One".into(),
                media: MediaFilter::Audio,
                ..SearchQuery::default()
            };
            let page = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(provider.search(&query))
                .expect("search");
            assert_eq!(page.results.len(), 1);
            let row = &page.results[0];
            assert_eq!(row.media, MediaKind::Set);
            assert_eq!(row.parts.len(), 2);
            assert_eq!(row.parts[0].title.as_deref(), Some("01"));
            assert_eq!(
                row.cover_url.as_deref(),
                Some(format!("{}/wp-content/uploads/cover.jpg", stub.base).as_str())
            );
            assert!(row.parts[0].bytes.is_some());
            assert_eq!(row.parts[0].bytes, Some(totals[0]));
            assert_eq!(row.size_bytes, Some(totals[0] + totals[1]));
            assert_eq!(row.bitrate_kbps, Some(8));
            let duration = row.duration_seconds.expect("duration");
            assert!(duration > 0);
            assert_eq!(row.mirrors.len(), 2);
        },
    );
}

#[test]
fn ipaudio_drops_a_short_upload_even_on_an_exact_title_match() {
    let part = minimal_mp3("song", 3);
    with_handler(
        move |request| {
            if request.path.starts_with("/wp-json/wp/v2/search") {
                Reply::json(r#"[{"id":7,"title":"Ready Player One","url":"http://example/7"}]"#)
            } else if request.path.starts_with("/wp-json/wp/v2/posts/7") {
                let host = host_of(request);
                Reply::json(format!(
                    r#"{{"content":{{"rendered":"<audio src=\"http://{host}/parts/only.mp3\"></audio>"}}}}"#
                ))
            } else if request.path.starts_with("/parts/only.mp3") {
                // 1,000 bytes at the fixture's 8 kbps is 1,000 seconds: long
                // enough to parse, far too short to be a book.
                range_with_total(&part, request, "audio/mpeg", 1_000)
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let provider = IpaudioProvider::with_bases(vec![stub.base.clone()]).expect("provider");
            let query = SearchQuery {
                title: "Ready Player One".into(),
                media: MediaFilter::Audio,
                ..SearchQuery::default()
            };
            let page = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(provider.search(&query))
                .expect("search");
            assert!(page.results.is_empty());
        },
    );
}

#[test]
fn ipaudio_drops_a_tiny_upload_when_the_length_is_unknown() {
    // No MPEG frame: the probe reports a size but no bitrate, so the size is
    // the only evidence. Five megabytes cannot be a narration.
    let part = vec![0u8; 64];
    with_handler(
        move |request| {
            if request.path.starts_with("/wp-json/wp/v2/search") {
                Reply::json(r#"[{"id":8,"title":"Ready Player One","url":"http://example/8"}]"#)
            } else if request.path.starts_with("/wp-json/wp/v2/posts/8") {
                let host = host_of(request);
                Reply::json(format!(
                    r#"{{"content":{{"rendered":"<audio src=\"http://{host}/parts/only.mp3\"></audio>"}}}}"#
                ))
            } else if request.path.starts_with("/parts/only.mp3") {
                range_with_total(&part, request, "audio/mpeg", 5_000_000)
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let provider = IpaudioProvider::with_bases(vec![stub.base.clone()]).expect("provider");
            let query = SearchQuery {
                title: "Ready Player One".into(),
                media: MediaFilter::Audio,
                ..SearchQuery::default()
            };
            let page = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(provider.search(&query))
                .expect("search");
            assert!(page.results.is_empty());
        },
    );
}

#[test]
fn a_post_with_no_player_is_skipped_instead_of_returned_empty() {
    with_handler(
        |request| {
            if request.path.starts_with("/wp-json/wp/v2/search") {
                Reply::json(r#"[{"id":79,"title":"Ready Player One","url":"http://example/79"}]"#)
            } else if request.path.starts_with("/wp-json/wp/v2/posts/79") {
                Reply::json(r#"{"content":{"rendered":"<p>SEO copy only</p>"}}"#)
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let provider = IpaudioProvider::with_bases(vec![stub.base.clone()]).expect("provider");
            let query = SearchQuery {
                title: "Ready Player One".into(),
                media: MediaFilter::Audio,
                ..SearchQuery::default()
            };
            let page = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(provider.search(&query))
                .expect("search");
            assert!(page.results.is_empty());
        },
    );
}

// ---------------------------------------------------------------------------
// Covers
// ---------------------------------------------------------------------------

#[test]
fn an_archive_thumbnail_becomes_a_jacket_and_a_missing_one_is_none() {
    with_handler(
        |request| {
            if request.path.starts_with("/services/img/ready-player-one") {
                Reply::bytes(
                    "image/jpeg",
                    include_bytes!("fixtures/cover-66x100.jpg").to_vec(),
                )
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let libgen =
                LibgenProvider::with_mirrors(vec!["http://127.0.0.1:1".into()]).expect("libgen");
            let archive = ArchiveProvider::with_base(stub.base.clone()).expect("archive");
            let ipaudio = IpaudioProvider::with_bases(vec![stub.base.clone()]).expect("ipaudio");
            let api = Api::open_with_audio_sources(&path, libgen, archive, ipaudio).expect("api");
            let runtime = tokio::runtime::Runtime::new().expect("runtime");

            let url = format!("{}/services/img/ready-player-one", stub.base);
            let found = runtime
                .block_on(api.result_cover("ia:ready-player-one", Some(&url), "thumb"))
                .expect("cover");
            match found {
                ResultCover::Found {
                    width,
                    height,
                    source,
                    data_url,
                } => {
                    assert_eq!((width, height), (66, 100));
                    assert!(data_url.starts_with("data:image/jpeg;base64,"));
                    assert!(source.starts_with("127.0.0.1:"), "source was {source}");
                }
                other => panic!("expected a jacket, got {other:?}"),
            }

            let absent = format!("{}/services/img/absent", stub.base);
            assert_eq!(
                runtime
                    .block_on(api.result_cover("ia:absent", Some(&absent), "thumb"))
                    .expect("missing cover"),
                ResultCover::None
            );
            assert_eq!(
                runtime
                    .block_on(api.result_cover("ia:ready-player-one", None, "thumb"))
                    .expect("no url"),
                ResultCover::None
            );
        },
    );
}

#[test]
fn an_ipaudio_post_image_becomes_the_row_jacket() {
    let part = minimal_mp3("one", 3);
    let fixture = part.clone();
    with_handler(
        move |request| {
            if request.path.starts_with("/wp-json/wp/v2/search") {
                Reply::json(
                    r#"[{"id":1947,"title":"Ready Player One","url":"http://example/1947"}]"#,
                )
            } else if request.path.starts_with("/wp-json/wp/v2/posts/1947") {
                let host = host_of(request);
                Reply::json(format!(
                    r#"{{"content":{{"rendered":"<figure><img src=\"/wp-content/uploads/cover.jpg\"></figure><audio src=\"http://{host}/parts/01.mp3\"></audio>"}}}}"#
                ))
            } else if request.path.starts_with("/wp-content/uploads/cover.jpg") {
                Reply::bytes(
                    "image/jpeg",
                    include_bytes!("fixtures/cover-320x499.jpg").to_vec(),
                )
            } else if request.path.starts_with("/parts/01.mp3") {
                range_with_total(&fixture, request, "audio/mpeg", 25_000_000)
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let libgen =
                LibgenProvider::with_mirrors(vec!["http://127.0.0.1:1".into()]).expect("libgen");
            let archive = ArchiveProvider::with_base(stub.base.clone()).expect("archive");
            let ipaudio = IpaudioProvider::with_bases(vec![stub.base.clone()]).expect("ipaudio");
            let api = Api::open_with_audio_sources(&path, libgen, archive, ipaudio).expect("api");
            let runtime = tokio::runtime::Runtime::new().expect("runtime");
            let query = SearchQuery {
                title: "Ready Player One".into(),
                media: MediaFilter::Audio,
                ..SearchQuery::default()
            };
            let page = runtime
                .block_on(api.search_audio(query))
                .expect("audio search");
            let row = page.results.first().expect("one row");
            assert!(row.cover_url.is_some(), "the post image is kept");

            let cover = runtime
                .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "full"))
                .expect("cover");
            match cover {
                ResultCover::Found { width, height, .. } => assert_eq!((width, height), (320, 499)),
                other => panic!("expected the post image, got {other:?}"),
            }
        },
    );
}

// ---------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------

#[test]
fn an_archive_mp3_lands_as_an_audiobook_with_its_duration() {
    let part = minimal_mp3("book", 6);
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/ready-player-one") {
                Reply::json(format!(
                    r#"{{"files":[{{"name":"Ready Player One.mp3","format":"VBR MP3","size":"{}","length":"0.432","track":"1"}}]}}"#,
                    part.len()
                ))
            } else if request.path.starts_with("/download/ready-player-one/") {
                range_or_full(&part, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let sink = FakeSink::default();
            let metadata = format!("{}/metadata/ready-player-one", stub.base);
            let download = api
                .enqueue_download(audio_request(
                    "ia:ready-player-one",
                    "Ready Player One",
                    vec![metadata],
                ))
                .expect("enqueue");
            run(&api, &sink);

            let download = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .find(|row| row.id == download.id)
                .expect("row");
            assert_eq!(download.state, DownloadState::Completed);
            assert_eq!(
                download.filename.as_deref(),
                Some("Alice Feeney - Ready Player One (2021).mp3")
            );
            let books = api.list_books().expect("books");
            assert_eq!(books.len(), 1);
            assert_eq!(books[0].format, BookFormat::Audio);
            let narration = api
                .narration(books[0].id)
                .expect("narration")
                .expect("one narration");
            assert_eq!(narration.shape, NarrationShape::Mp3Set);
            assert_eq!(narration.duration_ms, Some(mp3_duration_ms(6)));
            assert_eq!(narration.chapters.len(), 1);
            assert!(
                sink.file("Alice Feeney - Ready Player One (2021).mp3")
                    .is_some()
            );
        },
    );
}

#[test]
fn an_archive_set_lands_as_one_narration_in_track_order() {
    let one = minimal_mp3("one", 3);
    let two = minimal_mp3("two", 4);
    let fixture_one = one.clone();
    let fixture_two = two.clone();
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/big-book") {
                Reply::json(format!(
                    r#"{{"files":[
                      {{"name":"10.mp3","format":"VBR MP3","size":"{}","length":"0.216","track":"10"}},
                      {{"name":"02.mp3","format":"VBR MP3","size":"{}","length":"0.288","track":"2"}},
                      {{"name":"cover.jpg","format":"JPEG","size":"10","track":""}}
                    ]}}"#,
                    fixture_one.len(),
                    fixture_two.len()
                ))
            } else if request.path.starts_with("/download/big-book/02.mp3") {
                range_or_full(&fixture_two, request, "audio/mpeg")
            } else if request.path.starts_with("/download/big-book/10.mp3") {
                range_or_full(&fixture_one, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let sink = FakeSink::default();
            let metadata = format!("{}/metadata/big-book", stub.base);
            api.enqueue_download(audio_request("ia:big-book", "Big Book", vec![metadata]))
                .expect("enqueue");
            run(&api, &sink);

            let books = api.list_books().expect("books");
            assert_eq!(books.len(), 1, "one narration, not one Book per part");
            assert_eq!(books[0].title, "Big Book");
            let queued = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .next()
                .expect("row");
            assert_eq!(
                queued.bytes,
                (one.len() + two.len()) as u64,
                "the bar counts every part"
            );
            let narration = api
                .narration(books[0].id)
                .expect("narration")
                .expect("narration");
            assert_eq!(narration.shape, NarrationShape::Mp3Set);
            assert_eq!(narration.chapters.len(), 2);
            assert_eq!(
                narration.duration_ms,
                Some(mp3_duration_ms(3) + mp3_duration_ms(4))
            );
            assert_eq!(
                sink.names(),
                vec![
                    "Alice Feeney - Big Book (2021)/02.mp3",
                    "Alice Feeney - Big Book (2021)/10.mp3",
                ]
            );
            assert!(sink.names()[0].contains("/02.mp3"));

            // The folder the queue wrote must scan as the same one narration,
            // with the chapters in the order they landed, not a second Book.
            let scanned = api
                .scan(&sink_as_dir(&sink))
                .expect("scan the landed folder");
            assert_eq!(scanned.added, 0, "the landed set is already catalogued");
            let after = api.list_books().expect("books after scan");
            assert_eq!(after.len(), 1);
            assert_eq!(after[0].id, books[0].id);
            let narration = api
                .narration(books[0].id)
                .expect("narration after scan")
                .expect("still one narration");
            assert_eq!(
                narration
                    .chapters
                    .iter()
                    .map(|chapter| chapter.title.as_str())
                    .collect::<Vec<_>>(),
                vec!["02", "10"],
                "the scan keeps the parts in listening order"
            );
            assert_eq!(
                narration.duration_ms,
                Some(mp3_duration_ms(3) + mp3_duration_ms(4))
            );
        },
    );
}

#[test]
fn an_ipaudio_set_uses_the_same_part_queue_and_lands_in_order() {
    let one = minimal_mp3("one", 3);
    let two = minimal_mp3("two", 4);
    let (fixture_one, fixture_two) = (one.clone(), two.clone());
    with_handler(
        move |request| {
            if request.path.starts_with("/parts/01.mp3") {
                range_or_full(&fixture_one, request, "audio/mpeg")
            } else if request.path.starts_with("/parts/02.mp3") {
                range_or_full(&fixture_two, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let sink = FakeSink::default();
            api.enqueue_download(DownloadRequest {
                md5: "ipaudio:goldenaudiobooks.com:1947".to_owned(),
                title: "Ready Player One".to_owned(),
                authors: Vec::new(),
                year: None,
                format: BookFormat::Audio,
                source: "goldenaudiobooks.com".to_owned(),
                mirror_urls: vec![
                    format!("{}/parts/01.mp3", stub.base),
                    format!("{}/parts/02.mp3", stub.base),
                ],
            })
            .expect("enqueue");
            run(&api, &sink);

            let row = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .next()
                .expect("row");
            assert_eq!(row.state, DownloadState::Completed);
            assert_eq!(row.part_number, Some(2));
            assert_eq!(row.part_count, Some(2));
            let books = api.list_books().expect("books");
            assert_eq!(books.len(), 1);
            assert_eq!(books[0].title, "Ready Player One");
            let narration = api
                .narration(books[0].id)
                .expect("narration")
                .expect("one narration");
            assert_eq!(narration.shape, NarrationShape::Mp3Set);
            assert_eq!(narration.chapters.len(), 2);
            assert_eq!(
                narration.duration_ms,
                Some(mp3_duration_ms(3) + mp3_duration_ms(4))
            );
        },
    );
}

#[test]
fn a_downloaded_narration_pairs_with_the_epub_already_on_the_shelf() {
    let part = minimal_mp3("pairs", 5);
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/pair-me") {
                Reply::json(format!(
                    r#"{{"files":[{{"name":"pair.mp3","format":"VBR MP3","size":"{}","length":"0.36","track":"1"}}]}}"#,
                    part.len()
                ))
            } else if request.path.starts_with("/download/pair-me/") {
                range_or_full(&part, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let source = FakeDir::new().file_with("Pair Me.epub", minimal_epub("pair-me"));
            api.scan(&source).expect("seed the epub");
            assert_eq!(api.list_books().expect("books").len(), 1);

            let sink = FakeSink::default();
            let metadata = format!("{}/metadata/pair-me", stub.base);
            api.enqueue_download(DownloadRequest {
                md5: "ia:pair-me".to_owned(),
                title: "Pair Me".to_owned(),
                authors: Vec::new(),
                year: None,
                format: BookFormat::Audio,
                source: "archive.org".to_owned(),
                mirror_urls: vec![metadata],
            })
            .expect("enqueue");
            run(&api, &sink);

            let books = api.list_books().expect("books");
            assert_eq!(
                books.len(),
                1,
                "the narration must not create a second Book"
            );
            let narration = api
                .narration(books[0].id)
                .expect("narration")
                .expect("the epub took the narration");
            assert!(narration.duration_ms.is_some());
        },
    );
}

#[test]
fn an_audio_download_resumes_from_its_part_file() {
    let part = minimal_mp3("resume", 6);
    let half = part.len() / 2;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_in_handler = Arc::clone(&seen);
    let full = part.clone();
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/resume") {
                Reply::json(format!(
                    r#"{{"files":[{{"name":"resume.mp3","format":"VBR MP3","size":"{}","length":"0.432","track":"1"}}]}}"#,
                    full.len()
                ))
            } else if request.path.starts_with("/download/resume/") {
                seen_in_handler
                    .lock()
                    .expect("seen")
                    .push(request.header("range").map(str::to_owned));
                if request.header("range") == Some(&format!("bytes={half}-")) {
                    Reply {
                        status: 206,
                        reason: "Partial Content",
                        content_type: "audio/mpeg",
                        headers: vec![(
                            "Content-Range".to_owned(),
                            format!(
                                "bytes {half}-{}/{total}",
                                full.len() - 1,
                                total = full.len()
                            ),
                        )],
                        body: full[half..].to_vec(),
                        delay_ms: 0,
                    }
                } else {
                    Reply::status(416, "Range Not Satisfiable")
                }
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let sink = FakeSink::default();
            let metadata = format!("{}/metadata/resume", stub.base);
            let download = api
                .enqueue_download(audio_request("ia:resume", "Resume", vec![metadata]))
                .expect("enqueue");
            let parts_dir = path
                .parent()
                .expect("parent")
                .join("downloads")
                .join(format!("{}.parts", download.id));
            fs::create_dir_all(&parts_dir).expect("parts dir");
            fs::write(parts_dir.join("0000.part"), &part[..half]).expect("partial file");

            run(&api, &sink);

            let row = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .find(|row| row.id == download.id)
                .expect("row");
            assert_eq!(row.state, DownloadState::Completed);
            assert_eq!(row.bytes, part.len() as u64);
            assert_eq!(
                sink.file("Alice Feeney - Resume (2021).mp3")
                    .expect("landed file"),
                part
            );
            assert_eq!(
                seen.lock().expect("seen").clone(),
                vec![Some(format!("bytes={half}-"))]
            );
        },
    );
}

#[test]
fn a_failed_part_keeps_the_completed_parts_for_a_retry() {
    let one = minimal_mp3("one", 3);
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/half") {
                Reply::json(format!(
                    r#"{{"files":[
                      {{"name":"01.mp3","format":"VBR MP3","size":"{}","length":"0.216","track":"1"}},
                      {{"name":"02.mp3","format":"VBR MP3","size":"{}","length":"0.216","track":"2"}}
                    ]}}"#,
                    one.len(),
                    one.len()
                ))
            } else if request.path.starts_with("/download/half/01.mp3") {
                range_or_full(&one, request, "audio/mpeg")
            } else {
                Reply::status(500, "Internal Server Error")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let sink = FakeSink::default();
            let metadata = format!("{}/metadata/half", stub.base);
            let download = api
                .enqueue_download(audio_request("ia:half", "Half", vec![metadata]))
                .expect("enqueue");
            run(&api, &sink);

            let row = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .find(|row| row.id == download.id)
                .expect("row");
            assert_eq!(row.state, DownloadState::Failed);
            assert_eq!(row.error_code.as_deref(), Some("audio_part_unavailable"));
            assert!(
                path.parent()
                    .expect("parent")
                    .join("downloads")
                    .join(format!("{}.parts", download.id))
                    .join("0000.part")
                    .exists(),
                "the completed part is kept for a resume"
            );
        },
    );
}

#[test]
fn a_set_reports_progress_by_part_while_it_downloads() {
    let one = minimal_mp3("one", 3);
    let two = minimal_mp3("two", 4);
    let three = minimal_mp3("three", 2);
    let (fixture_one, fixture_two, fixture_three) = (one.clone(), two.clone(), three.clone());
    let total = (one.len() + two.len() + three.len()) as u64;
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/progress") {
                Reply::json(format!(
                    r#"{{"files":[
                      {{"name":"01.mp3","format":"VBR MP3","size":"{}","length":"0.216","track":"1"}},
                      {{"name":"02.mp3","format":"VBR MP3","size":"{}","length":"0.288","track":"2"}},
                      {{"name":"03.mp3","format":"VBR MP3","size":"{}","length":"0.144","track":"3"}}
                    ]}}"#,
                    fixture_one.len(),
                    fixture_two.len(),
                    fixture_three.len()
                ))
            } else if request.path.starts_with("/download/progress/01.mp3") {
                range_or_full(&fixture_one, request, "audio/mpeg")
            } else if request.path.starts_with("/download/progress/02.mp3") {
                range_or_full(&fixture_two, request, "audio/mpeg").delayed(400)
            } else if request.path.starts_with("/download/progress/03.mp3") {
                range_or_full(&fixture_three, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = Arc::new(api(&path));
            let sink = Arc::new(FakeSink::default());
            let id = api
                .enqueue_download(audio_request(
                    "ia:progress",
                    "Progress",
                    vec![format!("{}/metadata/progress", stub.base)],
                ))
                .expect("enqueue")
                .id;

            let runner = Arc::clone(&api);
            let runner_sink = Arc::clone(&sink);
            let handle = thread::spawn(move || run(&runner, &*runner_sink));

            let mut midflight = None;
            for _ in 0..500 {
                let row = api
                    .list_downloads()
                    .expect("list")
                    .into_iter()
                    .find(|row| row.id == id)
                    .expect("row");
                if row.part_number == Some(2) {
                    midflight = Some(row);
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            handle.join().expect("download thread");

            let row = midflight.expect("part 2 must be visible while it is in flight");
            assert_eq!(row.state, DownloadState::Running);
            assert_eq!(row.part_count, Some(3), "the row knows the set size");
            assert_eq!(row.part_number, Some(2));
            assert_eq!(row.error, None, "part truth lives in its own fields");
            assert_eq!(row.total_bytes, Some(total));
            assert_eq!(
                row.bytes,
                one.len() as u64,
                "the bar carries part 1's bytes into part 2"
            );

            let done = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .find(|row| row.id == id)
                .expect("row");
            assert_eq!(done.state, DownloadState::Completed);
            assert_eq!(done.part_number, Some(3));
            assert_eq!(done.part_count, Some(3));
            assert_eq!(done.bytes, total);
        },
    );
}

#[test]
fn a_failed_part_fails_over_to_the_item_server_without_restarting_completed_parts() {
    let one = minimal_mp3("one", 3);
    let two = minimal_mp3("two", 4);
    let three = minimal_mp3("three", 2);
    let expected_two = two.clone();

    let alt_two = two.clone();
    let alternate = start(move |request| {
        if request.path.starts_with("/items/big/02.mp3") {
            range_or_full(&alt_two, request, "audio/mpeg")
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let server = alternate
        .base
        .strip_prefix("http://")
        .expect("local http base")
        .to_owned();

    let (fixture_one, fixture_three) = (one.clone(), three.clone());
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/big") {
                Reply::json(format!(
                    r#"{{"server":"{server}","dir":"items/big","files":[
                      {{"name":"01.mp3","format":"VBR MP3","size":"{}","length":"0.216","track":"1"}},
                      {{"name":"02.mp3","format":"VBR MP3","size":"{}","length":"0.288","track":"2"}},
                      {{"name":"03.mp3","format":"VBR MP3","size":"{}","length":"0.144","track":"3"}}
                    ]}}"#,
                    one.len(),
                    two.len(),
                    three.len()
                ))
            } else if request.path.starts_with("/download/big/01.mp3") {
                range_or_full(&fixture_one, request, "audio/mpeg")
            } else if request.path.starts_with("/download/big/02.mp3") {
                Reply::status(500, "Internal Server Error")
            } else if request.path.starts_with("/download/big/03.mp3") {
                range_or_full(&fixture_three, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let sink = FakeSink::default();
            api.enqueue_download(audio_request(
                "ia:big",
                "Big Book",
                vec![format!("{}/metadata/big", stub.base)],
            ))
            .expect("enqueue");
            run(&api, &sink);

            let row = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .next()
                .expect("row");
            assert_eq!(row.state, DownloadState::Completed);
            assert_eq!(
                sink.names(),
                vec![
                    "Alice Feeney - Big Book (2021)/01.mp3",
                    "Alice Feeney - Big Book (2021)/02.mp3",
                    "Alice Feeney - Big Book (2021)/03.mp3",
                ]
            );
            assert_eq!(
                sink.file("Alice Feeney - Big Book (2021)/02.mp3")
                    .expect("part 2 landed"),
                expected_two
            );

            let primary: Vec<String> = stub
                .requests
                .lock()
                .expect("requests")
                .iter()
                .map(|request| request.path.clone())
                .collect();
            assert_eq!(
                primary
                    .iter()
                    .filter(|path| path.starts_with("/download/big/01.mp3"))
                    .count(),
                1,
                "part 1 is fetched once and never restarted"
            );
            assert_eq!(
                primary
                    .iter()
                    .filter(|path| path.starts_with("/download/big/02.mp3"))
                    .count(),
                1,
                "the bad part is tried on the primary before the failover"
            );
            assert!(
                primary
                    .iter()
                    .all(|path| !path.starts_with("/items/big/02.mp3")),
                "the item server is a mirror, not the primary"
            );

            let fallback: Vec<String> = alternate
                .requests
                .lock()
                .expect("alternate requests")
                .iter()
                .map(|request| request.path.clone())
                .collect();
            assert_eq!(
                fallback,
                vec!["/items/big/02.mp3"],
                "only the failed part goes to the item server"
            );
        },
    );
}

#[test]
fn resuming_a_set_continues_partial_parts_and_accepts_a_complete_one() {
    let one = minimal_mp3("one", 3);
    let two = minimal_mp3("two", 4);
    let half = two.len() / 2;
    let (fixture_one, fixture_two) = (one.clone(), two.clone());
    let seen = Arc::new(Mutex::new(Vec::<(String, Option<String>)>::new()));
    let seen_in_handler = Arc::clone(&seen);

    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/resume-set") {
                // Part 1 has no declared size: the queue must learn it from the
                // 416's Content-Range when the seeded file is already whole.
                Reply::json(format!(
                    r#"{{"files":[
                      {{"name":"01.mp3","format":"VBR MP3","length":"0.216","track":"1"}},
                      {{"name":"02.mp3","format":"VBR MP3","size":"{}","length":"0.288","track":"2"}}
                    ]}}"#,
                    fixture_two.len()
                ))
            } else if request.path.starts_with("/download/resume-set/") {
                let name = request
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                seen_in_handler
                    .lock()
                    .expect("seen")
                    .push((name, request.header("range").map(str::to_owned)));
                if request.path.ends_with("/01.mp3") {
                    range_or_full(&fixture_one, request, "audio/mpeg")
                } else {
                    range_or_full(&fixture_two, request, "audio/mpeg")
                }
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path);
            let sink = FakeSink::default();
            let download = api
                .enqueue_download(audio_request(
                    "ia:resume-set",
                    "Resume Set",
                    vec![format!("{}/metadata/resume-set", stub.base)],
                ))
                .expect("enqueue");
            let parts_dir = path
                .parent()
                .expect("parent")
                .join("downloads")
                .join(format!("{}.parts", download.id));
            fs::create_dir_all(&parts_dir).expect("parts dir");
            fs::write(parts_dir.join("0000.part"), &one).expect("complete part");
            fs::write(parts_dir.join("0001.part"), &two[..half]).expect("partial part");

            run(&api, &sink);

            let row = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .find(|row| row.id == download.id)
                .expect("row");
            assert_eq!(row.state, DownloadState::Completed);
            assert_eq!(row.bytes, (one.len() + two.len()) as u64);
            assert_eq!(
                seen.lock().expect("seen").clone(),
                vec![
                    ("01.mp3".to_owned(), Some(format!("bytes={}-", one.len()))),
                    ("02.mp3".to_owned(), Some(format!("bytes={half}-"))),
                ],
                "the complete part is confirmed by the 416 total and the partial by a range"
            );
            assert_eq!(
                sink.file("Alice Feeney - Resume Set (2021)/02.mp3")
                    .expect("part 2 landed"),
                two
            );
        },
    );
}

#[test]
fn cancelling_a_set_removes_its_partial_files() {
    let one = minimal_mp3("one", 3);
    with_handler(
        move |request| {
            if request.path.starts_with("/metadata/slow") {
                Reply::json(format!(
                    r#"{{"files":[
                      {{"name":"01.mp3","format":"VBR MP3","size":"{}","length":"0.216","track":"1"}},
                      {{"name":"02.mp3","format":"VBR MP3","size":"{}","length":"0.216","track":"2"}}
                    ]}}"#,
                    one.len(),
                    one.len()
                ))
            } else if request.path.starts_with("/download/slow/01.mp3") {
                if request.range() == Some((0, Some(0))) {
                    range_or_full(&one, request, "audio/mpeg")
                } else {
                    range_or_full(&one, request, "audio/mpeg").delayed(700)
                }
            } else if request.path.starts_with("/download/slow/02.mp3") {
                range_or_full(&one, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = Arc::new(api(&path));
            let sink = Arc::new(FakeSink::default());
            let metadata = format!("{}/metadata/slow", stub.base);
            let download = api
                .enqueue_download(audio_request("ia:slow", "Slow", vec![metadata]))
                .expect("enqueue");

            let canceller = Arc::clone(&api);
            let id = download.id;
            let handle = thread::spawn(move || {
                thread::sleep(Duration::from_millis(200));
                canceller.cancel_download(id).expect("cancel");
            });
            let runner = Arc::clone(&api);
            let runner_sink = Arc::clone(&sink);
            tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(runner.process_downloads(&*runner_sink))
                .expect("process");
            handle.join().expect("cancel thread");

            let row = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .find(|row| row.id == download.id)
                .expect("row");
            assert_eq!(row.state, DownloadState::Cancelled);
            assert!(
                sink.names().is_empty(),
                "nothing is written to the library for a cancelled set"
            );
            assert!(
                !path
                    .parent()
                    .expect("parent")
                    .join("downloads")
                    .join(format!("{}.parts", download.id))
                    .exists(),
                "cancel removes the partial set"
            );
        },
    );
}

// ---------------------------------------------------------------------------
// Torrents
// ---------------------------------------------------------------------------

#[test]
fn an_infohash_resolves_to_a_torrent_and_the_queue_calls_it_one() {
    let torrent = torrent_bytes("Ready Player One", &[("01.mp3", 10), ("02.mp3", 20)]);
    let hash = parse_torrent(&torrent).expect("parse fixture").info_hash;
    with_handler(
        move |request| {
            if request.path.starts_with("/torrent/") {
                Reply::bytes("application/x-bittorrent", torrent.clone())
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let log_dir = TempDir::new().expect("log dir");
            let log_path = log_dir.path().join("diagnostics.log");
            pocketlibrary_core::diagnostics::install_global(Arc::new(
                pocketlibrary_core::diagnostics::Diagnostics::new(&log_path),
            ));
            let api = api(&path)
                .with_torrent_provider(
                    TorrentProvider::with_base(stub.base.clone()).expect("provider"),
                )
                // The engine would open a swarm; this test covers the metadata
                // half and the no-engine answer.
                .without_torrent_engine();
            let sink = FakeSink::default();
            let queued = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(api.enqueue_torrent(&hash))
                .expect("enqueue torrent");
            assert_eq!(queued.md5, format!("torrent:{hash}"));
            assert_eq!(queued.source, "torrent");
            assert_eq!(queued.title, "Ready Player One");
            assert_eq!(queued.mirror_urls.len(), 1);

            run(&api, &sink);
            let row = api
                .list_downloads()
                .expect("list")
                .into_iter()
                .find(|row| row.id == queued.id)
                .expect("row");
            assert_eq!(row.state, DownloadState::Failed);
            assert_eq!(
                row.error_code.as_deref(),
                Some("torrent_engine_unavailable")
            );
            let log = fs::read_to_string(&log_path).expect("diagnostics log");
            assert!(log.contains("torrent.announce"), "{log}");
            assert!(log.contains("upload disabled"), "{log}");
        },
    );
}

#[test]
fn a_magnet_is_accepted_but_never_generated() {
    let hash = "fb282158d46a03cbca83e3fe655f1f3159928f2e";
    let magnet = format!("magnet:?xt=urn:btih:{hash}&dn=The+Whisper+Man");
    assert_eq!(parse_infohash(&magnet).expect("magnet"), hash);
    assert_eq!(parse_infohash(hash).expect("hash"), hash);
    assert!(parse_infohash("not-a-hash").is_err());
}

// ---------------------------------------------------------------------------
// A tiny bencode writer for the torrent fixtures
// ---------------------------------------------------------------------------

fn torrent_bytes(name: &str, files: &[(&str, i64)]) -> Vec<u8> {
    let mut list = String::from("l");
    for (path, length) in files {
        list.push_str(&format!(
            "d6:lengthi{length}e4:pathl{}:{path}ee",
            path.len()
        ));
    }
    list.push('e');
    let info = format!(
        "d5:files{list}4:name{}:{name}12:piece lengthi16384e6:pieces20:01234567890123456789e",
        name.len()
    );
    let announce = "http://tracker.example/announce";
    format!(
        "d8:announce{}:{announce}13:announce-listll{}:{announce}ee4:info{info}e",
        announce.len(),
        announce.len()
    )
    .into_bytes()
}

#[test]
fn a_torrent_with_no_audio_is_refused_before_a_row_appears() {
    let torrent = torrent_bytes("A Text Book", &[("book.epub", 10)]);
    let hash = parse_torrent(&torrent).expect("parse fixture").info_hash;
    with_handler(
        move |request| {
            if request.path.starts_with("/torrent/") {
                Reply::bytes("application/x-bittorrent", torrent.clone())
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let (_dir, path) = database();
            let api = api(&path).with_torrent_provider(
                TorrentProvider::with_base(stub.base.clone()).expect("provider"),
            );
            let error = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(api.enqueue_torrent(&hash))
                .expect_err("no audio");
            assert_eq!(error.code, "invalid_book");
            assert!(api.list_downloads().expect("list").is_empty());
        },
    );
}

#[test]
fn a_torrent_fixture_is_well_formed() {
    let torrent = torrent_bytes("Ready Player One", &[("01.mp3", 10)]);
    let meta = parse_torrent(&torrent).expect("parse");
    assert_eq!(meta.name, "Ready Player One");
    assert_eq!(meta.total_bytes, 10);
    assert_eq!(meta.trackers.len(), 1);
    assert!(meta.is_audio());
}

#[test]
fn path_and_bitrate_helpers_are_not_dead() {
    let stub = start(|_| Reply::status(200, "OK"));
    assert!(stub.base.starts_with("http://127.0.0.1:"));
    assert!(stub.requests.lock().expect("requests").is_empty());
}

// ---------------------------------------------------------------------------
// Audio preview: a bounded range, never a whole file, never a book
// ---------------------------------------------------------------------------

#[test]
fn audio_preview_asks_for_a_bounded_prefix_of_the_first_part() {
    // Larger than the 45 s / 128 kbps window, so the range cannot be the whole
    // file even though the stub would happily serve it.
    let fixture = vec![7u8; 900_000];
    let body = fixture.clone();
    with_handler(
        move |request| {
            if request.path.starts_with("/parts/01.mp3") {
                range_or_full(&body, request, "audio/mpeg")
            } else {
                Reply::status(404, "Not Found")
            }
        },
        |stub| {
            let dir = TempDir::new().expect("temp");
            let api = Api::open_with_audio_sources(
                dir.path().join("library.db"),
                LibgenProvider::new().expect("libgen"),
                ArchiveProvider::with_base(stub.base.clone()).expect("archive"),
                IpaudioProvider::with_bases(vec![stub.base.clone()]).expect("ipaudio"),
            )
            .expect("api");
            let row = LibgenResult {
                md5: "ipaudio:preview".into(),
                title: "Preview".into(),
                extension: "mp3".into(),
                source: "goldenaudiobooks.com".into(),
                media: MediaKind::File,
                bitrate_kbps: Some(128),
                parts: vec![AudioPart {
                    url: format!("{}/parts/01.mp3", stub.base),
                    mirrors: Vec::new(),
                    bytes: None,
                    duration_ms: None,
                    title: Some("01".into()),
                }],
                ..LibgenResult::default()
            };
            let preview = tokio::runtime::Runtime::new()
                .expect("runtime")
                .block_on(api.audio_preview(row, 45))
                .expect("preview");
            let AudioPreview::Ready {
                data_url,
                mime_type,
                seconds,
            } = preview
            else {
                panic!("expected a ready preview");
            };
            assert_eq!(mime_type, "audio/mpeg");
            assert_eq!(seconds, 45);
            assert!(data_url.starts_with("data:audio/mpeg;base64,"));

            let requests = stub.requests.lock().expect("requests");
            let (start, end) = requests
                .iter()
                .find(|request| request.path.starts_with("/parts/01.mp3"))
                .and_then(Request::range)
                .expect("a ranged preview request");
            assert_eq!(start, 0);
            let end = end.expect("a bounded end");
            // 128 kbps for 45 s is 720,000 bytes, so the last byte is 719,999.
            assert_eq!(end, 719_999);
            assert!(
                fixture.len() as u64 > end + 1,
                "the request must stop before the whole file"
            );
        },
    );
}

#[test]
fn a_torrent_row_has_no_preview_to_fetch() {
    let dir = TempDir::new().expect("temp");
    let api = Api::open(dir.path().join("library.db")).expect("api");
    let row = LibgenResult {
        md5: "torrent:abc".into(),
        media: MediaKind::Torrent,
        infohash: Some("0123456789abcdef0123456789abcdef01234567".into()),
        ..LibgenResult::default()
    };
    let preview = tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(api.audio_preview(row, 45))
        .expect("preview");
    let AudioPreview::Unavailable { reason } = preview else {
        panic!("a torrent must not produce bytes");
    };
    assert!(reason.contains("Torrent"), "got: {reason}");
}
