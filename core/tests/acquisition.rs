//! Offline acquisition tests: fixtures, paging, filters, failover and the
//! typed command-API errors. No test touches the public internet.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use pocketlibrary_core::{Api, Error, LibgenProvider, ResultCover, SearchQuery};
use tempfile::TempDir;

const PAGE_ONE: &str = include_str!("fixtures/libgen-rock-paper-scissors.html");
const PAGE_TWO: &str = include_str!("fixtures/libgen-rock-paper-scissors-p2.html");
const PAGE_DUNE: &str = include_str!("fixtures/libgen-dune.html");
const MIMIC_PIETA_ISBN: &str = include_str!("fixtures/libgen-mimic-pieta-isbn.html");
const MIMIC_TEXT: &str = include_str!("fixtures/libgen-mimic-text.html");
const MIMIC_LIVE_ISBN: &str = include_str!("fixtures/libgen-mimic-live-isbn.html");
const MIMIC_LIVE_TEXT: &str = include_str!("fixtures/libgen-mimic-live-text.html");
const SLUM_CHANGED: &str = include_str!("fixtures/slum-status-changed.json");

/// A trimmed Open Library answer: the sequel outranks the novel in a naive
/// first-doc read, so the exact-title guard is exercised too.
const OPEN_LIBRARY_DUNE: &str = r#"{
  "docs": [
    {"key": "/works/OL893461W", "title": "Dune Messiah", "author_name": ["Frank Herbert"], "first_publish_year": 1969, "isbn": ["9780593099323"]},
    {"key": "/works/OL893414W", "title": "Dune", "author_name": ["Frank Herbert"], "first_publish_year": 1965, "isbn": ["978-0-441-17271-9", "9780593099322"]}
  ]
}"#;

