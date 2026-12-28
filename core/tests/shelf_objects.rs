//! Shelf objects through the command API.
//!
//! An object is shelf-scoped and survives a restart. A board object spends the
//! shelf's room and is refused with numbers when that room is gone; a front or
//! behind object spends none and must name a book standing on the same shelf.
//! One object per anchor per depth, and the second one bumps the first onto the
//! board rather than silently replacing it.

mod common;

use common::{FakeDir, database, database_at};
use pocketlibrary_core::shelf_room::SPINE_GAP_PX;
use pocketlibrary_core::spine_width::spine_identity_seed;
use pocketlibrary_core::stack_pose::{
    BandShape, PILE_REFERENCE_YAW_DEG, band_depth_px, band_half_extent_px, band_length_px,
    band_thickness_px, pile_anchor_left_px,
};
use pocketlibrary_core::{
    Api, ShelfObjectDepth, ShelfObjectKind, ShelfObjectStyle, ShelfPhotoFinish, ShelfPrintVariant,
    object_size_px,
};

fn source(titles: &[&str]) -> FakeDir {
    let mut source = FakeDir::new();
    for title in titles {
        source = source.file(&format!("{title}.epub"));
    }
    source
}

fn book_id(api: &Api, title: &str) -> i64 {
    api.list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.title == title)
        .unwrap_or_else(|| panic!("book {title} exists"))
        .id
}

fn shelf_id(api: &Api, ordinal: i64) -> i64 {
    api.list_shelves()
        .expect("shelves")
        .into_iter()
        .find(|shelf| shelf.ordinal == ordinal)
        .unwrap_or_else(|| panic!("shelf {ordinal} exists"))
        .id
}

/// The top book's surface extent in stored-x pile coordinates (the left
/// edge at the reference yaw), from the pile's stated geometry: the top
/// band's centre is its `dx` measured from the pile anchor, and its
/// half-extent is its length and depth turned at the reference yaw.
fn top_extent(api: &Api, stack_id: i64) -> (f64, f64) {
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
            let book = books
                .iter()
                .find(|book| book.id == band.book_id)
                .expect("band book");
            let seed = spine_identity_seed(&book.content_hash, &book.title, &book.authors);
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
    // yaw, so the extent in stored space shifts right by it — the same
    // shift the service applies.
    let datum =
        (top.depth_px / 2.0) * (PILE_REFERENCE_YAW_DEG * std::f64::consts::PI / 180.0).sin();
    (centre - half + datum, centre + half + datum)
}

/// Scan three books, lay them in a pile, and report the shelf, the pile's
/// base book and the first whole stored-x inside the top book's surface.
fn a_pile_top(api: &Api) -> (i64, i64, i64) {
    let shelf = shelf_id(api, 0);
    api.set_shelf_width(shelf, 800).expect("widen");
    let alpha = book_id(api, "alpha");
    let beta = book_id(api, "beta");
    let gamma = book_id(api, "gamma");
    api.form_stack(&[alpha, beta, gamma]).expect("pile");
    let left = top_extent(api, alpha).0.ceil() as i64;
    (shelf, alpha, left)
}

fn listed_object(api: &Api, id: i64) -> pocketlibrary_core::ShelfObject {
    api.list_shelf_objects()
        .expect("objects")
        .into_iter()
        .find(|object| object.id == id)
        .expect("the object is listed")
}

#[test]
fn a_board_object_spends_room_and_a_front_object_does_not() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    api.set_shelf_width(shelf, 400).expect("widen");

    let before = api.shelf_room(shelf).expect("room").used_px;
    let skull = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Board,
            None,
            0,
        )
        .expect("board skull");
    let after = api.shelf_room(shelf).expect("room").used_px;
    assert_eq!(
        after - before,
        object_size_px(ShelfObjectKind::Skull).width + SPINE_GAP_PX,
        "a board object spends its width and one gap"
    );

    let before = after;
    api.place_shelf_object(
        shelf,
        ShelfObjectKind::Candle,
        ShelfObjectDepth::Front,
        Some(alpha),
        12,
    )
    .expect("front candle");
    assert_eq!(
        api.shelf_room(shelf).expect("room").used_px,
        before,
        "a front object spends no row width"
    );
    assert_eq!(
        api.list_shelf_objects().expect("objects").len(),
        2,
        "both objects exist"
    );
    assert_eq!(skull.kind, ShelfObjectKind::Skull);
    assert_eq!(skull.depth, ShelfObjectDepth::Board);
    assert_eq!(skull.book_id, None);
}

#[test]
fn a_board_object_can_stand_after_a_named_book() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let shelf = shelf_id(&api, 0);
    api.set_shelf_width(shelf, 500).expect("widen");
    let beta = book_id(&api, "beta");
    let gamma = book_id(&api, "gamma");

    let skull = api
        .place_shelf_object_after(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Board,
            None,
            0,
            Some(beta),
        )
        .expect("board object after beta");
    assert_eq!(
        skull.after_book_id,
        Some(beta),
        "the board object stores the row seam it follows"
    );

    // A front object has no board position; the anchor column must clear.
    let front = api
        .move_shelf_object_after(skull.id, ShelfObjectDepth::Front, Some(beta), Some(0), None)
        .expect("candle in front");
    assert_eq!(front.after_book_id, None);

    // Moving it back to the board after another book updates the seam.
    let boarded = api
        .move_shelf_object_after(
            skull.id,
            ShelfObjectDepth::Board,
            None,
            Some(0),
            Some(gamma),
        )
        .expect("back on the board");
    assert_eq!(boarded.after_book_id, Some(gamma));
    let listed = api
        .list_shelf_objects()
        .expect("objects")
        .into_iter()
        .find(|object| object.id == skull.id)
        .expect("object is listed");
    assert_eq!(listed.after_book_id, Some(gamma));
}

