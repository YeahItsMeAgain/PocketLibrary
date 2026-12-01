//! Offline tests for the AudiobookBay source: the real page shapes, the
//! lowercase search, the title oracle for a dropped query, detail-page hashes
//! and trackers, the locally built magnet, the four mirror outcomes and the
//! ordering. Every request goes to a local stub; no test uses the network and
//! no provider sleeps.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use pocketlibrary_core::acquisition::audiobookbay::{
    AudiobookBayProvider, FailureKind, MirrorSelector, Outcome, SearchParse, discovered_bases,
    install_shared, magnet, parse_detail_page, parse_detail_page_at, parse_search_page,
    search_term,
};
use pocketlibrary_core::{
    Api, ArchiveProvider, CoverSize, IpaudioProvider, LibgenProvider, MediaFilter, MediaKind,
    ResultCover, SearchQuery, SourceReportState,
};

const SEARCH: &str = include_str!("fixtures/audiobookbay-search.html");
const DETAIL: &str = include_str!("fixtures/audiobookbay-detail.html");
const FRONT_PAGE: &str = include_str!("fixtures/audiobookbay-front-page.html");
/// Captured from https://audiobookbay.lu on 2026-12-01: the markup the owner
/// hit on the device, with the `h1.archiveTitle` and two real posts.
const LIVE_SEARCH: &str = include_str!("fixtures/audiobookbay-search-live.html");
/// The same day's detail page for the first result. `Bit Rate:` with a space
/// is the current label; the hash, trackers and jacket are unchanged.
const LIVE_DETAIL: &str = include_str!("fixtures/audiobookbay-detail-live.html");
const WHISPER_HASH: &str = "fb282158d46a03cbca83e3fe655f1f3159928f2e";
const SHADOWS_HASH: &str = "4e6990d1439d43e797c1a75d27f11150caf13b5a";
const DUNE_HASH: &str = "061850EAD3EB6F1C5C6D8420211B4BBF2D4EE3E2";

// ---------------------------------------------------------------------------
// Local HTTP stub
// ---------------------------------------------------------------------------

struct Reply {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

impl Reply {
    fn html(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type: "text/html; charset=UTF-8",
            body: body.into().into_bytes(),
        }
    }

    fn image(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type: "image/jpeg",
            body,
        }
    }

    fn status(status: u16, reason: &'static str) -> Self {
        Self {
            status,
            reason,
            content_type: "text/html; charset=UTF-8",
            body: Vec::new(),
        }
    }
}

struct Stub {
    base: String,
    paths: Arc<Mutex<Vec<String>>>,
}

fn start<F>(handler: F) -> Stub
where
    F: Fn(&str) -> Reply + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
    let base = format!("http://{}", listener.local_addr().expect("local address"));
    let paths = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&paths);
    let handler: Arc<dyn Fn(&str) -> Reply + Send + Sync> = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let paths = Arc::clone(&recorded);
            let handler = Arc::clone(&handler);
            thread::spawn(move || serve(stream, &paths, handler));
        }
    });
    Stub { base, paths }
}

fn serve(
    mut stream: TcpStream,
    paths: &Mutex<Vec<String>>,
    handler: Arc<dyn Fn(&str) -> Reply + Send + Sync>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buffer.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    }
    let request = String::from_utf8_lossy(&buffer);
    let path = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_owned();
    paths.lock().expect("paths").push(path.clone());
    let reply = handler(&path);
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reply.status,
        reply.reason,
        reply.content_type,
        reply.body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(&reply.body);
    let _ = stream.flush();
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Runtime::new()
        .expect("runtime")
        .block_on(future)
}

fn provider(base: &str) -> AudiobookBayProvider {
    AudiobookBayProvider::with_bases_unpaced(vec![base.to_owned()]).expect("provider")
}

fn query(term: &str) -> SearchQuery {
    SearchQuery {
        title: term.to_owned(),
        media: MediaFilter::Audio,
        ..SearchQuery::default()
    }
}

fn shadows_detail() -> String {
    DETAIL
        .replace(WHISPER_HASH, SHADOWS_HASH)
        .replace("The Whisper Man - Alex North", "The Shadows - Alex North")
}