#[derive(Clone)]
enum Reply {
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
            // Keep the listener alive for any extra probe without answering.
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
        Reply::Html(body) => ("200 OK", "text/html; charset=UTF-8", body.into_bytes()),
        Reply::Image(body) => ("200 OK", "image/jpeg", body),
        Reply::Status(code) => (
            match code {
                503 => "503 Service Unavailable",
                403 => "403 Forbidden",
                _ => "500 Internal Server Error",
            },
            "text/html; charset=UTF-8",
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

fn provider(mirrors: Vec<&FakeServer>) -> LibgenProvider {
    LibgenProvider::with_mirrors(mirrors.iter().map(|server| server.base.clone()).collect())
        .expect("provider")
}

fn rock_paper_scissors() -> SearchQuery {
    SearchQuery {
        title: "Rock Paper Scissors".into(),
        author: "Alice Feeney".into(),
        ..SearchQuery::default()
    }
}

fn database() -> (TempDir, std::path::PathBuf) {
    let dir = TempDir::new().expect("temporary directory");
    let path = dir.path().join("library.db");
    (dir, path)
}

#[test]
fn parses_the_live_fixture_and_extracts_every_field() {
    let server = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider(vec![&server]).search(&rock_paper_scissors()))
        .expect("search");

    assert_eq!(page.total, 43);
    assert!(page.total_is_exact);
    assert_eq!(page.per_page, 25);
    assert_eq!(page.results.len(), 18, "only EPUB and PDF rows are offered");
    assert_eq!(page.rows_returned, 25);
    assert_eq!(page.unsupported_rows, 7);
    assert_eq!(page.source_mirror, server.host);
    assert!(
        page.results
            .iter()
            .all(|result| matches!(result.extension.as_str(), "epub" | "pdf"))
    );

    let flatiron = page
        .results
        .iter()
        .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
        .expect("the Flatiron EPUB");
    assert_eq!(flatiron.title, "Rock Paper Scissors");
    assert_eq!(flatiron.authors, vec!["Alice Feeney"]);
    assert_eq!(
        flatiron.publisher.as_deref(),
        Some("HarperCollins Publishers")
    );
    assert_eq!(flatiron.year, Some(2021));
    assert_eq!(flatiron.language.as_deref(), Some("English"));
    assert_eq!(flatiron.pages, Some(106));
    assert_eq!(flatiron.extension, "epub");
    assert_eq!(flatiron.size_text, "3 MB");
    assert_eq!(flatiron.size_bytes, Some(3_000_000));
    assert_eq!(flatiron.file_id, Some(98756682));
    let expected_cover = format!(
        "{}/fictioncovers/3913000/a1423442916f2f3def9517a3bf4dee48.jpg",
        server.base
    );
    assert_eq!(flatiron.cover_url.as_deref(), Some(expected_cover.as_str()));
    assert!(flatiron.mirrors.iter().any(|mirror| {
        mirror
            .url
            .contains("ads.php?md5=a1423442916f2f3def9517a3bf4dee48")
    }));
    assert!(
        flatiron
            .mirrors
            .iter()
            .all(|mirror| !mirror.url.contains("annas")),
        "Anna's Archive must never be an acquisition path"
    );
}

#[test]
fn a_search_from_a_non_bootstrap_mirror_expands_to_every_active_mirror() {
    // `with_mirrors` stands in for the compiled-plus-discovered active list, so
    // a host that is not in BOOTSTRAP_MIRRORS must still expand: that is the
    // discovered-only case (a live Libgen domain the build never heard of).
    let answering = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let spare = FakeServer::start(vec![]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider(vec![&answering, &spare]).search(&rock_paper_scissors()))
        .expect("search");

    let flatiron = page
        .results
        .iter()
        .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
        .expect("the Flatiron EPUB");
    let labels: Vec<&str> = flatiron
        .mirrors
        .iter()
        .map(|mirror| mirror.label.as_str())
        .collect();
    assert_eq!(labels, vec![answering.host.as_str(), spare.host.as_str()]);
    assert!(flatiron.mirrors.iter().all(|mirror| {
        mirror
            .url
            .contains("ads.php?md5=a1423442916f2f3def9517a3bf4dee48")
    }));
    assert!(
        spare.requests().is_empty(),
        "only the answering host was tried"
    );
}

#[test]
fn a_cover_preview_is_fetched_with_a_referer_cached_and_shaped_as_a_data_url() {
    let image = jpeg(324, 500);
    let server = FakeServer::start(vec![
        Reply::Html(PAGE_ONE.to_owned()),
        Reply::Image(image.clone()),
    ]);
    let (_dir, path) = database();
    let api = Api::open_with_search(&path, provider(vec![&server])).expect("api");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect("search");
    let row = page
        .results
        .iter()
        .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
        .expect("the Flatiron EPUB");

    let first = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "thumb"))
        .expect("cover");

    match &first {
        ResultCover::Found {
            data_url,
            source,
            width,
            height,
        } => {
            assert!(data_url.starts_with("data:image/jpeg;base64,"));
            assert_eq!(source, &server.host);
            assert_eq!((*width, *height), (324, 500));
        }
        other => panic!("expected a found cover, got {other:?}"),
    }

    // The second request is a cache hit: the fake server has no reply left.
    let second = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "thumb"))
        .expect("cached cover");
    assert_eq!(first, second);
    assert_eq!(
        server.requests().len(),
        2,
        "one search and exactly one cover fetch"
    );

    let request = server.requests()[1].to_ascii_lowercase();
    assert!(
        request
            .starts_with("get /fictioncovers/3913000/a1423442916f2f3def9517a3bf4dee48_small.jpg"),
        "thumbnail request: {request}"
    );
    assert!(
        request.contains("referer: http://"),
        "the mirror needs a Referer: {request}"
    );
}

#[test]
fn a_row_without_a_cover_url_never_touches_the_network() {
    let server = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search(&path, provider(vec![&server])).expect("api");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect("search");
    let row = &page.results[0];

    let outcome = runtime
        .block_on(api.result_cover(&row.md5, None, "full"))
        .expect("no cover");
    assert_eq!(outcome, ResultCover::None);
    assert_eq!(server.requests().len(), 1, "no cover request was sent");
}

