//! Offline tests for the Open Library provider's request mapping.
//!
//! The real covers API changed: `/b/id/123-L.jpg` is served, but the old
//! `/b/id:123-L.jpg` form now returns 404. These tests drive the production
//! provider against a local fake server so the mapping cannot regress.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use pocketlibrary_core::{LookupRequest, MetadataProvider, OpenLibraryProvider};

const RPS_ISBN: &str = include_str!("fixtures/openlibrary-rock-paper-scissors-isbn.json");
const RPS_WORK: &str = include_str!("fixtures/openlibrary-rock-paper-scissors-work.json");

#[derive(Clone)]
struct Reply {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Reply {
    fn json(body: &str) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type: "application/json",
            body: body.as_bytes().to_vec(),
        }
    }

    fn image(body: &[u8]) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type: "image/jpeg",
            body: body.to_vec(),
        }
    }

    fn not_found() -> Self {
        Self {
            status: 404,
            reason: "Not Found",
            content_type: "application/json",
            body: b"{\"error\":\"not found\"}".to_vec(),
        }
    }
}

struct FakeServer {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl FakeServer {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(&str) -> Reply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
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

    fn paths(&self) -> Vec<String> {
        self.requests.lock().expect("requests").clone()
    }
}

fn handle(
    mut stream: TcpStream,
    handler: Arc<dyn Fn(&str) -> Reply + Send + Sync>,
    seen: Arc<Mutex<Vec<String>>>,
) {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    }
    let text = String::from_utf8_lossy(&buffer);
    let mut lines = text.lines();
    let path = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or_default()
        .to_owned();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    seen.lock().expect("requests").push(path.clone());

    let reply = handler(&path);
    let mut response = format!("HTTP/1.1 {} {}\r\n", reply.status, reply.reason);
    response.push_str(&format!("Content-Length: {}\r\n", reply.body.len()));
    response.push_str(&format!("Content-Type: {}\r\n", reply.content_type));
    response.push_str("Connection: close\r\n");
    if let Some(agent) = headers.get("user-agent") {
        response.push_str(&format!("X-Saw-User-Agent: {agent}\r\n"));
    }
    response.push_str("\r\n");
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.write_all(&reply.body);
    let _ = stream.flush();
}

fn provider(base: &str) -> OpenLibraryProvider {
    OpenLibraryProvider::with_bases(base, base, base).expect("provider")
}

#[test]
fn title_search_maps_cover_i_and_fetches_the_slashed_cover_path() {
    let search = r#"{"docs":[{"key":"/works/OL59863W","title":"The Dispossessed","author_name":["Ursula K. Le Guin"],"first_publish_year":1974,"cover_i":6979680,"edition_key":["OL60773020M"]}]}"#;
    let server = FakeServer::start(move |path| {
        if path.starts_with("/search.json?") {
            Reply::json(search)
        } else if path == "/b/id/6979680-L.jpg?default=false" {
            Reply::image(b"\xff\xd8\xff\xe0fake-jpeg")
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let candidates = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: None,
            edition_key: None,
            title: "The Dispossessed".to_owned(),
            authors: vec!["Ursula K. Le Guin".to_owned()],
            year: Some(1974),
            include_edition_covers: false,
        }))
        .expect("title lookup");
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].title, "The Dispossessed");
    assert_eq!(candidates[0].cover_keys, vec!["id:6979680"]);

    let bytes = runtime
        .block_on(provider.fetch_cover(candidates[0].cover_keys[0].clone()))
        .expect("fetch cover via id");
    assert!(bytes.starts_with(&[0xff, 0xd8]));
    assert!(
        server
            .paths()
            .iter()
            .any(|path| path == "/b/id/6979680-L.jpg?default=false"),
        "cover request paths were {:?}",
        server.paths()
    );
}