#[test]
fn a_board_object_stores_its_free_offset_from_the_seam_seat() {
    // A board object's `x` is its free offset from its seam seat: the wall
    // paints seat + x, so a board drag follows the finger exactly and the
    // drop lands where the preview stood. The offset may go negative (the
    // box carried left of its slot, over the seam book) and must survive
    // the round trip — forcing it to 0 made board drops teleport to the
    // seat. Rows written before free board motion store 0, the seat.
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    api.set_shelf_width(shelf, 500).expect("widen");
    let beta = book_id(&api, "beta");

    let clock = api
        .place_shelf_object_after(
            shelf,
            ShelfObjectKind::AlarmClock,
            ShelfObjectDepth::Board,
            None,
            -13,
            Some(beta),
        )
        .expect("board clock left of its seat");
    assert_eq!(clock.x, -13);
    assert_eq!(clock.after_book_id, Some(beta));

    let moved = api
        .move_shelf_object_after(
            clock.id,
            ShelfObjectDepth::Board,
            None,
            Some(25),
            Some(beta),
        )
        .expect("board clock right of its seat");
    assert_eq!(moved.x, 25);

    // Reopening keeps the offset exactly.
    let reopened = api.list_shelf_objects().expect("objects");
    assert_eq!(reopened[0].x, 25);
}

#[test]
fn a_board_object_on_a_full_shelf_refuses_with_numbers_and_never_becomes_front() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    // Exactly the room the single spine spends: nothing is left for an object.
    let used = api.shelf_room(shelf).expect("room").used_px;
    api.set_shelf_width(shelf, used).expect("tighten");
    assert_eq!(api.shelf_room(shelf).expect("room").free_px, 0);

    let error = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Board,
            None,
            0,
        )
        .expect_err("no room on the board");
    assert_eq!(error.code, "shelf_full");
    assert!(
        error.message.contains(&format!(
            "{} px",
            object_size_px(ShelfObjectKind::Skull).width + SPINE_GAP_PX
        )),
        "needs the object's width plus its gap: {}",
        error.message
    );
    assert!(
        error.message.contains("0 px free"),
        "names the free room: {}",
        error.message
    );
    assert!(
        api.list_shelf_objects().expect("objects").is_empty(),
        "the refused object is not quietly placed in front"
    );
}

#[test]
fn a_front_object_must_name_a_book_on_its_own_shelf() {
    let (_dir, api) = database();
    // A narrow first shelf holds one spine; the scan appends the rest below.
    let first = shelf_id(&api, 0);
    api.set_shelf_width(first, 50).expect("narrow shelf");
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    let alpha_shelf = api
        .list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.id == alpha)
        .expect("alpha")
        .shelf_id
        .expect("alpha on a shelf");
    let beta_shelf = api
        .list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.id == beta)
        .expect("beta")
        .shelf_id
        .expect("beta on a shelf");
    assert_ne!(
        alpha_shelf, beta_shelf,
        "the books are on different shelves"
    );

    let error = api
        .place_shelf_object(
            alpha_shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            Some(beta),
            0,
        )
        .expect_err("beta is not on alpha's shelf");
    assert_eq!(error.code, "invalid_object_anchor");

    let no_anchor = api
        .place_shelf_object(
            alpha_shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            None,
            0,
        )
        .expect_err("front needs a book");
    assert_eq!(no_anchor.code, "invalid_object_anchor");

    // A board object has no anchor, so naming one is a contradiction.
    let contradiction = api
        .place_shelf_object(
            alpha_shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Board,
            Some(alpha),
            0,
        )
        .expect_err("a board object has no anchor");
    assert_eq!(contradiction.code, "invalid_object_anchor");
}

#[test]
fn a_second_object_per_anchor_bumps_the_first_onto_the_board() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    api.set_shelf_width(shelf, 500).expect("widen");

    let first = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            Some(alpha),
            10,
        )
        .expect("front candle");
    let second = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Front,
            Some(alpha),
            20,
        )
        .expect("second front object");

    let objects = api.list_shelf_objects().expect("objects");
    let bumped = objects
        .iter()
        .find(|object| object.id == first.id)
        .expect("the first object");
    assert_eq!(
        bumped.depth,
        ShelfObjectDepth::Board,
        "the first object is bumped onto the board, not replaced"
    );
    assert_eq!(bumped.book_id, None);
    assert_eq!(
        objects
            .iter()
            .find(|object| object.id == second.id)
            .expect("the second object")
            .depth,
        ShelfObjectDepth::Front
    );
}

#[test]
fn a_bump_onto_a_full_board_is_refused_and_changes_nothing() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    // Room for one candle in front but not for the bump the second would cause.
    let spine = api.shelf_room(shelf).expect("room").used_px;
    api.set_shelf_width(shelf, spine).expect("tighten");
    api.place_shelf_object(
        shelf,
        ShelfObjectKind::Candle,
        ShelfObjectDepth::Front,
        Some(alpha),
        0,
    )
    .expect("first front object");

    let error = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Front,
            Some(alpha),
            20,
        )
        .expect_err("the bumped candle does not fit the board");
    assert_eq!(error.code, "shelf_full");
    // The refusal names the OCCUPANT's width (candle 28 + seam), never the
    // incoming skull's (128 + seam): the bump is what does not fit.
    assert!(
        error.message.contains("push the candle"),
        "names the bumped occupant: {}",
        error.message
    );
    assert!(
        error.message.contains(&format!("{} px", 28 + SPINE_GAP_PX)),
        "needs the candle's width plus its gap: {}",
        error.message
    );
    assert!(
        !error
            .message
            .contains(&format!("{} px", 128 + SPINE_GAP_PX)),
        "never the incoming object's width: {}",
        error.message
    );

    let objects = api.list_shelf_objects().expect("objects");
    assert_eq!(objects.len(), 1, "the refused second object is not added");
    assert_eq!(
        objects[0].depth,
        ShelfObjectDepth::Front,
        "the first object kept its depth"
    );
}