#[test]
fn an_unreachable_cover_mirror_is_unavailable_not_an_error() {
    let server = FakeServer::start(vec![
        Reply::Html(PAGE_ONE.to_owned()),
        Reply::Status(503),
        Reply::Status(503),
    ]);
    let (_dir, path) = database();
    let api = Api::open_with_search(&path, provider(vec![&server])).expect("api");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect("search");
    let row = page
        .results
        .iter()
        .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
        .expect("the Flatiron EPUB");

    let outcome = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "full"))
        .expect("unavailable is not an error");
    match outcome {
        ResultCover::Unavailable { message } => {
            assert!(message.to_lowercase().contains("mirror"));
            assert!(message.to_lowercase().contains("try"));
        }
        other => panic!("expected unavailable, got {other:?}"),
    }
}

#[test]
fn a_cover_failure_never_cools_the_search_mirror() {
    let first = FakeServer::start(vec![
        Reply::Html(PAGE_ONE.to_owned()),
        Reply::Status(503),
        Reply::Status(503),
        Reply::Html(PAGE_ONE.to_owned()),
    ]);
    let second = FakeServer::start(vec![Reply::Status(503), Reply::Html(PAGE_TWO.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let provider = provider(vec![&first, &second]);
    let (_dir, path) = database();
    let api = Api::open_with_search(&path, provider).expect("api");

    let page = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect("first search");
    let row = page
        .results
        .iter()
        .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
        .expect("the Flatiron EPUB");
    let cover = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "full"))
        .expect("cover");
    assert!(matches!(cover, ResultCover::Unavailable { .. }));

    // The next search must still prefer the first mirror: the cover failures
    // were not recorded in the health registry.
    let again = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect("second search");
    assert_eq!(again.results.len(), 18, "the first mirror answered again");
    assert_eq!(
        first.requests().len(),
        4,
        "search, cover, cover retry, search"
    );
    assert_eq!(
        second.requests().len(),
        1,
        "only the cover failover reached the second mirror"
    );
}

#[test]
fn unsupported_formats_and_non_libgen_mirrors_are_dropped_at_parse_time() {
    let server = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider(vec![&server]).search(&rock_paper_scissors()))
        .expect("search");

    assert!(
        page.results
            .iter()
            .all(|result| matches!(result.extension.as_str(), "epub" | "pdf")),
        "mobi, azw3 and other formats never enter the download queue"
    );
    assert!(page.results.iter().all(|result| {
        result.mirrors.iter().all(|mirror| {
            mirror.url.contains("ads.php")
                && !mirror.url.contains("randombook")
                && !mirror.url.contains("libgen.pw")
                && !mirror.url.contains("libgen.me")
                && !mirror.url.contains("annas")
        })
    }));
}

