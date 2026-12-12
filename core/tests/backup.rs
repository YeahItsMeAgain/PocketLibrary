//! Backup and restore through the transport-agnostic command API.

mod common;

use std::io::{Cursor, Read, Write};
use std::path::Path;

use common::{FakeDir, database, database_at, minimal_mp3, mp3_duration_ms};
use pocketlibrary_core::spine_width::spine_identity_seed;
use pocketlibrary_core::stack_pose::{
    BandShape, PILE_REFERENCE_YAW_DEG, band_depth_px, band_half_extent_px, band_length_px,
    band_thickness_px, pile_anchor_left_px,
};
use pocketlibrary_core::{
    Api, BACKUP_EXTENSION, BACKUP_FORMAT_VERSION, BookFormat, DownloadRequest, ImportMode,
    NarrationShape, ReadingStatus, ShelfObjectDepth, ShelfObjectKind, SpineStyle,
};
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const OXBLOOD: &str = "#6e2630";

fn source(titles: &[&str]) -> FakeDir {
    let mut source = FakeDir::new();
    for title in titles {
        source = source.file(&format!("{title}.epub"));
    }
    source
}

fn book(api: &Api, title: &str) -> pocketlibrary_core::Book {
    api.list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.title == title)
        .unwrap_or_else(|| panic!("book {title} exists"))
}

/// The first whole stored-x inside a pile top book's surface, from the
/// pile's stated reference-yaw geometry.
fn top_left(api: &Api, stack_id: i64) -> i64 {
    let stack = api
        .list_stacks()
        .expect("stacks")
        .into_iter()
        .find(|stack| stack.stack_id == stack_id)
        .expect("the pile");
    let books = api.list_books().expect("books");
    let bands: Vec<BandShape> = stack
        .bands
        .iter()
        .map(|band| {
            let found = books
                .iter()
                .find(|book| book.id == band.book_id)
                .expect("band book");
            let seed = spine_identity_seed(&found.content_hash, &found.title, &found.authors);
            let length = band_length_px(seed);
            BandShape {
                length_px: length,
                depth_px: band_depth_px(length),
                thickness_px: band_thickness_px(seed),
                yaw_deg: band.yaw_deg,
                dx_px: band.dx_px,
                dz_px: band.dz_px,
            }
        })
        .collect();
    let top = bands.last().expect("the pile has a top band");
    let centre = top.dx_px - pile_anchor_left_px(&bands);
    let half = band_half_extent_px(top.length_px, 0.0, PILE_REFERENCE_YAW_DEG);
    // Stored x is measured from the near-edge datum at the reference
    // yaw, so the extent's left edge in stored space shifts right by it.
    let datum =
        (top.depth_px / 2.0) * (PILE_REFERENCE_YAW_DEG * std::f64::consts::PI / 180.0).sin();
    (centre - half + datum).ceil() as i64
}

fn entry_names(bytes: &[u8]) -> Vec<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("archive is a zip");
    (0..archive.len())
        .map(|index| {
            archive
                .by_index(index)
                .expect("read entry")
                .name()
                .expect("entry name")
                .to_string()
        })
        .collect()
}

fn manifest(bytes: &[u8]) -> Value {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("archive is a zip");
    let mut entry = archive.by_name("manifest.json").expect("manifest exists");
    let mut text = String::new();
    entry.read_to_string(&mut text).expect("read manifest");
    serde_json::from_str(&text).expect("manifest is JSON")
}

fn rewrite_manifest(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("archive is a zip");
    let mut json = String::new();
    archive
        .by_name("manifest.json")
        .expect("manifest exists")
        .read_to_string(&mut json)
        .expect("read manifest");
    let mut value: Value = serde_json::from_str(&json).expect("manifest JSON");
    edit(&mut value);

    let mut output = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut output);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("manifest.json", options)
            .expect("manifest entry");
        zip.write_all(serde_json::to_string(&value).unwrap().as_bytes())
            .expect("write manifest");
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).expect("source entry");
            if entry.name().expect("entry name") == "manifest.json" {
                continue;
            }
            let name = entry.name().expect("entry name").to_string();
            let mut contents = Vec::new();
            entry.read_to_end(&mut contents).expect("read entry");
            zip.start_file(name, options).expect("copy entry");
            zip.write_all(&contents).expect("write entry");
        }
        zip.finish().expect("finish archive");
    }
    output.into_inner()
}

fn archive_with_manifest(json: &str) -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut output);
        zip.start_file(
            "manifest.json",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .expect("manifest entry");
        zip.write_all(json.as_bytes()).expect("write manifest");
        zip.finish().expect("finish archive");
    }
    output.into_inner()
}

fn set_reading_position(path: &Path, hash: &str, progress: f64, last_opened_at: i64) {
    let conn = rusqlite::Connection::open(path).expect("open test database");
    conn.execute(
        "UPDATE reading_state SET progress = ?1, last_opened_at = ?2
         WHERE book_id = (SELECT id FROM books WHERE content_hash = ?3)",
        rusqlite::params![progress, last_opened_at, hash],
    )
    .expect("backdate reading position");
}

fn download_request(title: &str) -> DownloadRequest {
    DownloadRequest {
        md5: "0123456789abcdef0123456789abcdef".to_owned(),
        title: title.to_owned(),
        authors: vec!["An Author".to_owned()],
        year: Some(1974),
        format: BookFormat::Epub,
        source: "Libgen".to_owned(),
        mirror_urls: vec!["https://example.test/ads.php?md5=x".to_owned()],
        cover_url: None,
    }
}