#[test]
fn a_photo_stands_in_front_and_behind_a_full_board_but_not_on_it() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    // The board is exactly as wide as the row spends: a photo ON it needs
    // 70 + seam px that are not there, in front or behind it needs none.
    let used = api.shelf_room(shelf).expect("room").used_px;
    api.set_shelf_width(shelf, used).expect("tighten");

    let style = || ShelfObjectStyle {
        image_data_url: Some("data:image/jpeg;base64,AAAA".to_string()),
        ..Default::default()
    };
    let front = api
        .place_shelf_object_styled(
            shelf,
            ShelfObjectKind::Photo,
            ShelfObjectDepth::Front,
            Some(alpha),
            4,
            None,
            style(),
        )
        .expect("a photo in front of a book on a full board");
    assert_eq!(front.depth, ShelfObjectDepth::Front);
    let behind = api
        .place_shelf_object_styled(
            shelf,
            ShelfObjectKind::Photo,
            ShelfObjectDepth::Behind,
            Some(alpha),
            4,
            None,
            style(),
        )
        .expect("a photo behind a book on a full board");
    assert_eq!(behind.depth, ShelfObjectDepth::Behind);
    assert_eq!(
        api.shelf_room(shelf).expect("room").used_px,
        used,
        "anchored photos spend no row width"
    );

    let board = api.place_shelf_object_styled(
        shelf,
        ShelfObjectKind::Photo,
        ShelfObjectDepth::Board,
        None,
        0,
        None,
        style(),
    );
    let error = board.expect_err("no room on the board for a photo");
    assert_eq!(error.code, "shelf_full");
    assert!(
        error.message.contains(&format!("{} px", 70 + SPINE_GAP_PX)),
        "needs the photo's width plus its gap: {}",
        error.message
    );
    assert!(
        error.message.contains("0 px free"),
        "names the free room: {}",
        error.message
    );

    // On top still needs a pile, photo or not.
    let top = api.place_shelf_object_styled(
        shelf,
        ShelfObjectKind::Photo,
        ShelfObjectDepth::Top,
        Some(alpha),
        0,
        None,
        style(),
    );
    assert_eq!(
        top.expect_err("a lone book is not a pile").code,
        "stack_not_found"
    );
}

#[test]
fn objects_survive_reopening_the_database() {
    let (_dir, path, api) = database_at();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    api.place_shelf_object(
        shelf,
        ShelfObjectKind::Frame,
        ShelfObjectDepth::Behind,
        Some(alpha),
        7,
    )
    .expect("behind frame");
    drop(api);

    let reopened = Api::open(&path).expect("reopen");
    let objects = reopened.list_shelf_objects().expect("objects");
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].kind, ShelfObjectKind::Frame);
    assert_eq!(objects[0].depth, ShelfObjectDepth::Behind);
    assert_eq!(objects[0].x, 7);
}

#[test]
fn an_object_moves_between_depths_without_counting_itself_against_the_board() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    // Exactly enough for the skull on the board, with no slack for a second.
    let spine = api.shelf_room(shelf).expect("room").used_px;
    let skull_width = object_size_px(ShelfObjectKind::Skull).width;
    api.set_shelf_width(shelf, spine + skull_width + SPINE_GAP_PX)
        .expect("tight fit");
    let object = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Board,
            None,
            0,
        )
        .expect("board skull");
    assert_eq!(api.shelf_room(shelf).expect("room").free_px, 0);

    // It cannot take another board object, but it can step in front of a book.
    let in_front = api
        .move_shelf_object(object.id, ShelfObjectDepth::Front, Some(alpha), Some(9))
        .expect("move in front");
    assert_eq!(in_front.depth, ShelfObjectDepth::Front);
    assert_eq!(
        api.shelf_room(shelf).expect("room").free_px,
        skull_width + SPINE_GAP_PX
    );

    // And back to the board, because its own width is free again.
    api.move_shelf_object(object.id, ShelfObjectDepth::Board, None, None)
        .expect("back to the board");
    assert_eq!(api.shelf_room(shelf).expect("room").free_px, 0);
}

#[test]
fn a_front_object_may_start_left_of_its_anchor_book() {
    // A free drag anchors at commit to the book under the object's centre.
    // A clock wider than that book starts left of its left edge, so the
    // stored offset is negative and must survive the round trip exactly:
    // clamping it to 0 here made the object jump on release.
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let beta = book_id(&api, "beta");
    api.place_shelf_object(
        shelf,
        ShelfObjectKind::AlarmClock,
        ShelfObjectDepth::Board,
        None,
        0,
    )
    .expect("board clock");

    let objects = api.list_shelf_objects().expect("objects");
    let clock = objects[0].id;
    let moved = api
        .move_shelf_object(clock, ShelfObjectDepth::Front, Some(beta), Some(-27))
        .expect("move in front, left of the book's edge");
    assert_eq!(moved.book_id, Some(beta));
    assert_eq!(moved.x, -27);

    let reopened = api.list_shelf_objects().expect("objects");
    assert_eq!(reopened[0].x, -27);
}