#[test]
fn page_two_has_8_supported_rows_and_no_overlap() {
    let first = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let second = FakeServer::start(vec![Reply::Html(PAGE_TWO.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");

    let page_one = runtime
        .block_on(provider(vec![&first]).search(&rock_paper_scissors()))
        .expect("page one");
    let mut query = rock_paper_scissors();
    query.page = 2;
    let page_two = runtime
        .block_on(provider(vec![&second]).search(&query))
        .expect("page two");

    assert_eq!(page_one.results.len(), 18);
    assert_eq!(page_two.results.len(), 8);
    assert_eq!(page_two.total, 43);
    assert!(
        page_two
            .results
            .iter()
            .all(|row| { !page_one.results.iter().any(|other| other.md5 == row.md5) })
    );
    assert_eq!(
        second.requests()[0].lines().next(),
        Some(
            "GET /index.php?req=Rock+Paper+Scissors+Alice+Feeney&columns%5B%5D=t&columns%5B%5D=a&topics%5B%5D=l&topics%5B%5D=f&topics%5B%5D=r&res=25&page=2&covers=on HTTP/1.1"
        )
    );
}

#[test]
fn a_title_search_sends_title_and_book_topic_columns() {
    let server = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let query = SearchQuery {
        title: "1984".into(),
        ..SearchQuery::default()
    };
    runtime
        .block_on(provider(vec![&server]).search(&query))
        .expect("title search");

    assert_eq!(
        server.requests()[0].lines().next(),
        Some(
            "GET /index.php?req=1984&columns%5B%5D=t&topics%5B%5D=l&topics%5B%5D=f&topics%5B%5D=r&res=25&covers=on HTTP/1.1"
        )
    );
}

#[test]
fn client_filters_are_applied_after_parsing_with_honest_counts() {
    let server = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let query = SearchQuery {
        title: "Rock Paper Scissors".into(),
        author: "Alice Feeney".into(),
        format: "epub".into(),
        language: "en".into(),
        year_from: Some(2021),
        year_to: Some(2021),
        ..SearchQuery::default()
    };
    let page = runtime
        .block_on(provider(vec![&server]).search(&query))
        .expect("filtered search");

    assert_eq!(page.total, 43, "the mirror's unfiltered count");
    assert_eq!(page.on_page_before_filters, 18);
    assert!(page.filters_applied);
    assert!(!page.results.is_empty());
    assert!(page.results.len() < 18);
    assert!(page.results.iter().all(|row| {
        row.extension == "epub"
            && row.year == Some(2021)
            && row.language.as_deref() == Some("English")
    }));
}

#[test]
fn a_failed_mirror_fails_over_to_the_next_one() {
    let broken = FakeServer::start(vec![Reply::Status(503)]);
    let healthy = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider(vec![&broken, &healthy]).search(&rock_paper_scissors()))
        .expect("failover search");

    assert_eq!(page.results.len(), 18);
    assert!(!broken.requests().is_empty());
    assert!(!healthy.requests().is_empty());
    let broken_health = page
        .health
        .iter()
        .find(|health| health.host == broken.host)
        .expect("health entry");
    assert!(broken_health.failures > 0);
}

#[test]
fn all_mirrors_failing_is_a_typed_command_api_error() {
    let broken_one = FakeServer::start(vec![Reply::Status(503)]);
    let broken_two = FakeServer::start(vec![Reply::Status(403)]);
    let (_dir, path) = database();
    let provider = provider(vec![&broken_one, &broken_two]);
    let api = Api::open_with_search(&path, provider).expect("api");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");

    let error = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect_err("every mirror failed");
    assert_eq!(error.code, "all_mirrors_failed");
    assert!(error.message.to_lowercase().contains("mirror"));
}

#[test]
fn a_genuine_no_results_page_is_not_a_mirror_failure() {
    let server = FakeServer::start(vec![Reply::Html(
        "<html><body><h2>No files found</h2></body></html>".to_owned(),
    )]);
    let (_dir, path) = database();
    let api = Api::open_with_search(&path, provider(vec![&server])).expect("api");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");

    let page = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect("empty search succeeds");
    assert!(page.results.is_empty());
    assert_eq!(page.total, 0);
    assert_eq!(server.requests().len(), 1, "must not cycle dead mirrors");
}

#[test]
fn empty_query_is_rejected_before_any_request() {
    let server = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let (_dir, path) = database();
    let api = Api::open_with_search(&path, provider(vec![&server])).expect("api");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");

    let error = runtime
        .block_on(api.search_libgen(SearchQuery::default()))
        .expect_err("empty query");
    assert_eq!(error.code, "empty_search");
    assert!(server.requests().is_empty());
}

#[test]
fn the_client_sends_browser_like_headers_for_cloudflare_mirrors() {
    let server = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime
        .block_on(provider(vec![&server]).search(&rock_paper_scissors()))
        .expect("search");

    let request = server.requests()[0].to_ascii_lowercase();
    assert!(request.contains("chrome/"), "browser UA: {request}");
    // The Chrome136 preset's default macOS platform is answered with
    // nginx's welcome page by Libgen's front, so the emulation must be
    // selected with the Windows platform.
    assert!(
        request.contains("windows nt 10.0"),
        "Windows-platform emulation UA, not the macOS default: {request}"
    );
    assert!(
        request.contains("accept-language"),
        "browser headers: {request}"
    );
}

#[test]
fn slum_hint_prefers_a_tier_zero_mirror_over_a_down_one() {
    // Both mirrors answer, so only ordering decides which one is tried first.
    let down = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let healthy = FakeServer::start(vec![Reply::Html(PAGE_TWO.to_owned())]);
    // Rewrite the snapshot so `down` is DOWN and `healthy` is UP. The URLs in
    // the fixture do not match our local ports, so use a generated snapshot.
    let down_host = down.base.trim_start_matches("http://");
    let healthy_host = healthy.base.trim_start_matches("http://");
    let snapshot = format!(
        r#"{{"generated_at":"2026-11-25T00:14:15Z","sites":[{{"id":"libgen","domains":[
            {{"url":"http://{down_host}","status":"DOWN","collecting":false,"last_check":{{"timestamp":"2026-11-25T00:13:19Z","body_contains_pass":false,"protection_type":null}}}},
            {{"url":"http://{healthy_host}","status":"UP","collecting":false,"last_check":{{"timestamp":"2026-11-25T00:13:19Z","body_contains_pass":true,"protection_type":null}}}}
        ]}}]}}"#
    );
    let status = FakeServer::start(vec![Reply::Html(snapshot)]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let provider = LibgenProvider::with_mirrors(vec![down.base.clone(), healthy.base.clone()])
        .expect("provider")
        .with_slum_url(format!("{}/status.json", status.base));
    runtime.block_on(provider.refresh_health_hint());
    let page = runtime
        .block_on(provider.search(&rock_paper_scissors()))
        .expect("search");

    assert_eq!(down.requests().len(), 0, "DOWN mirror is tried last");
    assert_eq!(healthy.requests().len(), 1);
    assert_eq!(page.results.len(), 8, "the healthy mirror answered first");
}