#[test]
fn isbn_and_olid_cover_keys_use_separate_path_segments() {
    let server = FakeServer::start(|path| match path {
        "/b/isbn/9780670839537-L.jpg?default=false" => Reply::image(b"\xff\xd8isbn"),
        "/b/olid/OL52963676M-L.jpg?default=false" => Reply::image(b"\xff\xd8olid"),
        _ => Reply::not_found(),
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");

    runtime
        .block_on(provider.fetch_cover("isbn:9780670839537".to_owned()))
        .expect("fetch cover via isbn");
    runtime
        .block_on(provider.fetch_cover("olid:OL52963676M".to_owned()))
        .expect("fetch cover via olid");

    let paths = server.paths();
    assert!(
        paths
            .iter()
            .any(|path| path == "/b/isbn/9780670839537-L.jpg?default=false"),
        "cover request paths were {paths:?}"
    );
    assert!(
        paths
            .iter()
            .any(|path| path == "/b/olid/OL52963676M-L.jpg?default=false"),
        "cover request paths were {paths:?}"
    );
}

#[test]
fn isbn_edition_without_covers_borrows_the_work_cover() {
    // The UK edition (9780008371005) has no `covers` and no usable isbn/olid
    // cover endpoint, but its work has cover ids. The manual chooser must show
    // that work cover instead of returning an empty result.
    let server = FakeServer::start(move |path| {
        if path == "/isbn/9780008371005.json" {
            Reply::json(RPS_ISBN)
        } else if path == "/works/OL24311121W" {
            Reply::json(RPS_WORK)
        } else if path == "/b/id/10826952-L.jpg?default=false" {
            Reply::image(b"\xff\xd8\xff\xe0rps-work-cover")
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let candidates = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: Some("9780008371005".to_owned()),
            edition_key: None,
            title: "Rock Paper Scissors".to_owned(),
            authors: vec!["Alice Feeney".to_owned()],
            year: Some(2021),
            include_edition_covers: false,
        }))
        .expect("isbn lookup");
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].title, "Rock Paper Scissors");
    assert_eq!(
        candidates[0].cover_keys.first().map(String::as_str),
        Some("id:10826952"),
        "work cover should be tried before the dead isbn/olid fallbacks: {:?}",
        candidates[0].cover_keys
    );

    let bytes = runtime
        .block_on(provider.fetch_cover(candidates[0].cover_keys[0].clone()))
        .expect("fetch work cover");
    assert!(bytes.starts_with(&[0xff, 0xd8]));
    assert!(
        server
            .paths()
            .iter()
            .any(|path| path == "/b/id/10826952-L.jpg?default=false"),
        "cover request paths were {:?}",
        server.paths()
    );
}

#[test]
fn isbn_lookup_keeps_edition_cover_keys() {
    let edition = r#"{"key":"/books/OL52963676M","title":"Needful Things","covers":[14651900],"works":[{"key":"/works/OL81607W"}],"publishers":["Viking"],"publish_date":"1991"}"#;
    let server = FakeServer::start(move |path| {
        if path == "/isbn/9780670839537.json" {
            Reply::json(edition)
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let candidates = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: Some("9780670839537".to_owned()),
            edition_key: None,
            title: String::new(),
            authors: Vec::new(),
            year: None,
            include_edition_covers: false,
        }))
        .expect("isbn lookup");
    assert_eq!(candidates.len(), 1);
    assert!(candidates[0].cover_keys.contains(&"id:14651900".to_owned()));
    assert!(
        candidates[0]
            .cover_keys
            .contains(&"isbn:9780670839537".to_owned())
    );
}

#[test]
fn a_subtitle_or_series_suffix_does_not_break_the_title_search() {
    // Regression: the cover chooser sent the catalogue's raw title to
    // `title:`, so a UK jacket subtitle or a series parenthetical produced
    // zero results for a book Open Library holds. Only the search text may be
    // trimmed; the candidate keeps the provider's own title.
    let search = r#"{"docs":[{"key":"/works/OL27411902W","title":"Everyone in My Family Has Killed Someone","author_name":["Benjamin Stevenson"],"first_publish_year":2022,"cover_i":13260574,"edition_key":["OL38153839M"]}]}"#;
    let server = FakeServer::start(move |path| {
        if path.starts_with("/search.json?") {
            Reply::json(search)
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");

    for title in [
        "Everyone in My Family Has Killed Someone: The most gripping, twisty murder mystery thriller of the year",
        "Everyone in My Family Has Killed Someone (Everyone in My Family Has Killed Someone, #1)",
    ] {
        let candidates = runtime
            .block_on(provider.lookup(LookupRequest {
                isbn: None,
                edition_key: None,
                title: title.to_owned(),
                authors: vec!["Benjamin Stevenson".to_owned()],
                year: Some(2022),
                include_edition_covers: false,
            }))
            .expect("title lookup");
        assert_eq!(candidates.len(), 1, "no candidate for {title}");
        assert_eq!(
            candidates[0].title, "Everyone in My Family Has Killed Someone",
            "the provider's title is shown as-is"
        );
        assert_eq!(candidates[0].cover_keys, vec!["id:13260574"]);
    }

    let searches: Vec<String> = server
        .paths()
        .into_iter()
        .filter(|path| path.starts_with("/search.json?"))
        .collect();
    assert_eq!(searches.len(), 2);
    for path in searches {
        let query = path
            .split("q=")
            .nth(1)
            .expect("q parameter")
            .split('&')
            .next()
            .expect("query value");
        let query = url_decode(query);
        assert_eq!(
            query, "title:Everyone in My Family Has Killed Someone author:Benjamin Stevenson",
            "the subtitle must not reach the search index"
        );
    }
}

#[test]
fn an_unknown_isbn_falls_back_to_the_title_and_author_search() {
    // A phone's ISBN is one key, not the book. A 404 must not end the search
    // when the title and author can still find the work.
    let search = r#"{"docs":[{"key":"/works/OL27411902W","title":"Everyone in My Family Has Killed Someone","author_name":["Benjamin Stevenson"],"first_publish_year":2022,"cover_i":13260574}]}"#;
    let server = FakeServer::start(move |path| {
        if path == "/isbn/9780000000002.json" {
            Reply::not_found()
        } else if path.starts_with("/search.json?") {
            Reply::json(search)
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let candidates = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: Some("9780000000002".to_owned()),
            edition_key: None,
            title: "Everyone in My Family Has Killed Someone".to_owned(),
            authors: vec!["Benjamin Stevenson".to_owned()],
            year: None,
            include_edition_covers: false,
        }))
        .expect("isbn lookup with fallback");
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].cover_keys, vec!["id:13260574"]);
    assert!(
        server
            .paths()
            .iter()
            .any(|path| path.starts_with("/search.json?")),
        "the fallback search was not made: {:?}",
        server.paths()
    );
}

#[test]
fn an_unknown_isbn_without_a_title_still_reports_not_found() {
    let server = FakeServer::start(|_| Reply::not_found());
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let error = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: Some("9780000000002".to_owned()),
            edition_key: None,
            title: String::new(),
            authors: Vec::new(),
            year: None,
            include_edition_covers: false,
        }))
        .expect_err("an empty request cannot fall back");
    assert_eq!(error.code(), "not_found");
}