#[test]
fn removing_an_object_that_is_gone_is_an_error() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let object = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Car,
            ShelfObjectDepth::Board,
            None,
            0,
        )
        .expect("board car");
    api.remove_shelf_object(object.id).expect("remove");
    let error = api
        .remove_shelf_object(object.id)
        .expect_err("already gone");
    assert_eq!(error.code, "shelf_object_not_found");
}

#[test]
fn a_photo_frame_carries_its_picture_and_a_cat_frame_its_print() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    api.set_shelf_width(shelf, 800).expect("widen");

    // A photo stands with its bounded picture and its Edit-page dressing.
    let photo = api
        .place_shelf_object_styled(
            shelf,
            ShelfObjectKind::Photo,
            ShelfObjectDepth::Board,
            None,
            0,
            None,
            ShelfObjectStyle {
                finish: ShelfPhotoFinish::Gilt,
                mat: false,
                crop_zoom: 150,
                pan_x: 25,
                pan_y: 75,
                image_data_url: Some("data:image/jpeg;base64,AAAA".to_string()),
                ..Default::default()
            },
        )
        .expect("board photo");
    assert_eq!(photo.finish, ShelfPhotoFinish::Gilt);
    assert!(!photo.mat);
    assert_eq!(photo.crop_zoom, 150);
    assert_eq!(
        photo.image_data_url.as_deref(),
        Some("data:image/jpeg;base64,AAAA")
    );

    // Re-dressing from the Edit picture page changes the dressing only.
    let redressed = api
        .update_shelf_object_picture(
            photo.id,
            ShelfObjectStyle {
                finish: ShelfPhotoFinish::Walnut,
                mat: true,
                crop_zoom: 100,
                pan_x: 50,
                pan_y: 50,
                image_data_url: Some("data:image/png;base64,BBBB".to_string()),
                ..Default::default()
            },
        )
        .expect("re-dress the photo");
    assert_eq!(redressed.finish, ShelfPhotoFinish::Walnut);
    assert_eq!(redressed.kind, ShelfObjectKind::Photo);
    assert_eq!(redressed.depth, ShelfObjectDepth::Board);

    // A photo with no picture is refused, never an empty frame.
    let empty = api.place_shelf_object_styled(
        shelf,
        ShelfObjectKind::Photo,
        ShelfObjectDepth::Board,
        None,
        0,
        None,
        ShelfObjectStyle::default(),
    );
    assert_eq!(
        empty.expect_err("no picture").code,
        "invalid_object_picture"
    );

    // A cat frame carries its chosen print through a restart.
    let frame = api
        .place_shelf_object_styled(
            shelf,
            ShelfObjectKind::Frame,
            ShelfObjectDepth::Board,
            None,
            0,
            None,
            ShelfObjectStyle {
                print_variant: ShelfPrintVariant::Profile,
                ..Default::default()
            },
        )
        .expect("board cat frame");
    assert_eq!(frame.print_variant, ShelfPrintVariant::Profile);
    let listed = api.list_shelf_objects().expect("list");
    assert_eq!(
        listed
            .iter()
            .find(|object| object.id == frame.id)
            .expect("the frame is listed")
            .print_variant,
        ShelfPrintVariant::Profile
    );

    // The picture editor only dresses photos.
    let not_a_photo = api.update_shelf_object_picture(
        frame.id,
        ShelfObjectStyle {
            image_data_url: Some("data:image/jpeg;base64,AAAA".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(
        not_a_photo.expect_err("not a photo").code,
        "invalid_object_picture"
    );
}

#[test]
fn moving_an_anchored_book_to_another_shelf_refuses_and_keeps_the_object() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let first = shelf_id(&api, 0);
    api.set_shelf_width(first, 2000).expect("widen first");
    let second = api.create_shelf(2000).expect("second shelf");
    let alpha = book_id(&api, "alpha");
    let beta = book_id(&api, "beta");
    api.move_book(alpha, first, 0).expect("alpha first");
    api.move_book(beta, first, 1).expect("beta first");
    let candle = api
        .place_shelf_object(
            first,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            Some(alpha),
            12,
        )
        .expect("front candle");

    // The candle describes alpha on the first shelf. Carrying alpha to the
    // second would strand it there or silently move a decoration placed in
    // Edit, so the move refuses and names the object instead.
    let refused = api.move_book(alpha, second.id, 0).expect_err("anchored");
    assert_eq!(refused.code, "anchored_object");
    assert!(refused.message.contains("candle"), "{refused:?}");
    let alpha_after = api
        .list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.id == alpha)
        .expect("alpha");
    assert_eq!(alpha_after.shelf_id, Some(first), "alpha did not move");
    let objects = api.list_shelf_objects().expect("objects");
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0].id, candle.id);
    assert_eq!(objects[0].shelf_id, first);
    assert_eq!(objects[0].book_id, Some(alpha));
    assert_eq!(objects[0].x, 12);

    // The same book reordering on its own shelf is untouched: the anchor
    // stays valid and the object keeps describing it.
    api.move_book(alpha, first, 1).expect("alpha reorders");
    let alpha_after = api
        .list_books()
        .expect("books")
        .into_iter()
        .find(|book| book.id == alpha)
        .expect("alpha");
    assert_eq!(alpha_after.shelf_id, Some(first));
    assert_eq!(alpha_after.slot_index, Some(1));

    // A book with no anchored object moves across shelves as before.
    let gamma = book_id(&api, "gamma");
    api.move_book(gamma, second.id, 0)
        .expect("gamma moves over");
}