#[test]
fn a_slum_outage_never_fails_a_search_and_is_reported_in_status() {
    let mirror = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let status = FakeServer::start(vec![Reply::Status(503)]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let provider = LibgenProvider::with_mirrors(vec![mirror.base.clone()])
        .expect("provider")
        .with_slum_url(format!("{}/status.json", status.base));
    let discovery = runtime.block_on(provider.refresh_sources());
    assert!(discovery.stale);
    assert!(discovery.active.is_empty());
    assert!(discovery.last_error.is_some());
    let page = runtime
        .block_on(provider.search(&rock_paper_scissors()))
        .expect("search still uses the compiled list");
    assert_eq!(page.results.len(), 18);
}

#[test]
fn changed_slum_markup_falls_back_silently_but_keeps_the_error_for_diagnostics() {
    let mirror = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let status = FakeServer::start(vec![Reply::Html(SLUM_CHANGED.to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let provider = LibgenProvider::with_mirrors(vec![mirror.base.clone()])
        .expect("provider")
        .with_slum_url(format!("{}/status.json", status.base));
    let discovery = runtime.block_on(provider.refresh_sources());
    assert!(discovery.active.is_empty());
    assert!(
        discovery
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains("changed shape")),
        "diagnostics keeps the parse error: {:?}",
        discovery.last_error
    );
    let page = runtime
        .block_on(provider.search(&rock_paper_scissors()))
        .expect("search");
    assert_eq!(page.results.len(), 18);
}

#[test]
fn parse_errors_are_typed_for_a_broken_mirror() {
    let broken = FakeServer::start(vec![Reply::Html("<html>parked</html>".to_owned())]);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let error = runtime
        .block_on(provider(vec![&broken]).search(&rock_paper_scissors()))
        .expect_err("not a search page");
    assert!(matches!(error, Error::MirrorFormatChanged { .. }));
}

/// Manual smoke test against the live LG+ mirrors. Ignored so CI stays offline.
/// Run with:
/// `cargo test --test acquisition live_search -- --ignored --nocapture`
#[test]
#[ignore = "network: run manually before a release"]
fn live_search_returns_the_acceptance_epub() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let provider = LibgenProvider::new().expect("provider");
    let page = runtime
        .block_on(provider.search(&rock_paper_scissors()))
        .expect("live search");
    println!(
        "{} results, total {}, from {}",
        page.results.len(),
        page.total,
        page.source_mirror
    );
    assert!(
        page.results
            .iter()
            .any(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48"),
        "expected the Flatiron EPUB in the first page"
    );
}

/// Manual smoke test for the reported Mimic search: the indexed page is a
/// French translation, so the English EPUB only arrives via the text-search
/// fallback. Run with:
/// `cargo test --test acquisition live_mimic -- --ignored --nocapture`
#[test]
#[ignore = "network: run manually before a release"]
fn live_mimic_search_returns_the_english_epub() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let provider = LibgenProvider::new().expect("provider");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            title: "mimic".into(),
            author: "Daniel cole".into(),
            ..SearchQuery::default()
        }))
        .expect("live search");
    println!(
        "{} results, total {}, from {}",
        page.results.len(),
        page.total,
        page.source_mirror
    );
    assert!(
        page.results.iter().any(|result| {
            result.md5 == "45724eeb7bc540c4671dd07d140040a4" && result.title == "Mimic"
        }),
        "expected the English Mimic EPUB in the first page: {:?}",
        page.results
            .iter()
            .map(|result| result.title.as_str())
            .collect::<Vec<_>>()
    );
}