// ---------------------------------------------------------------------------
// Parsing and the magnet
// ---------------------------------------------------------------------------

#[test]
fn the_search_fixture_carries_plain_and_base64_cards() {
    let parse = parse_search_page(SEARCH, "https://audiobookbay.lu", "the whisper man");
    let SearchParse::Rows { title, rows } = parse else {
        panic!("expected rows, got {parse:?}");
    };
    assert_eq!(title, "The Whisper Man Audiobook");
    assert_eq!(rows.len(), 2, "the base64 card is a row too");
    assert_eq!(rows[0].title, "The Whisper Man - Alex North");
    assert_eq!(rows[0].format.as_deref(), Some("m4b"));
    assert_eq!(rows[0].bitrate_kbps, Some(128));
    assert_eq!(rows[0].size_text.as_deref(), Some("537.32 MBs"));
    assert_eq!(rows[0].size_bytes, Some(563_420_856));
    assert_eq!(rows[0].year, Some(2022));
    assert_eq!(rows[0].language.as_deref(), Some("English"));
    assert_eq!(
        rows[0].cover_url.as_deref(),
        Some("https://m.media-amazon.com/images/I/41CKlAlDclL.jpg"),
        "the post's own image is the jacket"
    );
    assert_eq!(rows[1].cover_url, None, "a post without an image has none");
    assert_eq!(
        rows[0].url,
        "https://audiobookbay.lu/abss/them-whisper-man-alex-north-3/"
    );

    assert_eq!(rows[1].title, "The Shadows - Alex North");
    assert_eq!(rows[1].format.as_deref(), Some("mp3"));
    assert_eq!(
        rows[1].url,
        "https://audiobookbay.lu/abss/thep-shadows-alex-north/"
    );
    assert_eq!(rows[1].size_text.as_deref(), Some("538.78 MBs"));
    assert_eq!(rows[1].size_bytes, Some(564_951_777));
}

#[test]
fn a_capitalised_query_is_folded_before_it_is_sent() {
    let query = SearchQuery {
        title: "Project Hail Mary".into(),
        ..SearchQuery::default()
    };
    assert_eq!(search_term(&query).as_deref(), Some("project hail mary"));
    let query = SearchQuery {
        title: "  Everyone in My Family Has Killed Someone!  ".into(),
        ..SearchQuery::default()
    };
    assert_eq!(
        search_term(&query).as_deref(),
        Some("everyone in my family has killed someone")
    );
}

#[test]
fn the_front_page_title_is_a_dropped_search_not_an_empty_one() {
    let parse = parse_search_page(FRONT_PAGE, "https://audiobookbay.lu", "project hail mary");
    let SearchParse::Dropped { title } = parse else {
        panic!("expected a dropped search, got {parse:?}");
    };
    assert_eq!(title, "Unabridged Audiobooks Free Download");
}

#[test]
fn a_real_title_with_no_posts_is_an_honest_empty_page() {
    let body = "<html><head><title>Nothing At All Audiobook</title></head><body></body></html>";
    assert!(matches!(
        parse_search_page(body, "https://audiobookbay.lu", "nothing at all"),
        SearchParse::Empty { .. }
    ));
}

#[test]
fn a_query_with_nothing_to_fold_is_an_empty_page_not_an_error() {
    let stub = start(|_| Reply::status(500, "Internal Server Error"));
    let query = SearchQuery {
        title: "!!!".into(),
        media: MediaFilter::Audio,
        ..SearchQuery::default()
    };
    let page = block_on(provider(&stub.base).search(&query)).expect("an empty page");
    assert!(page.results.is_empty());
    assert!(
        stub.paths.lock().expect("paths").is_empty(),
        "an unfetchable term must not reach the network"
    );
    assert_eq!(
        search_term(&SearchQuery {
            author: "Frank Herbert".into(),
            ..SearchQuery::default()
        })
        .as_deref(),
        Some("frank herbert"),
        "an author-only query is still a search"
    );
}