#[test]
fn a_board_object_may_not_settle_over_a_neighbour_or_a_book() {
    // A board object's painted box is its seam seat plus its free `x`. The
    // owner's car settled squarely over the alarm clock because nothing
    // checked that painted box against its neighbours: only the seat spend
    // (row room) was refused. A commit whose painted box would intersect
    // another board piece or a book by more than the 2 px tolerance is
    // refused, at both depths of freedom: board pieces stand *between*
    // books in the row, so a settled board box over a spine is the same
    // impossibility as one over another piece. Front remains free.
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let shelf = shelf_id(&api, 0);
    api.set_shelf_width(shelf, 800).expect("widen");
    let beta = book_id(&api, "beta");

    // The clock stands after beta at its seat (x 0): the row shifts gamma
    // right to make its slot, so the seat itself is disjoint from gamma.
    let clock = api
        .place_shelf_object_after(
            shelf,
            ShelfObjectKind::AlarmClock,
            ShelfObjectDepth::Board,
            None,
            0,
            Some(beta),
        )
        .expect("board clock after beta");

    // Over a book: the clock carried 40 px left of its seat paints 29 px
    // into beta (seat = beta's right edge + the 11 px gap).
    let over_book = api
        .move_shelf_object_after(
            clock.id,
            ShelfObjectDepth::Board,
            None,
            Some(-40),
            Some(beta),
        )
        .expect_err("the clock may not settle over beta");
    assert_eq!(over_book.code, "object_overlap", "{over_book:?}");
    let listed = api.list_shelf_objects().expect("objects");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].x, 0, "the refused move changed nothing");
    assert_eq!(listed[0].after_book_id, Some(beta));

    // Over a neighbour: a car appended after the clock at the same seam
    // seats one gap past it; x = -60 paints it 49 px into the clock
    // (84 px wide, its seat 95 px past the clock's seat).
    let over_clock = api
        .place_shelf_object_after(
            shelf,
            ShelfObjectKind::Car,
            ShelfObjectDepth::Board,
            None,
            -60,
            Some(beta),
        )
        .expect_err("the car may not settle over the clock");
    assert_eq!(over_clock.code, "object_overlap", "{over_clock:?}");
    assert_eq!(
        api.list_shelf_objects().expect("objects").len(),
        1,
        "the refused car is not placed"
    );

    // The same cars at their seats are disjoint and land fine.
    let car = api
        .place_shelf_object_after(
            shelf,
            ShelfObjectKind::Car,
            ShelfObjectDepth::Board,
            None,
            0,
            Some(beta),
        )
        .expect("car at its seat, beside the clock");
    let onto_clock = api
        .move_shelf_object_after(car.id, ShelfObjectDepth::Board, None, Some(-30), Some(beta))
        .expect_err("the car may not be dragged onto the clock");
    assert_eq!(onto_clock.code, "object_overlap", "{onto_clock:?}");
    let listed = api
        .list_shelf_objects()
        .expect("objects")
        .into_iter()
        .find(|object| object.id == car.id)
        .expect("car is listed");
    assert_eq!(listed.x, 0, "the refused drag kept the car's seat");

    // Front keeps its freedom: the car may stand over beta in front.
    let in_front = api
        .move_shelf_object_after(car.id, ShelfObjectDepth::Front, Some(beta), Some(0), None)
        .expect("in front, over the book");
    assert_eq!(in_front.depth, ShelfObjectDepth::Front);
}

#[test]
fn the_shelf_object_kinds_are_the_twelve_the_wall_draws() {
    // A wire-spelling guard: the UI's table and this one must agree.
    let spellings = [
        (ShelfObjectKind::Plant, "plant"),
        (ShelfObjectKind::Candle, "candle"),
        (ShelfObjectKind::Frame, "frame"),
        (ShelfObjectKind::Skull, "skull"),
        (ShelfObjectKind::Car, "car"),
        (ShelfObjectKind::Lantern, "lantern"),
        (ShelfObjectKind::Hourglass, "hourglass"),
        (ShelfObjectKind::AlarmClock, "alarmclock"),
        (ShelfObjectKind::Globe, "globe"),
        (ShelfObjectKind::Owl, "owl"),
        (ShelfObjectKind::Dragon, "dragon"),
        (ShelfObjectKind::Photo, "photo"),
    ];
    for (kind, spelling) in spellings {
        assert_eq!(kind.as_str(), spelling);
        assert_eq!(ShelfObjectKind::parse(spelling), Some(kind));
        // Every kind has a declared box and can be stored.
        assert!(object_size_px(kind).width > 0);
        assert!(object_size_px(kind).height > 0);
    }
}

#[test]
fn an_object_moves_to_another_shelf_at_an_anchor_on_the_target() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let first = shelf_id(&api, 0);
    api.set_shelf_width(first, 2000).expect("widen first");
    let second = api.create_shelf(2000).expect("second shelf");
    let alpha = book_id(&api, "alpha");
    let gamma = book_id(&api, "gamma");
    api.move_book(alpha, first, 0).expect("alpha first");
    api.move_book(gamma, second.id, 0).expect("gamma second");
    let candle = api
        .place_shelf_object(
            first,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            Some(alpha),
            12,
        )
        .expect("front candle");

    // Anchoring to a book that stayed behind refuses and writes nothing:
    // the shelf change and the seat are one transaction.
    let refused = api
        .move_shelf_object_to_shelf(
            candle.id,
            Some(second.id),
            ShelfObjectDepth::Front,
            Some(alpha),
            Some(3),
            None,
        )
        .expect_err("anchor on the wrong shelf");
    assert_eq!(refused.code, "invalid_object_anchor");
    let listed = api.list_shelf_objects().expect("objects");
    assert_eq!(listed[0].shelf_id, first);
    assert_eq!(listed[0].book_id, Some(alpha));
    assert_eq!(listed[0].x, 12);

    let moved = api
        .move_shelf_object_to_shelf(
            candle.id,
            Some(second.id),
            ShelfObjectDepth::Front,
            Some(gamma),
            Some(3),
            None,
        )
        .expect("candle crosses in front of gamma");
    assert_eq!(moved.shelf_id, second.id);
    assert_eq!(moved.book_id, Some(gamma));
    assert_eq!(moved.x, 3);
    assert_eq!(moved.after_book_id, None);
    let listed = api.list_shelf_objects().expect("objects");
    assert_eq!(listed[0].shelf_id, second.id);

    // None keeps the shelf, exactly like the same-shelf move.
    let home = api
        .move_shelf_object_to_shelf(
            candle.id,
            None,
            ShelfObjectDepth::Front,
            Some(gamma),
            Some(5),
            None,
        )
        .expect("same-shelf move through the new door");
    assert_eq!(home.shelf_id, second.id);
    assert_eq!(home.x, 5);
}