/// Manual smoke test for the live cover path. Ignored so CI stays offline.
/// Run with:
/// `cargo test --test acquisition live_cover -- --ignored --nocapture`
#[test]
#[ignore = "network: run manually before a release"]
fn live_cover_preview_returns_the_flatiron_cover() {
    let (_dir, path) = database();
    let api = Api::open(&path).expect("api");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(api.search_libgen(rock_paper_scissors()))
        .expect("live search");
    let row = page
        .results
        .iter()
        .find(|result| result.md5 == "a1423442916f2f3def9517a3bf4dee48")
        .expect("the Flatiron EPUB");
    println!("cover url: {:?}", row.cover_url);
    let outcome = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "full"))
        .expect("cover");
    match outcome {
        ResultCover::Found {
            data_url,
            source,
            width,
            height,
        } => {
            println!(
                "found {}x{} from {source}, data url {} bytes",
                width,
                height,
                data_url.len()
            );
            assert!(data_url.starts_with("data:image/jpeg;base64,"));
            assert!(width >= 200 && height >= 300);
        }
        other => panic!("expected the live cover, got {other:?}"),
    }

    let thumb = runtime
        .block_on(api.result_cover(&row.md5, row.cover_url.as_deref(), "thumb"))
        .expect("thumb");
    match thumb {
        ResultCover::Found {
            data_url,
            width,
            height,
            ..
        } => {
            println!(
                "thumb {}x{}, data url {} bytes",
                width,
                height,
                data_url.len()
            );
            assert!(data_url.starts_with("data:image/jpeg;base64,"));
            assert!(width >= 50 && height >= 80);
        }
        other => panic!("expected the live thumbnail, got {other:?}"),
    }
}

