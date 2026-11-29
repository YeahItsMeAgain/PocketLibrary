//! Offline Memory of the World tests: mapping, paging, caching, typed errors,
//! the opt-in switch and the merged catalog. No test touches the public
//! internet; the live probes are `#[ignore]`d.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use pocketlibrary_core::{Api, Error, LibgenProvider, MotwProvider, SearchPage, SearchQuery};
use tempfile::TempDir;

const ORWELL: &str = include_str!("fixtures/motw-orwell.json");
const EMPTY: &str = include_str!("fixtures/motw-empty.json");
const LIBGEN_PAGE_ONE: &str = include_str!("fixtures/libgen-rock-paper-scissors.html");

#[derive(Clone)]
enum Reply {
    Json(String),
    Html(String),
    Image(Vec<u8>),
    Status(u16),
}

struct FakeServer {
    base: String,
    host: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl FakeServer {
    fn start(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        let port = listener.local_addr().expect("address").port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        thread::spawn(move || {
            for reply in replies {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                handle(stream, reply, &seen);
            }
            // Keep the listener alive; a request beyond the script is a test
            // bug and will surface as a client timeout.
            let _ = &listener;
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            host: format!("127.0.0.1:{port}"),
            requests,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("requests").clone()
    }

    fn request_lines(&self) -> Vec<String> {
        self.requests()
            .into_iter()
            .filter_map(|request| request.lines().next().map(str::to_owned))
            .collect()
    }
}

fn handle(mut stream: TcpStream, reply: Reply, seen: &Arc<Mutex<Vec<String>>>) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    }
    let request = String::from_utf8_lossy(&buffer).into_owned();
    seen.lock().expect("requests").push(request);

    let (status, content_type, body) = match reply {
        Reply::Json(body) => ("200 OK", "application/json", body.into_bytes()),
        Reply::Html(body) => ("200 OK", "text/html; charset=UTF-8", body.into_bytes()),
        Reply::Image(body) => ("200 OK", "image/jpeg", body),
        Reply::Status(code) => (
            match code {
                400 => "400 Bad Request",
                500 => "500 Internal Server Error",
                503 => "503 Service Unavailable",
                _ => "500 Internal Server Error",
            },
            "text/plain; charset=UTF-8",
            b"unavailable".to_vec(),
        ),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(&body);
    let _ = stream.flush();
}

fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let pixels = image::RgbImage::from_pixel(width, height, image::Rgb([120, 60, 40]));
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode_image(&image::DynamicImage::ImageRgb8(pixels))
        .expect("encode jpeg");
    bytes
}

fn orwell() -> SearchQuery {
    SearchQuery {
        title: "Orwell".into(),
        ..SearchQuery::default()
    }
}

fn database() -> (TempDir, std::path::PathBuf) {
    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("library.db");
    (dir, path)
}

fn libgen(server: &FakeServer) -> LibgenProvider {
    LibgenProvider::with_mirrors(vec![server.base.clone()]).expect("provider")
}

fn motw(server: &FakeServer) -> MotwProvider {
    MotwProvider::with_base(server.base.clone()).expect("motw")
}

#[test]
fn the_live_fixture_maps_to_the_existing_result_shape() {
    let server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(motw(&server).search(&orwell()))
        .expect("search");

    assert_eq!(page.total, 45);
    assert!(page.total_is_exact);
    assert_eq!(page.page, 1);
    assert_eq!(page.per_page, 25);
    assert_eq!(page.source_mirror, server.host);
    assert!(page.health.is_empty(), "MOTW has no mirror registry");
    assert_eq!(page.results.len(), 3, "one EPUB plus an EPUB and a PDF");
    assert_eq!(page.unsupported_rows, 0);

    let single = page
        .results
        .iter()
        .find(|result| result.title == "Orwell on Truth")
        .expect("the single-format row");
    assert_eq!(single.md5, "motw:7874cd8b-de8b-5995-a622-7c3970bd4d2c:epub");
    assert_eq!(single.authors, vec!["George Orwell"]);
    assert_eq!(
        single.publisher.as_deref(),
        Some("Houghton Mifflin Harcourt")
    );
    assert_eq!(single.year, Some(2018));
    assert_eq!(single.language.as_deref(), Some("English"));
    assert_eq!(single.extension, "epub");
    assert_eq!(single.size_text, "4.9 MB");
    assert_eq!(single.size_bytes, Some(4_931_799));
    assert_eq!(single.source, server.host);
    assert_eq!(
        single.cover_url.as_deref(),
        Some(
            format!(
                "{}/files/calamitousannunciation/George%20Orwell/Orwell%20on%20Truth%20(3571)/cover.jpg",
                server.base
            )
            .as_str()
        )
    );
    assert_eq!(
        single.mirrors[0].url,
        format!(
            "{}/files/calamitousannunciation/George%20Orwell/Orwell%20on%20Truth%20(3571)/Orwell%20on%20Truth%20-%20George%20Orwell.epub",
            server.base
        )
    );
    assert!(single.mirrors[0].url.starts_with("http://"));

    let multi: Vec<_> = page
        .results
        .iter()
        .filter(|result| result.title == "Orwell and Empire")
        .collect();
    assert_eq!(multi.len(), 2);
    assert!(multi.iter().any(|row| row.extension == "epub"));
    assert!(multi.iter().any(|row| row.extension == "pdf"));
    assert_ne!(multi[0].md5, multi[1].md5);
    assert_eq!(multi[0].cover_url, multi[1].cover_url);
}

#[test]
fn the_request_uses_the_narrow_field_page_size_and_an_honest_user_agent() {
    let server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime
        .block_on(motw(&server).search(&SearchQuery {
            page: 2,
            ..orwell()
        }))
        .expect("search");

    let line = server.request_lines().remove(0);
    assert_eq!(
        line, "GET /search/title/Orwell?offset=25&limit=25 HTTP/1.1",
        "the page is offset/limit, not page"
    );
    let request = server.requests().remove(0).to_ascii_lowercase();
    assert!(request.contains("user-agent: pocketlibrary/"));
    assert!(request.contains("accept: application/json"));
}

#[test]
fn an_author_only_search_uses_the_author_field() {
    let server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime
        .block_on(motw(&server).search(&SearchQuery {
            author: "George Orwell".into(),
            ..SearchQuery::default()
        }))
        .expect("search");

    let line = server.request_lines().remove(0);
    assert_eq!(
        line, "GET /search/author/George%20Orwell?offset=0&limit=25 HTTP/1.1",
        "an author search must not be sent as a title search"
    );
}

#[test]
fn an_empty_items_null_page_is_a_valid_empty_result() {
    let server = FakeServer::start(vec![Reply::Json(EMPTY.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(motw(&server).search(&orwell()))
        .expect("search");
    assert!(page.results.is_empty());
    assert_eq!(page.total, 0);
    assert!(page.total_is_exact);
}

#[test]
fn the_same_page_is_not_requested_twice() {
    let server = FakeServer::start(vec![
        Reply::Json(ORWELL.to_owned()),
        // A second request would fail fast; the cache must prevent it.
        Reply::Status(500),
    ]);
    let provider = motw(&server);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let first = runtime.block_on(provider.search(&orwell())).expect("first");
    let second = runtime
        .block_on(provider.search(&orwell()))
        .expect("cached");
    assert_eq!(first, second);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn a_client_filter_is_applied_after_the_page_is_cached() {
    let server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let provider = motw(&server);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            format: "pdf".into(),
            ..orwell()
        }))
        .expect("search");
    assert_eq!(page.results.len(), 1);
    assert_eq!(page.results[0].extension, "pdf");
    assert!(page.filters_applied);
}

#[test]
fn a_title_search_with_an_author_filters_the_author_here() {
    let server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let provider = motw(&server);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let matching = runtime
        .block_on(provider.search(&SearchQuery {
            author: "George Orwell".into(),
            ..orwell()
        }))
        .expect("matching author");
    assert_eq!(matching.results.len(), 1);
    assert_eq!(matching.results[0].title, "Orwell on Truth");

    let unrelated = runtime
        .block_on(provider.search(&SearchQuery {
            author: "Someone Else".into(),
            ..orwell()
        }))
        .expect("unrelated author");
    assert!(unrelated.results.is_empty());
    assert!(unrelated.filters_applied);
}

#[test]
fn bad_json_is_a_typed_format_error() {
    let server = FakeServer::start(vec![Reply::Json("<html>challenge</html>".to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let error = runtime
        .block_on(motw(&server).search(&orwell()))
        .expect_err("malformed");
    assert!(matches!(error, Error::MotwFormatChanged { .. }));
    assert_eq!(error.code(), "motw_format_changed");
}

#[test]
fn an_http_failure_is_typed_and_cooled_down() {
    let server = FakeServer::start(vec![Reply::Status(500), Reply::Json(ORWELL.to_owned())]);
    let provider = motw(&server);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let error = runtime
        .block_on(provider.search(&orwell()))
        .expect_err("http failure");
    assert!(matches!(error, Error::MotwHttp { status: 500 }));
    assert_eq!(error.code(), "motw_http");

    // The cooldown answers from the same typed failure without a request.
    let cached = runtime
        .block_on(provider.search(&orwell()))
        .expect_err("cooldown");
    assert!(matches!(cached, Error::MotwHttp { status: 500 }));
    assert_eq!(server.requests().len(), 1, "no retry during the cooldown");
}

#[test]
fn a_cover_is_fetched_on_demand_then_cached() {
    let motw_server = FakeServer::start(vec![
        Reply::Json(ORWELL.to_owned()),
        Reply::Image(jpeg(324, 500)),
    ]);
    let libgen_server = FakeServer::start(vec![Reply::Html(LIBGEN_PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search_and_motw(&path, libgen(&libgen_server), motw(&motw_server))
        .expect("api");
    assert!(!api.motw_enabled().expect("setting"));
    api.set_motw_enabled(true).expect("enable");

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(orwell()))
        .expect("search");
    let row = page
        .results
        .iter()
        .find(|row| MotwProvider::is_result_key(&row.md5))
        .expect("a MOTW row");

    let first = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "full"))
        .expect("cover");
    match &first {
        pocketlibrary_core::ResultCover::Found {
            data_url,
            source,
            width,
            height,
        } => {
            assert!(data_url.starts_with("data:image/jpeg;base64,"));
            assert_eq!(source, &motw_server.host);
            assert_eq!((*width, *height), (324, 500));
        }
        other => panic!("expected a found cover, got {other:?}"),
    }

    let second = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "full"))
        .expect("cached cover");
    assert_eq!(first, second);
    assert_eq!(
        motw_server.requests().len(),
        2,
        "one search plus one cover; the preview is cached"
    );
}

#[test]
fn a_foreign_cover_url_is_never_fetched() {
    let motw_server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let libgen_server = FakeServer::start(vec![Reply::Html(LIBGEN_PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search_and_motw(&path, libgen(&libgen_server), motw(&motw_server))
        .expect("api");
    api.set_motw_enabled(true).expect("enable");

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(orwell()))
        .expect("search");
    let row = page
        .results
        .iter()
        .find(|row| MotwProvider::is_result_key(&row.md5))
        .expect("a MOTW row");
    let answer = runtime
        .block_on(api.result_cover(
            &row.md5,
            Some("http://example.test/files/x/cover.jpg"),
            "full",
        ))
        .expect("cover");
    assert_eq!(answer, pocketlibrary_core::ResultCover::None);
    assert_eq!(
        motw_server.requests().len(),
        1,
        "the search only; no foreign fetch"
    );
}

#[test]
fn the_source_is_off_by_default_and_a_search_never_contacts_it() {
    let motw_server = FakeServer::start(vec![Reply::Status(500)]);
    let libgen_server = FakeServer::start(vec![Reply::Html(LIBGEN_PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search_and_motw(&path, libgen(&libgen_server), motw(&motw_server))
        .expect("api");
    assert!(!api.motw_enabled().expect("default"));

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(orwell()))
        .expect("libgen still answers");
    assert!(!page.results.is_empty());
    assert!(page.sources.is_empty(), "the off path is the old command");
    assert!(motw_server.requests().is_empty());
}

#[test]
fn a_dead_motw_does_not_fail_a_libgen_search() {
    let motw_server = FakeServer::start(vec![Reply::Status(500)]);
    let libgen_server = FakeServer::start(vec![Reply::Html(LIBGEN_PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search_and_motw(&path, libgen(&libgen_server), motw(&motw_server))
        .expect("api");
    api.set_motw_enabled(true).expect("enable");

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(SearchQuery {
            title: "Rock Paper Scissors".into(),
            author: "Alice Feeney".into(),
            ..SearchQuery::default()
        }))
        .expect("partial success");

    assert_eq!(page.results.len(), 18, "Libgen's filtered rows survive");
    assert!(page.total > 0);
    let motw = page
        .sources
        .iter()
        .find(|source| source.id == "motw")
        .expect("MOTW report");
    assert_eq!(motw.state, pocketlibrary_core::SourceReportState::Failed);
    assert!(motw.error.is_some());
    let libgen = page
        .sources
        .iter()
        .find(|source| source.id == "libgen")
        .expect("Libgen report");
    assert_eq!(libgen.state, pocketlibrary_core::SourceReportState::Ok);
}

#[test]
fn a_merged_page_keeps_both_catalogues_and_marks_the_total_inexact() {
    let motw_server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let libgen_server = FakeServer::start(vec![Reply::Html(LIBGEN_PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search_and_motw(&path, libgen(&libgen_server), motw(&motw_server))
        .expect("api");
    api.set_motw_enabled(true).expect("enable");

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page: SearchPage = runtime
        .block_on(api.search_catalog(SearchQuery {
            title: "Rock Paper Scissors".into(),
            ..SearchQuery::default()
        }))
        .expect("merged");

    assert!(
        page.results
            .iter()
            .any(|row| row.source == libgen_server.host)
    );
    assert!(
        page.results
            .iter()
            .any(|row| row.source == motw_server.host)
    );
    assert!(!page.total_is_exact);
    assert!(page.source_mirror.contains(&libgen_server.host));
    assert!(page.source_mirror.contains(&motw_server.host));
    assert_eq!(page.sources.len(), 2);
}

#[test]
fn an_author_only_search_reaches_both_book_catalogues() {
    let motw_server = FakeServer::start(vec![Reply::Json(ORWELL.to_owned())]);
    let libgen_server = FakeServer::start(vec![Reply::Html(LIBGEN_PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search_and_motw(&path, libgen(&libgen_server), motw(&motw_server))
        .expect("api");
    api.set_motw_enabled(true).expect("enable");

    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_catalog(SearchQuery {
            author: "George Orwell".into(),
            ..SearchQuery::default()
        }))
        .expect("merged");
    assert!(!motw_server.requests().is_empty());
    assert!(
        page.sources.iter().any(|source| source.id == "motw"
            && source.state == pocketlibrary_core::SourceReportState::Ok)
    );
}

#[test]
fn the_switch_persists_between_api_instances() {
    let (_dir, path) = database();
    let server = FakeServer::start(Vec::new());
    {
        let api = Api::open_with_search(&path, libgen(&server)).expect("api");
        assert!(!api.motw_enabled().expect("default"));
        assert!(api.set_motw_enabled(true).expect("enable"));
    }
    let reopened = Api::open_with_search(&path, libgen(&server)).expect("reopen");
    assert!(reopened.motw_enabled().expect("persisted"));
    assert!(!reopened.set_motw_enabled(false).expect("disable"));
    assert!(!reopened.motw_enabled().expect("disabled"));
}

#[test]
#[ignore = "live network: one ordinary user-initiated request"]
fn live_search_finds_orwell_and_maps_the_host() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(MotwProvider::new().expect("provider").search(&orwell()))
        .expect("live search");
    assert!(page.total > 0);
    assert!(!page.results.is_empty());
    assert!(page.results.iter().all(|row| !row.md5.is_empty()));
    assert!(page.results.iter().all(|row| row.mirrors.len() == 1));
    assert!(
        page.results
            .iter()
            .all(|row| row.source == "library.memoryoftheworld.org")
    );
}