#[test]
fn a_detail_page_without_a_title_or_author_is_not_a_panic() {
    let body = format!(
        "<html><body><table><tr><td>Info Hash:</td><td>{DUNE_HASH}</td></tr></table></body></html>"
    );
    let detail = parse_detail_page(&body).expect("a hash is enough to be a detail");
    assert_eq!(detail.title, "");
    assert!(detail.authors.is_empty());
    assert_eq!(detail.info_hash, DUNE_HASH);
}

#[test]
fn the_detail_fixture_yields_the_hash_trackers_and_metadata() {
    let detail = parse_detail_page(DETAIL).expect("detail");
    assert_eq!(detail.info_hash, "FB282158D46A03CBCA83E3FE655F1F3159928F2E");
    assert_eq!(
        detail.trackers,
        vec![
            "http://tracker.files.fm:6969/announce".to_owned(),
            "udp://tracker.opentrackr.org:1337/announce".to_owned(),
            "udp://open.stealth.si:80/announce".to_owned(),
        ],
        "the duplicate announce row is removed, page order is kept"
    );
    assert_eq!(detail.title, "The Whisper Man - Alex North");
    assert_eq!(detail.format.as_deref(), Some("m4b"));
    assert_eq!(detail.bitrate_kbps, Some(128));
    assert_eq!(detail.size_bytes, Some(563_420_856));
    assert_eq!(detail.authors, vec!["Alex North"]);
    assert_eq!(detail.narrator.as_deref(), Some("Christopher Eccleston"));
    assert_eq!(detail.language.as_deref(), Some("English"));
    assert_eq!(
        detail.cover_url.as_deref(),
        Some("https://m.media-amazon.com/images/I/41CKlAlDclL.jpg")
    );
}

#[test]
fn the_live_detail_table_does_not_swallow_the_tail_into_the_size() {
    let detail =
        parse_detail_page(include_str!("fixtures/audiobookbay-detail-table.html")).expect("detail");
    assert_eq!(detail.title, "Dune - Frank Herbert");
    assert_eq!(detail.size_text.as_deref(), Some("1.26 GBs"));
    assert_eq!(detail.size_bytes, Some(1_352_914_698));
    assert_eq!(
        detail.narrator.as_deref(),
        Some("Dylan Reilly Fitzpatrick, Imani Jade Powers, Scott Brick")
    );
    assert_eq!(detail.authors, vec!["Frank Herbert"]);
    assert_eq!(detail.format.as_deref(), Some("m4b"));
    assert_eq!(detail.bitrate_kbps, Some(128));
    assert_eq!(detail.language.as_deref(), Some("English"));
    assert_eq!(detail.info_hash, "0A5738770CA2ECB912DF757BFDF53F055F7710FB");
    assert_eq!(
        detail.trackers,
        vec![
            "udp://tracker.torrent.eu.org:451/announce".to_owned(),
            "udp://tracker.opentrackr.org:1337/announce".to_owned(),
        ]
    );
}

#[test]
fn the_hash_row_prefers_the_second_cell_over_a_hidden_last_one() {
    let body = r#"
      <html><body><table>
        <tr><td>Info Hash:</td><td>0123456789abcdef0123456789abcdef01234567</td><td style="display:none">decoy</td></tr>
        <tr><td>Torrent Download</td><td><a href="/downld0">Torrent</a></td><td style="display:none"></td></tr>
      </table></body></html>"#;
    let detail = parse_detail_page(body).expect("detail");
    assert_eq!(detail.info_hash, "0123456789ABCDEF0123456789ABCDEF01234567");
}

#[test]
fn a_sixty_four_character_hash_is_accepted_and_uppercased() {
    let v2 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let body = format!(
        "<html><body><table><tr><td>Info Hash:</td><td>{v2}</td></tr></table></body></html>"
    );
    let detail = parse_detail_page(&body).expect("detail");
    assert_eq!(detail.info_hash, v2.to_ascii_uppercase());
}

// ---------------------------------------------------------------------------
// The live markup (captured 2026-12-01)
// ---------------------------------------------------------------------------