#[test]
fn export_writes_a_versioned_manifest_and_no_book_files() {
    let (_dir, api) = database();
    let source = source(&["alpha", "beta"]);
    api.scan(&source).expect("scan books");
    let alpha = book(&api, "alpha");
    let label = api.create_label("Gothic", OXBLOOD).expect("create label");
    api.attach_label(alpha.id, label.id).expect("attach label");
    api.set_reading_state(alpha.id, ReadingStatus::Reading, 0.4, Some("locator-a"))
        .expect("set reading state");
    api.add_bookmark(alpha.id, r#"{"cfi":"epubcfi(/6/2!)"}"#)
        .expect("add bookmark");
    api.enqueue_download(download_request("Downloaded Book"))
        .expect("queue download history");

    let bytes = api.export_backup().expect("export");
    let names = entry_names(&bytes);

    assert!(names.iter().any(|name| name == "manifest.json"));
    assert!(
        !names
            .iter()
            .any(|name| name.ends_with(".epub") || name.ends_with(".pdf")),
        "book files must never enter the archive: {names:?}"
    );
    assert!(
        names.iter().any(|name| name.starts_with("covers/")),
        "cached covers travel with the metadata"
    );

    let manifest = manifest(&bytes);
    assert_eq!(manifest["kind"], "pocketlibrary-backup");
    assert_eq!(manifest["schemaVersion"], BACKUP_FORMAT_VERSION);
    assert!(manifest["exportedAt"].as_i64().unwrap_or(0) > 0);
    let manifest_books = manifest["books"].as_array().expect("books");
    assert_eq!(manifest_books.len(), 2);
    assert!(
        manifest_books.iter().all(|book| book.get("path").is_none()),
        "device-local book paths must not travel in a backup"
    );
    assert_eq!(manifest["labels"].as_array().expect("labels").len(), 1);
    let manifest_shelves = manifest["shelves"].as_array().expect("shelves");
    assert_eq!(manifest_shelves.len(), 1);
    assert!(
        manifest_shelves[0].get("widthPx").is_some(),
        "the manifest carries a width, not a slot count"
    );
    assert!(
        manifest_shelves[0].get("capacity").is_none(),
        "capacity is never written to a new archive"
    );
    assert_eq!(
        manifest["readingStates"].as_array().expect("states").len(),
        1
    );
    assert_eq!(
        manifest["annotations"]
            .as_array()
            .expect("annotations")
            .len(),
        1
    );
    assert_eq!(
        manifest["downloads"].as_array().expect("downloads").len(),
        1
    );
    assert_eq!(BACKUP_EXTENSION, "pocketlibrary");
}

#[test]
fn export_wipe_and_replace_restore_metadata_and_covers() {
    let (_dir, path, api) = database_at();
    let source = source(&["alpha", "beta"]);
    let before = source.bytes("alpha.epub");
    api.scan(&source).expect("scan books");
    let shelf = api.list_shelves().expect("shelves")[0].clone();
    // Within the drawn board, so the archived width itself survives the
    // restore-time board fit unchanged.
    api.set_shelf_width(shelf.id, 300).expect("widen the shelf");

    let alpha = book(&api, "alpha");
    let label = api.create_label("Gothic", OXBLOOD).expect("create label");
    api.attach_label(alpha.id, label.id).expect("attach label");
    api.set_reading_state(alpha.id, ReadingStatus::Reading, 0.4, Some("locator-a"))
        .expect("set reading state");
    api.add_bookmark(alpha.id, r#"{"cfi":"epubcfi(/6/2!)"}"#)
        .expect("add bookmark");
    api.enqueue_download(download_request("Downloaded Book"))
        .expect("queue download history");
    let alpha_hash = alpha.content_hash.clone();

    let bytes = api.export_backup().expect("export");
    drop(api);
    drop(path);

    let (_restored_dir, restored) = database();
    let report = restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    assert_eq!(report.mode, ImportMode::Replace);
    assert_eq!(report.new, 2, "a fresh library has no matches");
    assert_eq!(report.matched, 0);
    assert_eq!(report.replaced, 0);

    let books = restored.list_books().expect("restored books");
    assert_eq!(
        books
            .iter()
            .map(|book| book.title.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "beta"]
    );
    assert_eq!(
        restored.list_shelves().expect("shelves restored")[0].width_px,
        300,
        "the shelf's width survives a replace restore"
    );
    let restored_shelf = restored.list_shelves().expect("shelves")[0].clone();
    assert!(
        restored
            .shelf_room(restored_shelf.id)
            .expect("room")
            .used_px
            > 0,
        "the restored shelf holds the restored books"
    );
    let restored_alpha = book(&restored, "alpha");
    assert_eq!(
        restored_alpha.content_hash, alpha_hash,
        "identity is the content hash"
    );
    assert_eq!(
        restored_alpha
            .labels
            .iter()
            .map(|label| &label.name)
            .collect::<Vec<_>>(),
        vec!["Gothic"]
    );
    let state = restored.reading_state(restored_alpha.id).expect("state");
    assert_eq!(state.status, ReadingStatus::Reading);
    assert_eq!(state.progress, 0.4);
    assert_eq!(state.locator.as_deref(), Some("locator-a"));
    assert_eq!(
        restored
            .list_bookmarks(restored_alpha.id)
            .expect("bookmarks")
            .len(),
        1
    );
    assert_eq!(restored.list_downloads().expect("downloads").len(), 1);
    let detail = restored
        .get_book_detail(restored_alpha.id, None)
        .expect("detail");
    assert!(
        detail.cover_data_url.is_some(),
        "the archived cover is restored to the cache"
    );
    assert_eq!(
        source.bytes("alpha.epub"),
        before,
        "book bytes are untouched by export and restore"
    );
}

#[test]
fn an_imported_book_has_no_path_until_a_scan_matches_it_by_hash() {
    let source = FakeDir::new().dir("Shelf").file("Shelf/alpha.epub");
    let (_dir_a, api_a) = database();
    api_a.scan(&source).expect("scan source");
    let original = book(&api_a, "alpha");
    let bytes = api_a.export_backup().expect("export");

    let (_dir_b, api_b) = database();
    api_b
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    let restored = book(&api_b, "alpha");
    assert_eq!(
        api_b.book_path(restored.id).expect("restored path"),
        "",
        "an imported book waits for a scan to name its local file"
    );

    let report = api_b.scan(&source).expect("scan after restore");
    assert_eq!(report.total, 1, "the scan matched by content hash");
    assert_eq!(report.added, 0, "no second copy was created");
    assert_eq!(
        report.relinked, 1,
        "the pathless import was linked to its file"
    );
    assert_eq!(report.removed, 0, "the restored book stayed live");
    assert_eq!(
        api_b.book_path(restored.id).expect("path after scan"),
        "Shelf/alpha.epub"
    );
    assert_eq!(
        book(&api_b, "alpha").content_hash,
        original.content_hash,
        "identity survives the pathless round trip"
    );
}

#[test]
fn merge_matches_by_hash_adds_missing_and_never_deletes() {
    let (_dir_a, path_a, api_a) = database_at();
    let source_a = source(&["alpha", "beta"]);
    api_a.scan(&source_a).expect("scan source library");
    let alpha_a = book(&api_a, "alpha");
    api_a
        .set_reading_state(alpha_a.id, ReadingStatus::Reading, 0.4, Some("archive"))
        .expect("archived position");
    set_reading_position(&path_a, &alpha_a.content_hash, 0.4, 100);
    let bytes = api_a.export_backup().expect("export");

    let (_dir_b, path_b, api_b) = database_at();
    let source_b = source(&["alpha", "gamma"]);
    api_b.scan(&source_b).expect("scan destination library");
    let alpha_b = book(&api_b, "alpha");
    api_b
        .set_reading_state(alpha_b.id, ReadingStatus::Reading, 0.7, Some("local"))
        .expect("local position");
    set_reading_position(&path_b, &alpha_b.content_hash, 0.7, 200);
    let local_label = api_b.create_label("Local", OXBLOOD).expect("local label");
    api_b
        .attach_label(alpha_b.id, local_label.id)
        .expect("local label link");

    let preview = api_b.preview_backup(&bytes).expect("preview");
    assert_eq!(preview.matched, 1, "alpha's bytes already exist");
    assert_eq!(preview.new, 1, "beta is missing");

    let report = api_b
        .import_backup(&bytes, ImportMode::Merge)
        .expect("merge import");
    assert_eq!(report.matched, 1);
    assert_eq!(report.new, 1);
    assert_eq!(report.skipped, 1, "the local position is newer");
    assert_eq!(report.replaced, 0, "merge never replaces");

    let titles = api_b
        .list_books()
        .expect("books after merge")
        .into_iter()
        .map(|book| book.title)
        .collect::<Vec<_>>();
    assert_eq!(titles, vec!["alpha", "gamma", "beta"]);
    let state = api_b.reading_state(alpha_b.id).expect("local state kept");
    assert_eq!(state.progress, 0.7);
    assert_eq!(state.locator.as_deref(), Some("local"));
    assert_eq!(
        api_b.labels_for_book(alpha_b.id).expect("labels").len(),
        1,
        "local labels survive a merge"
    );
}

#[test]
fn merge_accepts_a_newer_archived_position() {
    let (_dir_a, path_a, api_a) = database_at();
    let source_a = source(&["alpha"]);
    api_a.scan(&source_a).expect("scan source");
    let alpha_a = book(&api_a, "alpha");
    api_a
        .set_reading_state(alpha_a.id, ReadingStatus::Reading, 0.8, Some("newer"))
        .expect("archived position");
    set_reading_position(&path_a, &alpha_a.content_hash, 0.8, 300);
    let bytes = api_a.export_backup().expect("export");

    let (_dir_b, path_b, api_b) = database_at();
    api_b.scan(&source(&["alpha"])).expect("scan destination");
    let alpha_b = book(&api_b, "alpha");
    api_b
        .set_reading_state(alpha_b.id, ReadingStatus::Reading, 0.2, Some("older"))
        .expect("local position");
    set_reading_position(&path_b, &alpha_b.content_hash, 0.2, 50);

    let report = api_b
        .import_backup(&bytes, ImportMode::Merge)
        .expect("merge");
    assert_eq!(report.skipped, 0);
    let state = api_b.reading_state(alpha_b.id).expect("state");
    assert_eq!(state.progress, 0.8);
    assert_eq!(state.locator.as_deref(), Some("newer"));
}

#[test]
fn replace_clears_catalogue_extras_but_never_touches_book_files() {
    let (_dir_a, _path_a, api_a) = database_at();
    let source_a = source(&["alpha", "beta"]);
    api_a.scan(&source_a).expect("scan source");
    let alpha_a = book(&api_a, "alpha");
    let label = api_a.create_label("Gothic", OXBLOOD).expect("create label");
    api_a.attach_label(alpha_a.id, label.id).expect("attach");
    let shelf_a = api_a.list_shelves().expect("shelves")[0].clone();
    api_a
        .set_shelf_width(shelf_a.id, 300)
        .expect("source shelf width");
    let bytes = api_a.export_backup().expect("export");

    let (_dir_b, _path_b, api_b) = database_at();
    let source_b = source(&["alpha", "gamma"]);
    let gamma_before = source_b.bytes("gamma.epub");
    api_b.scan(&source_b).expect("scan destination");
    let extra = api_b.create_label("Local", OXBLOOD).expect("local label");
    let alpha_b = book(&api_b, "alpha");
    api_b
        .attach_label(alpha_b.id, extra.id)
        .expect("local link");
    api_b
        .set_library_folder("content://tree/local", "Local Books")
        .expect("local folder grant");

    let report = api_b
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    assert_eq!(report.matched, 1);
    assert_eq!(report.new, 1);
    assert_eq!(report.replaced, 2, "both local books were cleared");

    let titles = api_b
        .list_books()
        .expect("books after replace")
        .into_iter()
        .map(|book| book.title)
        .collect::<Vec<_>>();
    assert_eq!(titles, vec!["alpha", "beta"], "the archive wins");
    let label_names = api_b
        .list_labels()
        .expect("labels")
        .into_iter()
        .map(|label| label.name)
        .collect::<Vec<_>>();
    assert_eq!(label_names, vec!["Gothic"], "local labels are replaced");
    assert_eq!(
        api_b.list_shelves().expect("shelves after replace")[0].width_px,
        300,
        "the archive's shelf width wins"
    );
    assert_eq!(
        api_b.library_folder().expect("folder grant"),
        Some("content://tree/local".to_owned()),
        "the device-local SAF grant survives a restore"
    );
    assert_eq!(
        source_b.bytes("gamma.epub"),
        gamma_before,
        "the removed catalogue row does not delete the file"
    );
}

#[test]
fn an_archive_written_before_widths_still_imports() {
    // A pre-v9 archive carries `capacity` and no `widthPx`. It must still
    // restore every book; the shelf is grown to fit them rather than dropping
    // any.
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let bytes = api.export_backup().expect("export");
    let legacy = rewrite_manifest(&bytes, |manifest| {
        for shelf in manifest["shelves"].as_array_mut().expect("shelves") {
            shelf.as_object_mut().expect("shelf").remove("widthPx");
            shelf["capacity"] = Value::from(1);
        }
    });

    let (_restored_dir, _restored_path, restored) = database_at();
    let report = restored
        .import_backup(&legacy, ImportMode::Replace)
        .expect("legacy archive imports");
    assert_eq!(report.new, 2);
    assert_eq!(
        restored.list_books().expect("books").len(),
        2,
        "both books survive"
    );
    let shelf = restored.list_shelves().expect("shelves")[0].clone();
    assert!(
        restored.shelf_room(shelf.id).expect("room").used_px > 0,
        "the shelf was grown to hold the restored books"
    );
    // The old capacity of 1 never becomes a width of 1 px.
    assert!(shelf.width_px >= 1);
}

#[test]
fn corrupt_older_and_wrong_schema_archives_are_rejected() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let good = api.export_backup().expect("export");

    let error = api
        .import_backup(b"this is not a zip", ImportMode::Merge)
        .expect_err("corrupt archive");
    assert_eq!(error.code, "archive_corrupt");

    let error = api
        .import_backup(br#"{"kind":"pocketlibrary-backup"}"#, ImportMode::Merge)
        .expect_err("truncated manifest");
    assert_eq!(error.code, "archive_corrupt");
    let truncated = archive_with_manifest(r#"{"kind":"pocketlibrary-backup"}"#);
    let error = api
        .import_backup(&truncated, ImportMode::Merge)
        .expect_err("truncated manifest");
    assert_eq!(error.code, "archive_corrupt");

    let wrong_kind = rewrite_manifest(&good, |manifest| {
        manifest["kind"] = Value::String("some-other-app".to_owned());
    });
    let error = api
        .import_backup(&wrong_kind, ImportMode::Merge)
        .expect_err("wrong schema");
    assert_eq!(error.code, "archive_wrong_schema");

    for version in [0, 999] {
        let wrong_version = rewrite_manifest(&good, |manifest| {
            manifest["schemaVersion"] = Value::from(version);
        });
        let error = api
            .import_backup(&wrong_version, ImportMode::Merge)
            .expect_err("unsupported version");
        assert_eq!(
            error.code, "archive_unsupported_version",
            "version {version}"
        );
    }
}

#[test]
fn spine_style_round_trips_through_export_and_replace_import() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book(&api, "alpha");
    api.set_spine_style(alpha.id, SpineStyle::Cloth)
        .expect("set cloth");
    let beta = book(&api, "beta");
    assert_eq!(
        beta.spine_style,
        SpineStyle::Art,
        "a never-set style reads as the wrap default"
    );

    let bytes = api.export_backup().expect("export");
    let manifest = manifest(&bytes);
    let styles = manifest["books"]
        .as_array()
        .expect("books")
        .iter()
        .map(|book| (book["title"].as_str().expect("title"), &book["spineStyle"]))
        .collect::<Vec<_>>();
    assert!(
        styles.iter().any(|(title, style)| {
            *title == "alpha" && *style == &Value::String("cloth".to_owned())
        }),
        "the explicit style is exported: {styles:?}"
    );

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    assert_eq!(book(&restored, "alpha").spine_style, SpineStyle::Cloth);
    assert_eq!(book(&restored, "beta").spine_style, SpineStyle::Art);
}

#[test]
fn a_reader_set_lean_round_trips_through_export_and_replace_import() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book(&api, "alpha");
    api.set_book_lean(alpha.id, -7.5).expect("pose alpha");

    let bytes = api.export_backup().expect("export");
    let manifest = manifest(&bytes);
    let leans = manifest["books"]
        .as_array()
        .expect("books")
        .iter()
        .map(|book| (book["title"].as_str().expect("title"), &book["leanDeg"]))
        .collect::<Vec<_>>();
    assert!(
        leans
            .iter()
            .any(|(title, lean)| *title == "alpha" && **lean == serde_json::json!(-7.5)),
        "the signed lean is exported: {leans:?}"
    );

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    assert_eq!(book(&restored, "alpha").lean_deg, -7.5);
    assert_eq!(book(&restored, "beta").lean_deg, 0.0);
}

#[test]
fn shelf_objects_round_trip_through_export_and_replace_import() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book(&api, "alpha");
    let shelf = api.list_shelves().expect("shelves")[0].id;
    api.set_shelf_width(shelf, 500).expect("widen");
    api.place_shelf_object(
        shelf,
        ShelfObjectKind::Skull,
        ShelfObjectDepth::Board,
        None,
        0,
    )
    .expect("board skull");
    let candle = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            Some(alpha.id),
            18,
        )
        .expect("front candle");
    api.resize_shelf_object(candle.id, 160)
        .expect("resize the candle");

    let bytes = api.export_backup().expect("export");
    let manifest = manifest(&bytes);
    let objects = manifest["objects"].as_array().expect("objects exported");
    assert_eq!(objects.len(), 2, "both objects travel: {objects:?}");
    assert!(
        objects.iter().any(|object| {
            object["kind"] == serde_json::json!("skull")
                && object["depth"] == serde_json::json!("board")
                && object["book"].is_null()
        }),
        "the board object is exported without an anchor: {objects:?}"
    );
    assert!(
        objects.iter().any(|object| {
            object["kind"] == serde_json::json!("candle")
                && object["depth"] == serde_json::json!("front")
                && object["book"] == serde_json::json!(alpha.content_hash)
                && object["x"] == serde_json::json!(18)
                && object["scalePct"] == serde_json::json!(160)
        }),
        "the front object is exported by book hash, at its scale: {objects:?}"
    );
    assert!(
        objects.iter().any(|object| {
            object["kind"] == serde_json::json!("skull")
                && object["scalePct"] == serde_json::json!(100)
        }),
        "an unresized object is exported at catalogue scale: {objects:?}"
    );

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    let restored_objects = restored.list_shelf_objects().expect("objects");
    assert_eq!(restored_objects.len(), 2);
    let restored_candle = restored_objects
        .iter()
        .find(|object| object.kind == ShelfObjectKind::Candle)
        .expect("candle restored");
    assert_eq!(restored_candle.depth, ShelfObjectDepth::Front);
    assert_eq!(
        restored_candle.book_id,
        Some(book(&restored, "alpha").id),
        "the anchor is re-linked by content hash, not by the archive's row id"
    );
    assert_eq!(restored_candle.x, 18);
    assert_eq!(
        restored_candle.scale_pct, 160,
        "the scale survives the round trip"
    );
    let restored_skull = restored_objects
        .iter()
        .find(|object| object.kind == ShelfObjectKind::Skull)
        .expect("skull restored");
    assert_eq!(restored_skull.scale_pct, 100);
}