#[test]
fn a_board_object_crossing_shelves_spends_room_on_the_target_only() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let first = shelf_id(&api, 0);
    api.set_shelf_width(first, 800).expect("widen first");
    let second = api.create_shelf(800).expect("second shelf");
    let gamma = book_id(&api, "gamma");
    api.move_book(gamma, second.id, 0).expect("gamma second");
    let clock = api
        .place_shelf_object(
            first,
            ShelfObjectKind::AlarmClock,
            ShelfObjectDepth::Board,
            None,
            0,
        )
        .expect("board clock");
    let clock_spend = object_size_px(ShelfObjectKind::AlarmClock).width + SPINE_GAP_PX;
    let first_used = api.shelf_room(first).expect("first room").used_px;
    let second_used = api.shelf_room(second.id).expect("second room").used_px;

    let moved = api
        .move_shelf_object_to_shelf(
            clock.id,
            Some(second.id),
            ShelfObjectDepth::Board,
            None,
            Some(0),
            None,
        )
        .expect("clock crosses to the second board");
    assert_eq!(moved.shelf_id, second.id);
    assert_eq!(
        api.shelf_room(first).expect("first room").used_px,
        first_used - clock_spend,
        "the origin board gives its slot back"
    );
    assert_eq!(
        api.shelf_room(second.id).expect("second room").used_px,
        second_used + clock_spend,
        "the target board spends the slot"
    );

    // Take it home, then tighten the target to exactly its spine's room: a
    // cross refused there writes nothing — the clock stays home, on the board.
    api.move_shelf_object_to_shelf(
        clock.id,
        Some(first),
        ShelfObjectDepth::Board,
        None,
        Some(0),
        None,
    )
    .expect("clock crosses home");
    // The clock's own slot does not count against itself: moving it within
    // the target it already stands on would fit, so the refusal must be
    // attempted from the other shelf.
    let second_used = api.shelf_room(second.id).expect("second room").used_px;
    api.set_shelf_width(second.id, second_used)
        .expect("tighten second");
    let refused = api
        .move_shelf_object_to_shelf(
            clock.id,
            Some(second.id),
            ShelfObjectDepth::Board,
            None,
            Some(0),
            None,
        )
        .expect_err("no room on the target");
    assert_eq!(refused.code, "shelf_full");
    assert!(refused.message.contains("free"), "{refused:?}");
    let listed = api.list_shelf_objects().expect("objects");
    assert_eq!(listed[0].id, clock.id);
    assert_eq!(listed[0].shelf_id, first);
    assert_eq!(listed[0].depth, ShelfObjectDepth::Board);
}

#[test]
fn crossing_onto_an_occupied_anchor_bumps_the_occupant_on_the_target() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "gamma"])).expect("scan");
    let first = shelf_id(&api, 0);
    api.set_shelf_width(first, 2000).expect("widen first");
    let second = api.create_shelf(2000).expect("second shelf");
    let alpha = book_id(&api, "alpha");
    let gamma = book_id(&api, "gamma");
    api.move_book(alpha, first, 0).expect("alpha first");
    api.move_book(gamma, second.id, 0).expect("gamma second");
    let occupant = api
        .place_shelf_object(
            second.id,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Front,
            Some(gamma),
            0,
        )
        .expect("front skull");
    let candle = api
        .place_shelf_object(
            first,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Front,
            Some(alpha),
            0,
        )
        .expect("front candle");

    api.move_shelf_object_to_shelf(
        candle.id,
        Some(second.id),
        ShelfObjectDepth::Front,
        Some(gamma),
        Some(2),
        None,
    )
    .expect("candle crosses onto gamma");

    let objects = api.list_shelf_objects().expect("objects");
    let bumped = objects
        .iter()
        .find(|object| object.id == occupant.id)
        .expect("occupant");
    assert_eq!(bumped.shelf_id, second.id);
    assert_eq!(bumped.depth, ShelfObjectDepth::Board);
    assert_eq!(bumped.book_id, None);
    let crossed = objects
        .iter()
        .find(|object| object.id == candle.id)
        .expect("candle");
    assert_eq!(crossed.shelf_id, second.id);
    assert_eq!(crossed.depth, ShelfObjectDepth::Front);
    assert_eq!(crossed.book_id, Some(gamma));
}