#[test]
fn a_title_is_indexed_to_the_works_isbns_before_the_mirror_is_asked() {
    let libgen = FakeServer::start(vec![Reply::Html(PAGE_DUNE.to_owned())]);
    let index = FakeServer::start(vec![Reply::Html(OPEN_LIBRARY_DUNE.to_owned())]);
    let provider = provider(vec![&libgen])
        .with_open_library_base(index.base.clone())
        .expect("index");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            query: "Dune".into(),
            ..SearchQuery::default()
        }))
        .expect("search");

    assert_eq!(page.results.len(), 2, "the mirror page is still filtered");
    assert!(page.results.iter().all(|row| row.title == "Dune"));

    let index_requests = index.requests();
    assert_eq!(index_requests.len(), 1);
    let request = index_requests[0].to_ascii_lowercase();
    assert!(request.starts_with("get /search.json?"), "{request}");
    assert!(request.contains("q=dune"), "{request}");
    assert!(request.contains("fields=key%2ctitle"), "{request}");

    let mirror_requests = libgen.requests();
    assert_eq!(mirror_requests.len(), 1);
    let request = mirror_requests[0].to_ascii_lowercase();
    assert!(request.contains("columns%5b%5d=i"), "{request}");
    assert!(
        request.contains("req=9780441172719%7c9780593099322"),
        "the exact work's ISBNs, not the whole text search: {request}"
    );
}

/// Open Library's answer for Daniel Cole's *Mimic* (live, 2026-12-09): the
/// Orion ISBNs of the English editions.
const OPEN_LIBRARY_MIMIC: &str = r#"{
  "docs": [
    {"key": "/works/OL25314956W", "title": "Mimic", "author_name": ["Daniel Cole"], "first_publish_year": 2021, "isbn": ["9781409198024", "1409198006", "9781409198000", "1409198014", "1409198022", "9781409198017"]}
  ]
}"#;

#[test]
fn an_isbn_page_for_a_translation_does_not_hide_the_named_book() {
    // Libgen's French *Pietà* edition carries Mimic's Orion ISBNs in its
    // identifier list, so the ISBN batch answers with French files titled
    // Pietà. That page must not be accepted as the answer to "Mimic by
    // Daniel Cole": the mirror's own text search, which does hold the
    // English Mimic EPUBs, has to run instead.
    let libgen = FakeServer::start(vec![
        Reply::Html(MIMIC_PIETA_ISBN.to_owned()),
        Reply::Html(MIMIC_TEXT.to_owned()),
    ]);
    let index = FakeServer::start(vec![Reply::Html(OPEN_LIBRARY_MIMIC.to_owned())]);
    let provider = provider(vec![&libgen])
        .with_open_library_base(index.base.clone())
        .expect("index");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            title: "Mimic".into(),
            author: "Daniel Cole".into(),
            ..SearchQuery::default()
        }))
        .expect("search");

    assert!(
        page.results.iter().all(|row| row.title == "Mimic"),
        "the named book, not its French translation: {:?}",
        page.results
            .iter()
            .map(|row| row.title.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        page.results.iter().any(|row| {
            row.md5 == "45724eeb7bc540c4671dd07d140040a4"
                && row.language.as_deref() == Some("English")
                && row.extension == "epub"
        }),
        "the English EPUB Libgen holds: {:?}",
        page.results
            .iter()
            .map(|row| row.md5.as_str())
            .collect::<Vec<_>>()
    );

    let mirror_requests = libgen.requests();
    assert_eq!(mirror_requests.len(), 2, "ISBN batch, then the text search");
    let first = mirror_requests[0].to_ascii_lowercase();
    assert!(first.contains("columns%5b%5d=i"), "{first}");
    assert!(first.contains("9781409198000"), "{first}");
    let second = mirror_requests[1].to_ascii_lowercase();
    assert!(second.contains("req=mimic+daniel+cole"), "{second}");
    assert!(second.contains("columns%5b%5d=t"), "{second}");
    assert!(second.contains("columns%5b%5d=a"), "{second}");
}