#[test]
fn a_backup_without_an_object_scale_restores_the_default_scale() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book(&api, "alpha");
    let shelf = api.list_shelves().expect("shelves")[0].id;
    let candle = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            Some(alpha.id),
            18,
        )
        .expect("front candle");
    api.resize_shelf_object(candle.id, 160)
        .expect("resize the candle");

    // An archive written before objects carried a scale has no scalePct
    // field at all; it must still parse and restore at catalogue size,
    // never at zero.
    let bytes = api.export_backup().expect("export");
    let older = rewrite_manifest(&bytes, |manifest| {
        for object in manifest["objects"]
            .as_array_mut()
            .expect("objects exported")
        {
            object
                .as_object_mut()
                .expect("object entry")
                .remove("scalePct");
        }
    });

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&older, ImportMode::Replace)
        .expect("replace import");
    let restored_objects = restored.list_shelf_objects().expect("objects");
    assert_eq!(restored_objects.len(), 1);
    assert_eq!(
        restored_objects[0].scale_pct, 100,
        "a pre-scale archive restores at the default, not zero"
    );
}

#[test]
fn a_reader_set_foot_offset_round_trips_through_export_and_replace_import() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book(&api, "alpha");
    api.set_book_foot_offset(alpha.id, 18.25)
        .expect("place the foot");

    let bytes = api.export_backup().expect("export");
    let manifest = manifest(&bytes);
    let offsets = manifest["books"]
        .as_array()
        .expect("books")
        .iter()
        .map(|book| (book["title"].as_str().expect("title"), &book["footOffset"]))
        .collect::<Vec<_>>();
    assert!(
        offsets
            .iter()
            .any(|(title, offset)| *title == "alpha" && **offset == serde_json::json!(18.25)),
        "the signed foot offset is exported: {offsets:?}"
    );

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    assert_eq!(book(&restored, "alpha").foot_offset, 18.25);
    assert_eq!(
        book(&restored, "beta").foot_offset,
        0.0,
        "an untouched book restores flush"
    );
}