#[test]
fn a_resized_object_keeps_its_scale_across_a_relist_a_restart_and_a_move() {
    let (_dir, path, api) = database_at();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    let frame = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Frame,
            ShelfObjectDepth::Front,
            Some(alpha),
            7,
        )
        .expect("front frame");
    assert_eq!(
        frame.scale_pct, 100,
        "a new placement stands at catalogue size"
    );

    let resized = api
        .resize_shelf_object(frame.id, 150)
        .expect("resize the frame");
    assert_eq!(resized.scale_pct, 150);
    assert_eq!(
        resized.depth,
        ShelfObjectDepth::Front,
        "resize is pose, not placement"
    );
    assert_eq!(resized.book_id, Some(alpha));
    assert_eq!(resized.x, 7);
    drop(api);

    let reopened = Api::open(&path).expect("reopen");
    let listed = reopened
        .list_shelf_objects()
        .expect("objects")
        .into_iter()
        .find(|object| object.id == frame.id)
        .expect("the frame is listed");
    assert_eq!(listed.scale_pct, 150, "the scale survives a restart");

    // Anchored depths spend no row width, so the full range is allowed
    // there, and a move carries the scale with the object.
    assert_eq!(
        reopened
            .resize_shelf_object(frame.id, 40)
            .expect("smallest scale")
            .scale_pct,
        40
    );
    assert_eq!(
        reopened
            .resize_shelf_object(frame.id, 200)
            .expect("largest scale")
            .scale_pct,
        200
    );
    let moved = reopened
        .move_shelf_object(frame.id, ShelfObjectDepth::Behind, Some(alpha), Some(3))
        .expect("move behind alpha");
    assert_eq!(moved.scale_pct, 200, "a move keeps the object's scale");
    let listed = reopened
        .list_shelf_objects()
        .expect("objects")
        .into_iter()
        .find(|object| object.id == frame.id)
        .expect("the frame is listed");
    assert_eq!(listed.scale_pct, 200);
}

#[test]
fn a_scale_outside_40_to_200_is_refused_and_changes_nothing() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    let alpha = book_id(&api, "alpha");
    let car = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Car,
            ShelfObjectDepth::Front,
            Some(alpha),
            0,
        )
        .expect("front car");
    api.resize_shelf_object(car.id, 120)
        .expect("resize the car");

    for scale_pct in [39, 201] {
        let error = api
            .resize_shelf_object(car.id, scale_pct)
            .expect_err("an out-of-range scale is refused");
        assert_eq!(error.code, "invalid_object_scale", "{error:?}");
    }
    let listed = api.list_shelf_objects().expect("objects");
    assert_eq!(listed[0].scale_pct, 120, "a refused resize stored nothing");

    let missing = api
        .resize_shelf_object(9999, 100)
        .expect_err("no such object");
    assert_eq!(missing.code, "shelf_object_not_found");
}

#[test]
fn a_board_object_that_outgrows_the_shelf_room_refuses_to_resize_with_numbers() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    // Exactly the room for the spine plus the skull at catalogue size: the
    // skull fits at 100% with nothing left over, and at 200% it needs twice
    // its catalogue width (128 px -> 256 px) plus the seam gap.
    let spine = api.shelf_room(shelf).expect("room").used_px;
    let skull_width = object_size_px(ShelfObjectKind::Skull).width;
    api.set_shelf_width(shelf, spine + skull_width + SPINE_GAP_PX)
        .expect("tight fit");
    let skull = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Board,
            None,
            0,
        )
        .expect("board skull");
    assert_eq!(api.shelf_room(shelf).expect("room").free_px, 0);

    let error = api
        .resize_shelf_object(skull.id, 200)
        .expect_err("the doubled skull does not fit the board");
    assert_eq!(error.code, "shelf_full", "{error:?}");
    assert!(
        error
            .message
            .contains(&format!("{} px", 256 + SPINE_GAP_PX)),
        "needs the scaled width plus its gap: {}",
        error.message
    );
    assert!(
        error
            .message
            .contains(&format!("{} px free", skull_width + SPINE_GAP_PX)),
        "names the room the skull's own slot frees: {}",
        error.message
    );

    let listed = api.list_shelf_objects().expect("objects");
    assert_eq!(
        listed[0].scale_pct, 100,
        "the refused resize stored nothing"
    );
    assert_eq!(api.shelf_room(shelf).expect("room").free_px, 0);
}

#[test]
fn a_resized_board_object_spends_room_at_its_scaled_width() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha"])).expect("scan");
    let shelf = shelf_id(&api, 0);
    api.set_shelf_width(shelf, 800).expect("widen");
    let skull = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Board,
            None,
            0,
        )
        .expect("board skull");
    let before = api.shelf_room(shelf).expect("room").used_px;

    // The catalogue skull is 128 px wide; at 150% it spends 192 px, so the
    // row spends 64 px more and the free room falls by the same.
    let resized = api.resize_shelf_object(skull.id, 150).expect("resize");
    assert_eq!(resized.scale_pct, 150);
    let room = api.shelf_room(shelf).expect("room");
    assert_eq!(room.used_px - before, 192 - 128, "the scaled spend");

    // Shrinking hands the room straight back.
    api.resize_shelf_object(skull.id, 100)
        .expect("back to catalogue");
    assert_eq!(api.shelf_room(shelf).expect("room").used_px, before);
}

#[test]
fn many_mixed_kinds_rest_side_by_side_on_one_stack_top() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let (shelf, base, left) = a_pile_top(&api);

    // Candle (28 px), hourglass (54 px) and owl (64 px) with a little air
    // between them: 150 px against the top book's true surface extent.
    let candle = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Top,
            Some(base),
            left,
        )
        .expect("candle on top");
    let hourglass = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Hourglass,
            ShelfObjectDepth::Top,
            Some(base),
            left + 32,
        )
        .expect("hourglass beside the candle");
    let owl = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Owl,
            ShelfObjectDepth::Top,
            Some(base),
            left + 86,
        )
        .expect("owl beside the hourglass");

    for (object, x) in [(&candle, left), (&hourglass, left + 32), (&owl, left + 86)] {
        let listed = listed_object(&api, object.id);
        assert_eq!(
            listed.depth,
            ShelfObjectDepth::Top,
            "every top object keeps its depth — none is bumped"
        );
        assert_eq!(listed.book_id, Some(base));
        assert_eq!(listed.x, x);
        assert_eq!(listed.scale_pct, 100);
    }
    assert_eq!(api.list_shelf_objects().expect("objects").len(), 3);
}