#[test]
fn mimic_search_on_the_real_pages_finds_the_english_epub() {
    // The untrimmed libgen.li pages for this query (captured 2026-12-09):
    // the ISBN batch answers with French Pietà, the text search with the
    // English and Dutch Mimic files. Casing is the reporter's own.
    let libgen = FakeServer::start(vec![
        Reply::Html(MIMIC_LIVE_ISBN.to_owned()),
        Reply::Html(MIMIC_LIVE_TEXT.to_owned()),
    ]);
    let index = FakeServer::start(vec![Reply::Html(OPEN_LIBRARY_MIMIC.to_owned())]);
    let provider = provider(vec![&libgen])
        .with_open_library_base(index.base.clone())
        .expect("index");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            title: "mimic".into(),
            author: "Daniel cole".into(),
            ..SearchQuery::default()
        }))
        .expect("search");

    assert_eq!(page.total, 7);
    assert_eq!(page.rows_returned, 7);
    assert_eq!(page.unsupported_rows, 1, "the English MOBI is dropped");
    assert!(page.results.iter().all(|row| row.title == "Mimic"));
    assert!(
        page.results
            .iter()
            .any(|row| row.md5 == "45724eeb7bc540c4671dd07d140040a4"),
        "the English EPUB: {:?}",
        page.results
            .iter()
            .map(|row| row.md5.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(libgen.requests().len(), 2, "ISBN batch, then text search");
}

#[test]
fn advanced_title_and_author_use_the_index_fields() {
    let libgen = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let index = FakeServer::start(vec![Reply::Html(
        r#"{"docs":[{"title":"Rock Paper Scissors","isbn":["9781250260813"]}]}"#.to_owned(),
    )]);
    let provider = provider(vec![&libgen])
        .with_open_library_base(index.base.clone())
        .expect("index");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    runtime
        .block_on(provider.search(&rock_paper_scissors()))
        .expect("search");

    let requests = index.requests();
    let line = requests[0]
        .lines()
        .next()
        .expect("request line")
        .to_ascii_lowercase();
    assert!(line.contains("title=rock+paper+scissors"), "{line}");
    assert!(line.contains("author=alice+feeney"), "{line}");
    assert!(
        !line.contains("q="),
        "field search, not the basic box: {line}"
    );
}

#[test]
fn an_empty_index_falls_back_to_the_mirror_text_search() {
    let libgen = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let index = FakeServer::start(vec![Reply::Html(r#"{"docs":[]}"#.to_owned())]);
    let provider = provider(vec![&libgen])
        .with_open_library_base(index.base.clone())
        .expect("index");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            query: "Dune".into(),
            ..SearchQuery::default()
        }))
        .expect("search");

    assert_eq!(page.results.len(), 18);
    assert_eq!(index.requests().len(), 1);
    let request = libgen.requests()[0].to_ascii_lowercase();
    assert!(request.contains("req=dune"), "{request}");
    assert!(
        request.contains("columns%5b%5d=t"),
        "the original text search, not an empty ISBN query: {request}"
    );
}

#[test]
fn an_offline_index_falls_back_to_the_mirror_text_search() {
    let libgen = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let index = FakeServer::start(vec![Reply::Status(503)]);
    let provider = provider(vec![&libgen])
        .with_open_library_base(index.base.clone())
        .expect("index");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            query: "Dune".into(),
            ..SearchQuery::default()
        }))
        .expect("search");

    assert_eq!(page.results.len(), 18);
    assert_eq!(index.requests().len(), 1);
    let request = libgen.requests()[0].to_ascii_lowercase();
    assert!(request.contains("req=dune"), "{request}");
}

#[test]
fn an_explicit_isbn_skips_the_index() {
    let libgen = FakeServer::start(vec![Reply::Html(PAGE_ONE.to_owned())]);
    let index = FakeServer::start(vec![Reply::Html(OPEN_LIBRARY_DUNE.to_owned())]);
    let provider = provider(vec![&libgen])
        .with_open_library_base(index.base.clone())
        .expect("index");
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let page = runtime
        .block_on(provider.search(&SearchQuery {
            isbn: "978-0-441-17271-9".into(),
            ..SearchQuery::default()
        }))
        .expect("search");

    assert_eq!(page.results.len(), 18);
    assert!(index.requests().is_empty(), "an ISBN is already precise");
    let request = libgen.requests()[0].to_ascii_lowercase();
    assert!(request.contains("columns%5b%5d=i"), "{request}");
    assert!(request.contains("req=9780441172719"), "{request}");
}