#[test]
fn an_archive_without_covers_restores_the_catalogue_cleanly() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let alpha = book(&api, "alpha");
    let cover_path = alpha.cover_path.expect("scan wrote a cover");
    std::fs::remove_file(&cover_path).expect("remove cached cover");

    let bytes = api.export_backup().expect("export without cover");
    assert!(
        !entry_names(&bytes)
            .iter()
            .any(|name| name.starts_with("covers/")),
        "no cover entry is written when the cache is missing"
    );
    assert!(manifest(&bytes)["books"][0]["coverFile"].is_null());

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("restore without cover");
    let restored_alpha = book(&restored, "alpha");
    assert!(
        restored_alpha.cover_path.is_none(),
        "a missing optional cover restores as no cached cover"
    );
}

#[test]
fn narrations_and_positions_round_trip_and_re_pair_on_a_fresh_install() {
    let (_dir_a, api_a) = database();
    let source = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub")
        .file_with("The Hound/01.mp3", minimal_mp3("one", 2))
        .file_with("The Hound/02.mp3", minimal_mp3("two", 3));
    api_a.scan(&source).expect("scan a paired set");
    let original = book(&api_a, "The Hound");
    assert_eq!(original.format, BookFormat::Epub);
    api_a
        .set_reading_state(
            original.id,
            ReadingStatus::Reading,
            0.35,
            Some("epubcfi(/6/2[chap1]!/4/2/2)"),
        )
        .expect("reader position");
    api_a
        .record_listening(original.id, 350_000, 1_000_000)
        .expect("listening position");

    let bytes = api_a.export_backup().expect("export");
    let manifest = manifest(&bytes);
    assert_eq!(manifest["schemaVersion"], BACKUP_FORMAT_VERSION);
    let narrations = manifest["narrations"].as_array().expect("narrations");
    assert_eq!(narrations.len(), 1, "the paired recording travels with it");
    let archived = &narrations[0];
    assert_eq!(archived["book"], original.content_hash.as_str());
    assert_eq!(archived["shape"], "mp3-set");
    assert_eq!(archived["durationMs"], mp3_duration_ms(5));
    assert_eq!(archived["missing"], false);
    let chapters = archived["chapters"].as_array().expect("chapters");
    assert_eq!(
        chapters
            .iter()
            .map(|chapter| chapter["title"].as_str().expect("title"))
            .collect::<Vec<_>>(),
        vec!["01", "02"]
    );
    assert_eq!(
        chapters
            .iter()
            .map(|chapter| chapter["path"].as_str().expect("chapter path"))
            .collect::<Vec<_>>(),
        vec!["The Hound/01.mp3", "The Hound/02.mp3"],
        "chapter paths stay library-relative"
    );
    assert_eq!(
        manifest["readingStates"]
            .as_array()
            .expect("positions")
            .len(),
        1
    );

    let (_dir_b, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("fresh-install restore");
    let pair = book(&restored, "The Hound");
    assert_eq!(pair.content_hash, original.content_hash);
    let narration = restored
        .narration(pair.id)
        .expect("narration")
        .expect("the archive carried it");
    assert_eq!(narration.shape, NarrationShape::Mp3Set);
    assert_eq!(narration.duration_ms, Some(mp3_duration_ms(5)));
    assert!(!narration.missing);
    assert_eq!(
        narration
            .chapters
            .iter()
            .map(|chapter| (chapter.title.as_str(), chapter.start_ms))
            .collect::<Vec<_>>(),
        vec![("01", 0), ("02", mp3_duration_ms(2))]
    );
    assert_eq!(
        restored.narration_path(pair.id).expect("narration path"),
        Some("The Hound".to_owned())
    );
    let position = restored.reading_state(pair.id).expect("position");
    assert_eq!(position.status, ReadingStatus::Reading);
    assert_eq!(position.progress, 0.35);
    assert_eq!(
        position.locator.as_deref(),
        Some("epubcfi(/6/2[chap1]!/4/2/2)")
    );
    assert_eq!(position.audio_position_ms, Some(350_000));

    // The same rule re-pairs after a restore: the scan recognises both
    // identities and leaves the one Book alone.
    let report = restored.scan(&source).expect("scan after restore");
    assert_eq!(report.total, 1);
    assert_eq!(report.added, 0, "the recording is not a second Book");
    assert_eq!(report.relinked, 1, "the pathless Book found its file");
    let after = book(&restored, "The Hound");
    assert_eq!(after.id, pair.id);
    assert!(
        !restored
            .narration(after.id)
            .expect("narration")
            .expect("still paired")
            .missing
    );
}

#[test]
fn a_stack_round_trips_through_an_archive_in_its_stored_order() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let alpha = book(&api, "alpha").id;
    let beta = book(&api, "beta").id;
    let gamma = book(&api, "gamma").id;
    let gamma_hash = book(&api, "gamma").content_hash;
    api.form_stack(&[gamma, alpha, beta]).expect("pile");
    api.pose_stack_band(alpha, -9.0, 5.0, -3.0)
        .expect("pose a band");

    let bytes = api.export_backup().expect("export");
    let manifest_json = manifest(&bytes);
    let stacks = manifest_json["stacks"]
        .as_array()
        .expect("stacks in manifest");
    assert_eq!(stacks.len(), 1);
    assert_eq!(
        stacks[0]["base"].as_str(),
        Some(gamma_hash.as_str()),
        "the base travels by content hash"
    );
    assert_eq!(
        stacks[0]["bands"].as_array().expect("bands").len(),
        3,
        "every band travels"
    );

    let (_restored_dir, _restored_path, restored) = database_at();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("restore");
    let stacks = restored.list_stacks().expect("stacks");
    assert_eq!(stacks.len(), 1);
    let books = restored.list_books().expect("books");
    let order: Vec<String> = stacks[0]
        .bands
        .iter()
        .map(|band| {
            books
                .iter()
                .find(|book| book.id == band.book_id)
                .expect("band book")
                .title
                .clone()
        })
        .collect();
    assert_eq!(order, vec!["gamma", "alpha", "beta"], "order is preserved");
    let posed = stacks[0]
        .bands
        .iter()
        .find(|band| band.position == 1)
        .expect("the posed band");
    assert_eq!(
        (posed.yaw_deg, posed.dx_px, posed.dz_px),
        (-9.0, 5.0, -3.0),
        "a band's own turn and stagger travel too"
    );
}