#[test]
fn overlapping_a_top_peer_is_refused_and_the_occupant_is_not_bumped() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let (shelf, base, left) = a_pile_top(&api);
    let candle = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Top,
            Some(base),
            left,
        )
        .expect("candle on top");

    // A skull starting 10 px into the candle's 28 px box paints over it.
    let error = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Top,
            Some(base),
            left + 10,
        )
        .expect_err("the skull may not settle over the candle");
    assert_eq!(error.code, "object_top_overlap", "{error:?}");
    assert!(
        error.message.contains("skull") && error.message.contains("candle"),
        "names both pieces: {}",
        error.message
    );
    assert!(
        error.message.contains("beside it along the pile"),
        "says where to put it instead: {}",
        error.message
    );

    let objects = api.list_shelf_objects().expect("objects");
    assert_eq!(objects.len(), 1, "the refused skull is not placed");
    let occupant = listed_object(&api, candle.id);
    assert_eq!(
        occupant.depth,
        ShelfObjectDepth::Top,
        "not bumped to the board"
    );
    assert_eq!(occupant.book_id, Some(base));
    assert_eq!(occupant.x, left, "and not moved an inch");
}

#[test]
fn a_top_object_past_the_surface_end_is_refused_with_numbers() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let (shelf, base, left) = a_pile_top(&api);
    let (_, right) = top_extent(&api, base);
    api.place_shelf_object(
        shelf,
        ShelfObjectKind::Candle,
        ShelfObjectDepth::Top,
        Some(base),
        left,
    )
    .expect("candle on top");

    // A skull whose right edge runs 118 px past the surface end, beside —
    // not over — the candle.
    let overhang_x = right.floor() as i64 - 10;
    let error = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Skull,
            ShelfObjectDepth::Top,
            Some(base),
            overhang_x,
        )
        .expect_err("the skull may not overhang the top book");
    assert_eq!(error.code, "object_top_full", "{error:?}");
    assert!(
        error.message.contains("128 px"),
        "needs the skull's catalogue width: {}",
        error.message
    );
    // Free is the largest clear stretch of surface: everything past the
    // candle's right edge to the surface end, floored to whole px.
    let expected_free = (right - (left + 28) as f64).floor() as i64;
    assert!(
        expected_free > 0 && error.message.contains(&format!("{expected_free} px free")),
        "names the free surface ({expected_free} px): {}",
        error.message
    );
    assert_eq!(
        api.list_shelf_objects().expect("objects").len(),
        1,
        "the overhanging skull is not placed"
    );
}

#[test]
fn moving_onto_an_occupied_top_is_refused_and_bumps_nobody() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let (shelf, base, left) = a_pile_top(&api);
    let candle = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Top,
            Some(base),
            left,
        )
        .expect("candle on top");
    let car = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Car,
            ShelfObjectDepth::Top,
            Some(base),
            left + 32,
        )
        .expect("car beside the candle");

    let error = api
        .move_shelf_object(car.id, ShelfObjectDepth::Top, Some(base), Some(left + 5))
        .expect_err("the car may not be dragged onto the candle");
    assert_eq!(error.code, "object_top_overlap", "{error:?}");
    assert!(
        error.message.contains("car") && error.message.contains("candle"),
        "names both pieces: {}",
        error.message
    );

    let candle_after = listed_object(&api, candle.id);
    assert_eq!(
        candle_after.depth,
        ShelfObjectDepth::Top,
        "the occupant stays"
    );
    assert_eq!(candle_after.x, left);
    let car_after = listed_object(&api, car.id);
    assert_eq!(
        car_after.depth,
        ShelfObjectDepth::Top,
        "the refused mover keeps its seat on top"
    );
    assert_eq!(car_after.x, left + 32, "exactly where it stood");
}

#[test]
fn resizing_a_top_object_wider_into_its_peer_is_refused() {
    let (_dir, api) = database();
    api.scan(&source(&["alpha", "beta", "gamma"]))
        .expect("scan");
    let (shelf, base, left) = a_pile_top(&api);
    let car = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Car,
            ShelfObjectDepth::Top,
            Some(base),
            left,
        )
        .expect("car on top");
    let candle = api
        .place_shelf_object(
            shelf,
            ShelfObjectKind::Candle,
            ShelfObjectDepth::Top,
            Some(base),
            left + 78,
        )
        .expect("candle beside the car");

    // At double size the car is 148 px wide and paints 70 px into the candle.
    let error = api
        .resize_shelf_object(car.id, 200)
        .expect_err("the doubled car may not grow into the candle");
    assert_eq!(error.code, "object_top_overlap", "{error:?}");
    assert!(
        error.message.contains("car") && error.message.contains("candle"),
        "names both pieces: {}",
        error.message
    );

    let car_after = listed_object(&api, car.id);
    assert_eq!(car_after.scale_pct, 100, "a refused resize stored nothing");
    assert_eq!(car_after.depth, ShelfObjectDepth::Top);
    let candle_after = listed_object(&api, candle.id);
    assert_eq!(
        candle_after.depth,
        ShelfObjectDepth::Top,
        "the peer is untouched"
    );
    assert_eq!(candle_after.x, left + 78);
}