#[test]
fn the_current_search_markup_still_parses() {
    let parse = parse_search_page(LIVE_SEARCH, "https://audiobookbay.lu", "dune");
    let SearchParse::Rows { rows, .. } = parse else {
        panic!("expected rows, got {parse:?}");
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Dune - Frank Herbert");
    assert_eq!(
        rows[0].url,
        "https://audiobookbay.lu/abss/dune-frank-herbert-2/"
    );
    assert_eq!(rows[0].format.as_deref(), Some("m4b"));
    assert_eq!(rows[0].size_text.as_deref(), Some("1.12 GBs"));
    assert_eq!(rows[0].size_bytes, Some(1_202_590_843));
    assert_eq!(rows[0].year, Some(2025));
    assert_eq!(rows[0].language.as_deref(), Some("English"));
    assert_eq!(
        rows[0].cover_url.as_deref(),
        Some("https://m.media-amazon.com/images/I/71-1WBgjGoL._SL1500_.jpg")
    );
    // A search post prints no author line. That is unknown, not a reason to
    // drop the row or to panic.
    assert!(rows[0].authors.is_empty());
    assert_eq!(rows[1].title, "Herejes de Dune - Frank Herbert");
    assert_eq!(rows[1].format.as_deref(), Some("mp3"));
    assert_eq!(rows[1].size_bytes, Some(684_363_612));
}

#[test]
fn the_current_detail_markup_keeps_the_hash_trackers_size_and_jacket() {
    let detail = parse_detail_page_at(
        LIVE_DETAIL,
        "https://audiobookbay.lu/abss/dune-frank-herbert-2/",
    )
    .expect("detail");
    assert_eq!(detail.title, "Dune - Frank Herbert");
    assert_eq!(detail.info_hash, DUNE_HASH);
    assert_eq!(detail.format.as_deref(), Some("m4b"));
    // The live body says `Bit Rate:`; the value is real and should survive.
    assert_eq!(detail.bitrate_kbps, Some(125));
    assert_eq!(detail.size_text.as_deref(), Some("1.12 GBs"));
    assert_eq!(detail.size_bytes, Some(1_202_590_843));
    assert_eq!(detail.authors, vec!["Frank Herbert"]);
    assert!(
        detail
            .narrator
            .as_deref()
            .is_some_and(|narrator| narrator.contains("Scott Brick")),
        "{:?}",
        detail.narrator
    );
    assert_eq!(detail.trackers.len(), 10, "{:?}", detail.trackers);
    assert_eq!(detail.trackers[0], "http://bt.okmp3.ru:2710/announce");
    assert_eq!(
        detail.cover_url.as_deref(),
        Some("https://m.media-amazon.com/images/I/71-1WBgjGoL._SL1500_.jpg")
    );
}

#[test]
fn a_live_shaped_answer_resolves_to_a_downloadable_row() {
    let search = LIVE_SEARCH.to_owned();
    let detail = LIVE_DETAIL.to_owned();
    let stub = start(move |path| {
        if path.starts_with("/?s=dune") {
            Reply::html(&search)
        } else if path.starts_with("/abss/dune-frank-herbert-2/") {
            Reply::html(&detail)
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let page = block_on(provider(&stub.base).search(&query("Dune"))).expect("search");

    let row = page.results.first().expect("the Dune row");
    assert_eq!(row.title, "Dune - Frank Herbert");
    assert_eq!(
        row.md5,
        format!("torrent:{}", DUNE_HASH.to_ascii_lowercase())
    );
    assert_eq!(row.infohash.as_deref(), Some(DUNE_HASH));
    assert_eq!(row.media, MediaKind::Torrent);
    assert_eq!(row.size_text, "1.12 GBs");
    assert_eq!(row.size_bytes, Some(1_202_590_843));
    assert_eq!(row.extension, "m4b");
    assert_eq!(row.authors, vec!["Frank Herbert"]);
    assert_eq!(
        row.cover_url.as_deref(),
        Some("https://m.media-amazon.com/images/I/71-1WBgjGoL._SL1500_.jpg")
    );
    // The queue's first route is the cache; the magnet is the fallback the
    // page never printed.
    assert_eq!(
        row.mirrors[0].url,
        format!(
            "https://itorrents.net/torrent/{}.torrent",
            DUNE_HASH.to_ascii_lowercase()
        )
    );
    assert!(
        row.mirrors[1]
            .url
            .starts_with(&format!("magnet:?xt=urn:btih:{DUNE_HASH}&dn=")),
        "{}",
        row.mirrors[1].url
    );
    assert!(
        row.mirrors[1]
            .url
            .contains("&tr=http%3A%2F%2Fbt.okmp3.ru%3A2710%2Fannounce"),
        "the page's own tracker is in the magnet"
    );
    assert!(!row.trackers.is_empty(), "the queue gets the trackers");
    // The site publishes no seeders or leechers on either page. The wire must
    // not grow an invented zero; the sort only offers Seeders when a row
    // really carries a count.
    let json = serde_json::to_value(row).expect("row json");
    assert!(json.get("seeders").is_none());
    assert!(json.get("leechers").is_none());

    let paths = stub.paths.lock().expect("paths").clone();
    assert_eq!(
        paths.first().map(String::as_str),
        Some("/?s=dune&tt=1"),
        "page one must ask for /?s=: a target with no path is a 400 at nginx"
    );
}

#[test]
fn the_magnet_puts_the_page_trackers_first_and_uppercases_the_hash() {
    let trackers = vec![
        "http://tracker.files.fm:6969/announce".to_owned(),
        "udp://tracker.opentrackr.org:1337/announce".to_owned(),
    ];
    let built = magnet(WHISPER_HASH, "The Whisper Man - Alex North", &trackers);
    assert!(built.starts_with(&format!(
        "magnet:?xt=urn:btih:{}&dn=The+Whisper+Man+-+Alex+North",
        WHISPER_HASH.to_ascii_uppercase()
    )));
    let first = built
        .find("&tr=http%3A%2F%2Ftracker.files.fm%3A6969%2Fannounce")
        .expect("the page's first tracker");
    let second = built
        .find("&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce")
        .expect("the page's second tracker");
    assert!(first < second);
    assert!(built.contains("&tr=udp%3A%2F%2Fopen.stealth.si%3A80%2Fannounce"));
}

// ---------------------------------------------------------------------------
// The provider, end to end against the fixtures
// ---------------------------------------------------------------------------

#[test]
fn a_search_resolves_each_row_to_a_hash_and_a_queueable_key() {
    let search = SEARCH.to_owned();
    let whisper = DETAIL.to_owned();
    let shadows = shadows_detail();
    let stub = start(move |path| {
        if path.starts_with("/?s=") || path == "/" {
            Reply::html(&search)
        } else if path.starts_with("/abss/them-whisper-man") {
            Reply::html(&whisper)
        } else if path.starts_with("/abss/thep-shadows") {
            Reply::html(&shadows)
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let provider = provider(&stub.base);
    let page = block_on(provider.search(&query("The Whisper Man"))).expect("search");

    assert_eq!(page.results.len(), 2);
    assert_eq!(page.total, 2);
    let row = page
        .results
        .iter()
        .find(|row| row.title.contains("Whisper"))
        .expect("the Whisper Man row");
    assert_eq!(row.media, MediaKind::Torrent);
    assert_eq!(
        row.infohash.as_deref(),
        Some("FB282158D46A03CBCA83E3FE655F1F3159928F2E")
    );
    assert_eq!(row.md5, format!("torrent:{WHISPER_HASH}"));
    assert_eq!(
        row.mirrors[0].url,
        format!("https://itorrents.net/torrent/{WHISPER_HASH}.torrent")
    );
    assert!(
        row.mirrors[1].url.starts_with(&format!(
            "magnet:?xt=urn:btih:{}&dn=",
            WHISPER_HASH.to_ascii_uppercase()
        )),
        "{}",
        row.mirrors[1].url
    );
    assert_eq!(row.extension, "m4b");
    assert_eq!(row.bitrate_kbps, Some(128));
    assert_eq!(row.size_bytes, Some(563_420_856));
    assert_eq!(row.narrator.as_deref(), Some("Christopher Eccleston"));
    assert_eq!(row.authors, vec!["Alex North"]);
    assert_eq!(row.trackers.len(), 3);

    let paths = stub.paths.lock().expect("paths").clone();
    assert!(
        paths.first().is_some_and(|path| path.starts_with("/?s=")),
        "the request target must have a path before the query: {paths:?}"
    );
    assert!(
        paths.iter().any(|path| path.contains("s=the+whisper+man")),
        "the request must carry the folded term: {paths:?}"
    );
    assert!(
        paths.iter().all(|path| !path.contains("The+Whisper")),
        "the site drops a capitalised query: {paths:?}"
    );
}

#[test]
fn a_parsed_jacket_is_previewed_and_only_the_parsed_url_is_fetched() {
    let cover = include_bytes!("fixtures/cover-320x499.jpg").to_vec();
    let search = SEARCH.replace(
        "https://m.media-amazon.com/images/I/41CKlAlDclL.jpg",
        "/cover.jpg",
    );
    let whisper = DETAIL.replace(
        "https://m.media-amazon.com/images/I/41CKlAlDclL.jpg",
        "/cover.jpg",
    );
    let shadows = shadows_detail();
    let served = cover.clone();
    let stub = start(move |path| {
        if path.starts_with("/?s=") || path == "/" {
            Reply::html(&search)
        } else if path.starts_with("/abss/them-whisper-man") {
            Reply::html(&whisper)
        } else if path.starts_with("/abss/thep-shadows") {
            Reply::html(&shadows)
        } else if path == "/cover.jpg" {
            Reply::image(served.clone())
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let provider = provider(&stub.base);
    let page = block_on(provider.search(&query("The Whisper Man"))).expect("search");
    let row = page
        .results
        .iter()
        .find(|row| row.title.contains("Whisper"))
        .expect("the Whisper Man row");
    let expected = format!("{}/cover.jpg", stub.base);
    assert_eq!(row.cover_url.as_deref(), Some(expected.as_str()));

    let found = block_on(provider.cover(&row.md5, row.cover_url.as_deref(), CoverSize::Full));
    assert!(
        matches!(
            found,
            ResultCover::Found {
                width: 320,
                height: 499,
                ..
            }
        ),
        "{found:?}"
    );

    // The command receives the URL back from the WebView: a URL a search did
    // not print for this row must not be fetched.
    let foreign = block_on(provider.cover(
        &row.md5,
        Some("https://example.com/elsewhere.jpg"),
        CoverSize::Thumb,
    ));
    assert_eq!(foreign, ResultCover::None);
}

#[test]
fn the_four_outcomes_are_reported_apart() {
    let search = SEARCH.to_owned();
    let whisper = DETAIL.to_owned();
    let shadows = shadows_detail();
    let answer = start(move |path| {
        if path.starts_with("/?s=") {
            Reply::html(&search)
        } else if path.starts_with("/abss/them-whisper-man") {
            Reply::html(&whisper)
        } else if path.starts_with("/abss/thep-shadows") {
            Reply::html(&shadows)
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let (result, trace) = block_on(provider(&answer.base).search_with_trace(&query("whisper")));
    assert!(result.is_ok());
    assert_eq!(
        trace.first().map(|(_, outcome)| *outcome),
        Some(Outcome::Answer)
    );

    let empty = start(|_| {
        Reply::html(
            "<html><head><title>Nothing At All Audiobook</title></head><body></body></html>",
        )
    });
    let (result, trace) = block_on(provider(&empty.base).search_with_trace(&query("nothing")));
    assert!(result.expect("empty is not an error").results.is_empty());
    assert_eq!(trace, vec![(empty.base.clone(), Outcome::Empty)]);

    let throttled = start(|_| Reply::status(429, "Too Many Requests"));
    let (result, trace) = block_on(provider(&throttled.base).search_with_trace(&query("whisper")));
    assert!(result.is_err());
    assert_eq!(trace, vec![(throttled.base.clone(), Outcome::Throttled)]);

    let failed = start(|_| Reply::status(500, "Internal Server Error"));
    let (result, trace) = block_on(provider(&failed.base).search_with_trace(&query("whisper")));
    assert!(result.is_err());
    assert_eq!(trace, vec![(failed.base.clone(), Outcome::Failed)]);
}

#[test]
fn a_redirect_shell_moves_to_the_next_base_instead_of_aborting() {
    let search = SEARCH.to_owned();
    let whisper = DETAIL.to_owned();
    let shadows = shadows_detail();
    let dead = start(|_| {
        Reply::html("<html><head><title>Redirecting...</title></head><body></body></html>")
    });
    let good = start(move |path| {
        if path.starts_with("/?s=") {
            Reply::html(&search)
        } else if path.starts_with("/abss/them-whisper-man") {
            Reply::html(&whisper)
        } else if path.starts_with("/abss/thep-shadows") {
            Reply::html(&shadows)
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let provider =
        AudiobookBayProvider::with_bases_unpaced(vec![dead.base.clone(), good.base.clone()])
            .expect("provider");
    let (result, trace) = block_on(provider.search_with_trace(&query("whisper")));
    assert!(result.expect("the live base answers").results.len() == 2);
    assert_eq!(
        trace[0].1,
        Outcome::Failed,
        "the shell is not a dropped query"
    );
    assert_eq!(trace[1], (good.base.clone(), Outcome::Answer));
}

#[test]
fn a_provider_search_that_returns_the_front_page_fails() {
    let front = FRONT_PAGE.to_owned();
    let stub = start(move |_| Reply::html(&front));
    let (result, trace) =
        block_on(provider(&stub.base).search_with_trace(&query("project hail mary")));
    let error = result.expect_err("a dropped query is not an empty page");
    assert!(error.to_string().contains("discarded"), "{error}");
    assert_eq!(trace, vec![(stub.base.clone(), Outcome::Failed)]);
}

#[test]
fn a_matching_row_at_the_bottom_of_the_page_is_resolved_first() {
    let whisper = DETAIL.to_owned();
    let mut rows = String::new();
    for index in 0..8 {
        rows.push_str(&format!(
            r#"<div class="post"><div class="postTitle"><h2><a href="/abss/filler-{index}/">Filler {index}</a></h2></div><div class="postContent">Format: MP3 / Bitrate: 64 Kbps File Size: 10.00 MBs</div></div>"#
        ));
    }
    rows.push_str(
        r#"<div class="post"><div class="postTitle"><h2><a href="/abss/them-whisper-man-alex-north-3/">The Whisper Man - Alex North</a></h2></div><div class="postContent">Format: M4B / Bitrate: 128 Kbps File Size: 537.32 MBs</div></div>"#,
    );
    let search = format!(
        "<html><head><title>The Whisper Man Audiobook</title></head><body>{rows}</body></html>"
    );
    let stub = start(move |path| {
        if path.starts_with("/?s=") {
            Reply::html(&search)
        } else if path.starts_with("/abss/them-whisper-man") {
            Reply::html(&whisper)
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let page = block_on(provider(&stub.base).search(&query("The Whisper Man")))
        .expect("the matching row must not be lost behind the detail limit");
    assert_eq!(page.results.len(), 1);
    assert!(page.results[0].title.contains("Whisper"));
}

// ---------------------------------------------------------------------------
// Ordering and pacing
// ---------------------------------------------------------------------------
#[test]
fn health_https_success_latency_and_order_rank_the_list() {
    let mut selector = MirrorSelector::unpaced(vec![
        "http://b.example".to_owned(),
        "https://a.example".to_owned(),
        "http://c.example".to_owned(),
    ]);
    selector.note_with_latency(
        "http://c.example",
        Outcome::Answer,
        Duration::from_millis(50),
    );
    selector.note_with_latency(
        "http://b.example",
        Outcome::Answer,
        Duration::from_millis(300),
    );
    // The last success becomes the sticky base, so note the HTTPS base last:
    // the test is about the ranking keys, and sticky is exercised separately.
    selector.note_with_latency(
        "https://a.example",
        Outcome::Answer,
        Duration::from_millis(900),
    );
    assert_eq!(
        selector.order(),
        vec!["https://a.example", "http://c.example", "http://b.example"],
        "proven HTTPS first, then latency among equal success"
    );

    // A cooling host stays in the list, at the end.
    selector.note_failure("http://c.example", FailureKind::Server, Duration::ZERO);
    selector.note_failure("http://c.example", FailureKind::Server, Duration::ZERO);
    assert_eq!(selector.order().len(), 3);
    assert_eq!(
        selector.order().last().map(String::as_str),
        Some("http://c.example")
    );
}

#[test]
fn the_pacer_reserves_a_gap_but_the_test_selector_does_not() {
    let mut paced = MirrorSelector::new(vec!["http://a.example".to_owned()]);
    assert!(paced.wait("http://a.example").is_zero());
    assert!(paced.wait("http://a.example") >= Duration::from_millis(1_100));

    let mut unpaced = MirrorSelector::unpaced(vec!["http://a.example".to_owned()]);
    assert!(unpaced.wait("http://a.example").is_zero());
    assert!(unpaced.wait("http://a.example").is_zero());
}

#[test]
fn the_registry_hint_is_additive_and_rejects_junk() {
    let body = r#"{
      "version": 1,
      "audiobookbay": {"mirrors": [
        "audiobookbay.lu",
        "https://audiobookbay.example/",
        "not a host",
        "https://audiobookbay.example/path",
        "127.0.0.1"
      ]}
    }"#;
    assert_eq!(
        discovered_bases(body),
        vec![
            "https://audiobookbay.lu".to_owned(),
            "https://audiobookbay.example".to_owned(),
        ]
    );
    assert!(discovered_bases("{\"audiobookbay\":{}}").is_empty());
    assert!(discovered_bases("not json").is_empty());
    assert!(discovered_bases(FRONT_PAGE).is_empty());
}

// ---------------------------------------------------------------------------
// Audio fan-out
// ---------------------------------------------------------------------------
#[test]
fn an_audio_search_includes_the_audiobookbay_report() {
    let search = SEARCH.to_owned();
    let whisper = DETAIL.to_owned();
    let shadows = shadows_detail();
    let bay = start(move |path| {
        if path.starts_with("/?s=") || path == "/" {
            Reply::html(&search)
        } else if path.starts_with("/abss/them-whisper-man") {
            Reply::html(&whisper)
        } else if path.starts_with("/abss/thep-shadows") {
            Reply::html(&shadows)
        } else {
            Reply::status(404, "Not Found")
        }
    });
    let others = start(|path| {
        if path.starts_with("/advancedsearch.php") {
            Reply::html(r#"{"response":{"numFound":0,"docs":[]}}"#)
        } else if path.starts_with("/wp-json/wp/v2/search") {
            Reply::html("[]")
        } else {
            Reply::status(404, "Not Found")
        }
    });
    assert!(
        install_shared(provider(&bay.base)),
        "this test owns the process-wide install"
    );

    let dir = tempfile::TempDir::new().expect("temp");
    let libgen = LibgenProvider::with_mirrors(vec!["http://127.0.0.1:1".into()]).expect("libgen");
    let archive = ArchiveProvider::with_base(others.base.clone()).expect("archive");
    let ipaudio = IpaudioProvider::with_bases(vec![others.base.clone()]).expect("ipaudio");
    let api = Api::open_with_audio_sources(dir.path().join("library.db"), libgen, archive, ipaudio)
        .expect("api");
    let page = block_on(api.search_audio(query("The Whisper Man"))).expect("audio search");

    assert!(
        page.results
            .iter()
            .any(|row| row.media == MediaKind::Torrent && row.infohash.is_some()),
        "the audiobookbay rows survive the fan-out: {:?}",
        page.results
    );
    let report = page
        .sources
        .iter()
        .find(|report| report.id == "audiobookbay")
        .expect("an audiobookbay report");
    assert_eq!(report.state, SourceReportState::Ok);
    assert_eq!(report.count, 2);
}