#[test]
fn merge_fills_a_narration_and_position_on_a_matched_book() {
    let (_dir_a, api_a) = database();
    let source = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub")
        .file("The Hound/The Hound.m4b");
    api_a.scan(&source).expect("scan the full pair");
    let archived_book = book(&api_a, "The Hound");
    api_a
        .set_reading_state(
            archived_book.id,
            ReadingStatus::Reading,
            0.5,
            Some("archive"),
        )
        .expect("archived position");
    let bytes = api_a.export_backup().expect("export");

    let (_dir_b, api_b) = database();
    let text_only = FakeDir::new()
        .dir("The Hound")
        .file("The Hound/The Hound.epub");
    api_b.scan(&text_only).expect("scan only the reading file");
    let local = book(&api_b, "The Hound");
    assert!(api_b.narration(local.id).expect("narration").is_none());

    let report = api_b
        .import_backup(&bytes, ImportMode::Merge)
        .expect("merge the narration in");
    assert_eq!(report.matched, 1);
    assert_eq!(report.new, 0);
    assert_eq!(report.replaced, 0);
    let narration = api_b
        .narration(local.id)
        .expect("narration")
        .expect("merge filled the missing half");
    assert_eq!(narration.shape, NarrationShape::M4b);
    let position = api_b.reading_state(local.id).expect("position");
    assert_eq!(position.progress, 0.5);
    assert_eq!(position.locator.as_deref(), Some("archive"));
    assert_eq!(api_b.list_books().expect("books").len(), 1);
}