fn url_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = &value[index + 1..index + 3];
                out.push(u8::from_str_radix(hex, 16).expect("percent escape"));
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).expect("utf-8 query")
}

#[test]
fn an_author_form_open_library_does_not_use_falls_back_to_the_title() {
    // Open Library files Alex North under Steve Mosby, so
    // `title:The Whisper Man author:Alex North` is empty. The jacket is still
    // there under the title alone, and the chooser shows its author and year.
    let empty = r#"{"docs":[]}"#;
    let search = r#"{"docs":[{"key":"/works/OL20094468W","title":"The Whisper Man","author_name":["Steve Mosby"],"first_publish_year":2019,"cover_i":8758647},{"key":"/works/OL28616516W","title":"Chained Man","author_name":["Gerald Verner"],"first_publish_year":2013,"cover_i":14449904}]}"#;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&seen);
    let server = FakeServer::start(move |path| {
        if path.starts_with("/search.json?") {
            recorded.lock().expect("record").push(path.to_owned());
            if path.contains("author%3AAlex") {
                Reply::json(empty)
            } else {
                Reply::json(search)
            }
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let candidates = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: None,
            edition_key: None,
            title: "The Whisper Man".to_owned(),
            authors: vec!["Alex North".to_owned()],
            year: Some(2019),
            include_edition_covers: false,
        }))
        .expect("title lookup");
    assert_eq!(
        candidates.len(),
        1,
        "a title-only retry keeps the title's book"
    );
    assert_eq!(candidates[0].cover_keys, vec!["id:8758647"]);

    let paths = seen.lock().expect("paths").clone();
    assert_eq!(
        paths.len(),
        2,
        "expected a retry without the author: {paths:?}"
    );
    assert!(paths[1].contains("q=title%3AThe+Whisper+Man&"));
}

#[test]
fn the_chooser_also_gets_the_other_editions_jackets() {
    // A work carries one cover id; the UK and US jackets live on its editions.
    // The manual chooser asks for them so the reader can tell the editions
    // apart; the automatic path does not (see `include_edition_covers`).
    let search = r#"{"docs":[{"key":"/works/OL27411902W","title":"Everyone in My Family Has Killed Someone","author_name":["Benjamin Stevenson"],"first_publish_year":2022,"cover_i":13260574}]}"#;
    let editions = r#"{"entries":[{"key":"/books/OL1M","covers":[14652554]},{"key":"/books/OL2M","covers":[13260574,15264016]},{"key":"/books/OL3M","covers":[]}]}"#;
    let server = FakeServer::start(move |path| {
        if path.starts_with("/search.json?") {
            Reply::json(search)
        } else if path.starts_with("/works/OL27411902W/editions.json") {
            Reply::json(editions)
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let candidates = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: None,
            edition_key: None,
            title: "Everyone in My Family Has Killed Someone".to_owned(),
            authors: vec!["Benjamin Stevenson".to_owned()],
            year: Some(2022),
            include_edition_covers: true,
        }))
        .expect("title lookup");
    assert_eq!(candidates.len(), 1);
    assert_eq!(
        candidates[0].cover_keys,
        vec![
            "id:13260574".to_owned(),
            "id:14652554".to_owned(),
            "id:15264016".to_owned()
        ],
        "the work jacket first, then the editions' jackets, without repeats"
    );
}

#[test]
fn an_edition_list_that_cannot_be_read_still_leaves_the_work_jacket() {
    let search = r#"{"docs":[{"key":"/works/OL1W","title":"The Dispossessed","author_name":["Ursula K. Le Guin"],"cover_i":6979680}]}"#;
    let server = FakeServer::start(move |path| {
        if path.starts_with("/search.json?") {
            Reply::json(search)
        } else {
            Reply::not_found()
        }
    });
    let provider = provider(&server.base);
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let candidates = runtime
        .block_on(provider.lookup(LookupRequest {
            isbn: None,
            edition_key: None,
            title: "The Dispossessed".to_owned(),
            authors: vec!["Ursula K. Le Guin".to_owned()],
            year: Some(1974),
            include_edition_covers: true,
        }))
        .expect("title lookup");
    assert_eq!(candidates[0].cover_keys, vec!["id:6979680"]);
}