#[test]
fn an_older_archive_without_narrations_still_restores() {
    let (_dir, api) = database();
    api.scan(
        &FakeDir::new()
            .dir("The Hound")
            .file("The Hound/The Hound.epub")
            .file("The Hound/The Hound.m4b"),
    )
    .expect("scan a pair");
    let bytes = api.export_backup().expect("export");
    let older = rewrite_manifest(&bytes, |manifest| {
        manifest["schemaVersion"] = Value::from(1);
        manifest
            .as_object_mut()
            .expect("manifest object")
            .remove("narrations");
    });

    let (_restored_dir, restored) = database();
    let report = restored
        .import_backup(&older, ImportMode::Replace)
        .expect("a version 1 archive still restores");
    assert_eq!(report.new, 1);
    let restored_book = book(&restored, "The Hound");
    assert_eq!(restored_book.format, BookFormat::Epub);
    assert!(
        restored
            .narration(restored_book.id)
            .expect("narration")
            .is_none(),
        "an older archive simply has no narration to restore"
    );
}

#[test]
fn a_newer_archive_is_refused_with_the_existing_message() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let bytes = api.export_backup().expect("export");

    let newer = rewrite_manifest(&bytes, |manifest| {
        manifest["schemaVersion"] = Value::from(BACKUP_FORMAT_VERSION + 1);
    });
    let error = api
        .import_backup(&newer, ImportMode::Merge)
        .expect_err("a newer archive is refused");
    assert_eq!(error.code, "archive_unsupported_version");
    assert_eq!(
        error.message,
        "This backup was made by a different version of PocketLibrary."
    );
}

#[test]
fn an_archive_whose_stack_names_a_missing_book_is_rejected() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book(&api, "alpha").id;
    let beta = book(&api, "beta").id;
    api.form_stack(&[alpha, beta]).expect("pile");
    let bytes = api.export_backup().expect("export");

    let broken = rewrite_manifest(&bytes, |manifest| {
        let stacks = manifest["stacks"].as_array_mut().expect("stacks");
        stacks[0]["bands"][1]["book"] = Value::from("hash-does-not-exist");
    });
    let (_restored_dir, _restored_path, restored) = database_at();
    let error = restored
        .import_backup(&broken, ImportMode::Replace)
        .expect_err("a stack band must name a book");
    assert_eq!(error.code, "archive_corrupt");
}

#[test]
fn a_deleted_shelf_is_absent_from_the_export_and_the_restore() {
    let (_dir, api) = database();
    let middle = api.create_shelf(500).expect("middle shelf");
    api.create_shelf(600).expect("last shelf");
    api.delete_shelf(middle.id)
        .expect("delete the empty middle shelf");

    let bytes = api.export_backup().expect("export after the delete");
    let manifest = manifest(&bytes);
    let shelves = manifest["shelves"].as_array().expect("shelves exported");
    assert_eq!(
        shelves
            .iter()
            .map(|shelf| shelf["ordinal"].as_i64().expect("ordinal"))
            .collect::<Vec<_>>(),
        vec![0, 1],
        "the deleted shelf is gone and the gap is closed: {shelves:?}"
    );
    assert_eq!(
        shelves
            .iter()
            .map(|shelf| shelf["widthPx"].as_i64().expect("width"))
            .collect::<Vec<_>>(),
        vec![352, 600],
        "the remaining shelves keep their widths: {shelves:?}"
    );

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    assert_eq!(
        restored
            .list_shelves()
            .expect("shelves")
            .into_iter()
            .map(|shelf| shelf.ordinal)
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
}

#[test]
fn a_replace_restore_of_an_overwide_archive_fits_the_drawn_board() {
    // A pre-fit archive: one shelf stored at the prototype's 640 px and
    // packed past what the phone's case paints. Replace installs rows
    // exactly as written, so the import itself must run the board fit —
    // no later migration will ever see this database again.
    let (_dir, api) = database();
    let wide = api.create_shelf(640).expect("wide shelf");
    let titles: Vec<String> = (0..14).map(|index| format!("packed-{index}")).collect();
    let title_refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    api.scan(&source(&title_refs)).expect("scan");
    let mut slot = 0;
    for book in api.list_books().expect("books") {
        if book.shelf_id != Some(wide.id) {
            api.move_book(book.id, wide.id, slot)
                .expect("pack the floor plan");
            slot += 1;
        }
    }
    let packed_used = api.shelf_room(wide.id).expect("room").used_px;
    assert!(
        packed_used > 352,
        "precondition: the archived row is wider than the drawn board ({packed_used})"
    );
    let bytes = api.export_backup().expect("export");

    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");

    let shelves = restored.list_shelves().expect("shelves");
    assert!(shelves.len() > 1, "the overwide row split on restore");
    for shelf in &shelves {
        let room = restored.shelf_room(shelf.id).expect("room");
        assert!(
            room.used_px <= 352,
            "shelf {} spends {} px after restore",
            shelf.ordinal,
            room.used_px
        );
    }
    // Every book survived, in its original wall order.
    let mut restored_books: Vec<_> = restored
        .list_books()
        .expect("books")
        .into_iter()
        .filter(|book| book.title.starts_with("packed-"))
        .collect();
    assert_eq!(restored_books.len(), 14);
    restored_books.sort_by_key(|book| {
        (
            shelves
                .iter()
                .find(|shelf| Some(shelf.id) == book.shelf_id)
                .expect("its shelf")
                .ordinal,
            book.slot_index.expect("its slot"),
        )
    });
    let original_order: Vec<String> = {
        let mut books: Vec<_> = api
            .list_books()
            .expect("books")
            .into_iter()
            .filter(|book| book.title.starts_with("packed-"))
            .collect();
        let original_shelves = api.list_shelves().expect("shelves");
        books.sort_by_key(|book| {
            (
                original_shelves
                    .iter()
                    .find(|shelf| Some(shelf.id) == book.shelf_id)
                    .expect("its shelf")
                    .ordinal,
                book.slot_index.expect("its slot"),
            )
        });
        books.into_iter().map(|book| book.title).collect()
    };
    let restored_order: Vec<String> = restored_books.into_iter().map(|book| book.title).collect();
    assert_eq!(restored_order, original_order);
}

#[test]
fn many_top_objects_on_one_stack_survive_replace_and_merge_restore() {
    // Source library: a pile carrying two top objects side by side, the
    // candle resized. Both share one anchor book, which the old
    // one-object-per-anchor archive validation would have called corrupt.
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let shelf = api.list_shelves().expect("shelves")[0].id;
    api.set_shelf_width(shelf, 800).expect("widen");
    let alpha = book(&api, "alpha").id;
    let beta = book(&api, "beta").id;
    let gamma = book(&api, "gamma").id;
    api.form_stack(&[alpha, beta, gamma]).expect("pile");
    let left = top_left(&api, alpha);
    let candle = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Top,
            Some(alpha),
            left,
        )
        .expect("candle on top");
    api.resize_shelf_object(candle.id, 160)
        .expect("resize the candle");
    // At 160% the candle is 45 px wide, so the car stands 4 px past it.
    let car_x = left + 49;
    api.place_shelf_object(
        shelf,
        ShelfObjectKind::Car,
        ShelfObjectDepth::Top,
        Some(alpha),
        car_x,
    )
    .expect("car beside the candle");

    let bytes = api.export_backup().expect("export");
    let exported = manifest(&bytes);
    let tops: Vec<_> = exported["objects"]
        .as_array()
        .expect("objects exported")
        .iter()
        .filter(|object| object["depth"] == serde_json::json!("top"))
        .collect();
    assert_eq!(tops.len(), 2, "both top objects travel: {tops:?}");

    // Replace into a fresh library: both tops come back at their scales.
    let (_restored_dir, restored) = database();
    restored
        .import_backup(&bytes, ImportMode::Replace)
        .expect("replace import");
    assert_eq!(restored.list_stacks().expect("stacks").len(), 1);
    let restored_alpha = book(&restored, "alpha").id;
    let restored_tops: Vec<_> = restored
        .list_shelf_objects()
        .expect("objects")
        .into_iter()
        .filter(|object| object.depth == ShelfObjectDepth::Top)
        .collect();
    assert_eq!(restored_tops.len(), 2, "every top object survives");
    let restored_candle = restored_tops
        .iter()
        .find(|object| object.kind == ShelfObjectKind::Candle)
        .expect("the candle is restored");
    assert_eq!(restored_candle.book_id, Some(restored_alpha));
    assert_eq!(restored_candle.x, left);
    assert_eq!(restored_candle.scale_pct, 160, "its scale survives too");
    let restored_car = restored_tops
        .iter()
        .find(|object| object.kind == ShelfObjectKind::Car)
        .expect("the car is restored");
    assert_eq!(restored_car.book_id, Some(restored_alpha));
    assert_eq!(restored_car.x, car_x);
    assert_eq!(restored_car.scale_pct, 100);

    // Merge into a library whose same pile already carries a top candle:
    // the archived tops are not "the same object" as the local one, so
    // neither is skipped — the second and third tops on the stack land.
    let (_merged_dir, merged) = database();
    merged
        .scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan destination");
    let merged_shelf = merged.list_shelves().expect("shelves")[0].id;
    merged.set_shelf_width(merged_shelf, 800).expect("widen");
    let merged_alpha = book(&merged, "alpha").id;
    let merged_beta = book(&merged, "beta").id;
    let merged_gamma = book(&merged, "gamma").id;
    merged
        .form_stack(&[merged_alpha, merged_beta, merged_gamma])
        .expect("destination pile");
    merged
        .place_shelf_object(
            merged_shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Top,
            Some(merged_alpha),
            left,
        )
        .expect("a local top candle");
    merged
        .import_backup(&bytes, ImportMode::Merge)
        .expect("merge import");
    let merged_tops: Vec<_> = merged
        .list_shelf_objects()
        .expect("objects")
        .into_iter()
        .filter(|object| object.depth == ShelfObjectDepth::Top)
        .collect();
    assert_eq!(
        merged_tops.len(),
        3,
        "the local candle plus both archived tops: {merged_tops:?}"
    );
    assert!(
        merged_tops
            .iter()
            .any(|object| { object.kind == ShelfObjectKind::Candle && object.scale_pct == 160 }),
        "the archived candle lands despite the local one: {merged_tops:?}"
    );
    assert!(
        merged_tops
            .iter()
            .any(|object| object.kind == ShelfObjectKind::Car && object.x == car_x),
        "the archived car lands beside it: {merged_tops:?}"
    );
}
