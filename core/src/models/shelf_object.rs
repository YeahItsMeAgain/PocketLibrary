//! Shelf objects: the little things standing on a shelf board.
//!
//! An object has a kind (the twelve the wall draws) and a depth. `Behind` and
//! `Front` overlap the one book they are anchored to and spend no row width;
//! `Board` stands in the row and spends its own width, exactly like a spine;
//! `Top` rests on a pile's painted top face (ticket 03).
//!
//! The wire types live here rather than in `models.rs` so the model module
//! stays under its size budget; they are still the same camelCase contract the
//! UI reads.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ToSql, ToSqlOutput, ValueRef};
use serde::{Deserialize, Serialize};

/// The little objects the reader may stand on a shelf.
///
/// The wire spelling is the art's own name; `docs/agents/shelf-object-art.md`
/// describes each drawing. Sizes live in [`object_size_px`], not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfObjectKind {
    Plant,
    Candle,
    Frame,
    Skull,
    Car,
    Lantern,
    Hourglass,
    AlarmClock,
    Globe,
    Owl,
    Dragon,
    Photo,
}

impl ShelfObjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Plant => "plant",
            Self::Candle => "candle",
            Self::Frame => "frame",
            Self::Skull => "skull",
            Self::Car => "car",
            Self::Lantern => "lantern",
            Self::Hourglass => "hourglass",
            Self::AlarmClock => "alarmclock",
            Self::Globe => "globe",
            Self::Owl => "owl",
            Self::Dragon => "dragon",
            Self::Photo => "photo",
        }
    }

    /// The kind a stored string names, or `None` for anything the shelf does
    /// not draw. The database CHECK is the second gate; this one parses reads.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plant" => Some(Self::Plant),
            "candle" => Some(Self::Candle),
            "frame" => Some(Self::Frame),
            "skull" => Some(Self::Skull),
            "car" => Some(Self::Car),
            "lantern" => Some(Self::Lantern),
            "hourglass" => Some(Self::Hourglass),
            "alarmclock" => Some(Self::AlarmClock),
            "globe" => Some(Self::Globe),
            "owl" => Some(Self::Owl),
            "dragon" => Some(Self::Dragon),
            "photo" => Some(Self::Photo),
            _ => None,
        }
    }
}

/// Which picture a `frame` kind stands. The three prints share one kind and
/// one box; the variant only changes the art inside the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfPrintVariant {
    #[default]
    Current,
    Profile,
    Sleep,
}

impl ShelfPrintVariant {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Profile => "profile",
            Self::Sleep => "sleep",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "current" => Some(Self::Current),
            "profile" => Some(Self::Profile),
            "sleep" => Some(Self::Sleep),
            _ => None,
        }
    }
}

impl ToSql for ShelfPrintVariant {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for ShelfPrintVariant {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Self::parse(text).ok_or_else(|| {
            FromSqlError::Other(format!("unknown shelf print variant {text:?}").into())
        })
    }
}

/// The moulding a `photo` kind is framed in, chosen on the Edit picture page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfPhotoFinish {
    #[default]
    Black,
    Gilt,
    Walnut,
    Silver,
}

impl ShelfPhotoFinish {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Black => "black",
            Self::Gilt => "gilt",
            Self::Walnut => "walnut",
            Self::Silver => "silver",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "black" => Some(Self::Black),
            "gilt" => Some(Self::Gilt),
            "walnut" => Some(Self::Walnut),
            "silver" => Some(Self::Silver),
            _ => None,
        }
    }
}

impl ToSql for ShelfPhotoFinish {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for ShelfPhotoFinish {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Self::parse(text).ok_or_else(|| {
            FromSqlError::Other(format!("unknown shelf photo finish {text:?}").into())
        })
    }
}

/// How a styled kind (a cat `frame`, a `photo`) is dressed. One struct so a
/// placement and an Edit-picture save carry exactly the same fields. Only the
/// fields a kind uses are honoured: a frame reads `print_variant`, a photo
/// reads the rest, and every other kind stores the defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShelfObjectStyle {
    pub print_variant: ShelfPrintVariant,
    pub finish: ShelfPhotoFinish,
    pub mat: bool,
    pub crop_zoom: i64,
    pub pan_x: i64,
    pub pan_y: i64,
    /// A downscaled `data:image/...` URL for a `photo` object. The DB CHECK
    /// bounds its length; the service refuses anything that is not one.
    pub image_data_url: Option<String>,
}

impl Default for ShelfObjectStyle {
    fn default() -> Self {
        Self {
            print_variant: ShelfPrintVariant::Current,
            finish: ShelfPhotoFinish::Black,
            mat: true,
            crop_zoom: 100,
            pan_x: 50,
            pan_y: 50,
            image_data_url: None,
        }
    }
}

impl ToSql for ShelfObjectKind {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for ShelfObjectKind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Self::parse(text).ok_or_else(|| {
            FromSqlError::Other(format!("unknown shelf object kind {text:?}").into())
        })
    }
}

/// Where an object stands.
///
/// `Behind` and `Front` overlap the one book they are anchored to and spend no
/// row width. `Board` stands in the row and spends its own width. `Top` rests
/// on the pile whose base book it names, on that pile's *painted* top face
/// rather than the base's declared box (ticket 03); it spends no row width
/// either, because the pile underneath already does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShelfObjectDepth {
    Behind,
    Board,
    Front,
    Top,
}

impl ShelfObjectDepth {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Behind => "behind",
            Self::Board => "board",
            Self::Front => "front",
            Self::Top => "top",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "behind" => Some(Self::Behind),
            "board" => Some(Self::Board),
            "front" => Some(Self::Front),
            "top" => Some(Self::Top),
            _ => None,
        }
    }

    /// Whether this depth overlaps a book or a pile instead of taking row room.
    pub fn is_anchored(self) -> bool {
        !matches!(self, Self::Board)
    }

    /// Whether this depth rests on a stack.
    pub fn is_on_top(self) -> bool {
        matches!(self, Self::Top)
    }
}

impl ToSql for ShelfObjectDepth {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(ToSqlOutput::from(self.as_str()))
    }
}

impl FromSql for ShelfObjectDepth {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        let text = value.as_str()?;
        Self::parse(text).ok_or_else(|| {
            FromSqlError::Other(format!("unknown shelf object depth {text:?}").into())
        })
    }
}

/// One object standing on a shelf.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfObject {
    pub id: i64,
    pub shelf_id: i64,
    pub kind: ShelfObjectKind,
    pub depth: ShelfObjectDepth,
    /// The book this object describes; `None` only for a `board` object.
    pub book_id: Option<i64>,
    /// A `board` object's row position: it stands immediately after this
    /// book. `None` means after the whole row. Always `None` for an anchored
    /// depth (`behind`/`front`/`top`), whose `book_id` is the anchor.
    pub after_book_id: Option<i64>,
    /// Left edge from the anchor's left edge, in CSS pixels. On the board it
    /// is the free offset from the object's seam seat (its flex slot): the
    /// painted box is seat + `x`, so a board object can stand anywhere the
    /// drawn interior allows while still spending its slot's width. Rows
    /// written before free board motion store `0` — the seat itself.
    pub x: i64,
    /// Which cat print a `frame` stands (the default `current` for every
    /// other kind).
    pub print_variant: ShelfPrintVariant,
    /// The `photo` kind's frame finish, mat and crop, from the Edit picture
    /// page. Defaults everywhere else.
    pub finish: ShelfPhotoFinish,
    pub mat: bool,
    /// Crop zoom percent, 100..=220.
    pub crop_zoom: i64,
    /// Picture pan, 0..=100 each way (background-position percent).
    pub pan_x: i64,
    pub pan_y: i64,
    /// The `photo` kind's downscaled picture as a data URL; `None` otherwise.
    pub image_data_url: Option<String>,
    /// The reader-set uniform scale, percent of catalogue size, 40..=200.
    /// Rows written before scale existed read back at the default.
    #[serde(default = "default_scale_pct")]
    pub scale_pct: i64,
}

/// The smallest reader-set scale, percent of catalogue.
pub const OBJECT_SCALE_MIN_PCT: i64 = 40;
/// The largest reader-set scale, percent of catalogue.
pub const OBJECT_SCALE_MAX_PCT: i64 = 200;
/// The scale a newly placed (or pre-scale) object stands at.
pub const OBJECT_SCALE_DEFAULT_PCT: i64 = 100;

fn default_scale_pct() -> i64 {
    OBJECT_SCALE_DEFAULT_PCT
}

/// A shelf object's declared drawing box, in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShelfObjectSize {
    pub width: i64,
    pub height: i64,
}

/// The box each kind is drawn in, bottom edge on the shelf floor.
///
/// These are the prototype's scene units, which are the app's CSS pixels: a
/// standing book is 228 scene px there and 198–238 css px here. The web's
/// `src/library/shelfObjectPlan.ts` carries the same table; change both.
pub fn object_size_px(kind: ShelfObjectKind) -> ShelfObjectSize {
    match kind {
        ShelfObjectKind::Plant => ShelfObjectSize {
            width: 72,
            height: 212,
        },
        ShelfObjectKind::Candle => ShelfObjectSize {
            // free.html's 46 x 143.75 scene box at its own fitCase scale
            // (358/586 = 0.6109 at the 390 phone) -> 28 x 88 css px. Mirrors
            // `OBJECT_SIZES.candle` in `src/library/shelfObjectPlan.ts`.
            width: 28,
            height: 88,
        },
        ShelfObjectKind::Frame => ShelfObjectSize {
            width: 70,
            height: 85,
        },
        ShelfObjectKind::Skull => ShelfObjectSize {
            width: 128,
            height: 128,
        },
        ShelfObjectKind::Car => ShelfObjectSize {
            width: 74,
            height: 36,
        },
        ShelfObjectKind::Lantern => ShelfObjectSize {
            width: 56,
            height: 110,
        },
        ShelfObjectKind::Hourglass => ShelfObjectSize {
            width: 54,
            height: 96,
        },
        ShelfObjectKind::AlarmClock => ShelfObjectSize {
            width: 84,
            height: 92,
        },
        ShelfObjectKind::Globe => ShelfObjectSize {
            width: 92,
            height: 128,
        },
        ShelfObjectKind::Owl => ShelfObjectSize {
            width: 64,
            height: 96,
        },
        // The surveyed wingspan prototype's 220 x 178 scene box. Mirrors
        // `OBJECT_SIZES.dragon` in `src/library/shelfObjectPlan.ts`.
        ShelfObjectKind::Dragon => ShelfObjectSize {
            width: 220,
            height: 178,
        },
        // A photo wears the cat frame's box: the picture changes, the room it
        // spends does not. Mirrors `OBJECT_SIZES.photo`.
        ShelfObjectKind::Photo => ShelfObjectSize {
            width: 70,
            height: 85,
        },
    }
}

/// One kind's box at a reader-set scale percent, proportions kept.
///
/// The rounding matches the web's `Math.round((dim * scalePct) / 100)` per
/// dimension — `(dim * scale + 50) / 100` for the non-negative sizes here —
/// so core room/paint refusals agree with what the wall paints. Mirrors
/// `scaledSize` in `src/library/shelfObjectPlan.ts`; change both.
pub fn object_scaled_size_px(kind: ShelfObjectKind, scale_pct: i64) -> ShelfObjectSize {
    let base = object_size_px(kind);
    ShelfObjectSize {
        width: (base.width * scale_pct + 50) / 100,
        height: (base.height * scale_pct + 50) / 100,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_round_trips_through_its_wire_spelling() {
        for kind in [
            ShelfObjectKind::Plant,
            ShelfObjectKind::Candle,
            ShelfObjectKind::Frame,
            ShelfObjectKind::Skull,
            ShelfObjectKind::Car,
            ShelfObjectKind::Lantern,
            ShelfObjectKind::Hourglass,
            ShelfObjectKind::AlarmClock,
            ShelfObjectKind::Globe,
            ShelfObjectKind::Owl,
            ShelfObjectKind::Dragon,
            ShelfObjectKind::Photo,
        ] {
            assert_eq!(ShelfObjectKind::parse(kind.as_str()), Some(kind));
            let size = object_size_px(kind);
            assert!(size.width > 0 && size.height > 0);
        }
        assert_eq!(ShelfObjectKind::parse("lamp"), None);
    }

    #[test]
    fn the_depths_are_exactly_the_four_the_wall_honours() {
        for depth in [
            ShelfObjectDepth::Behind,
            ShelfObjectDepth::Board,
            ShelfObjectDepth::Front,
            ShelfObjectDepth::Top,
        ] {
            assert_eq!(ShelfObjectDepth::parse(depth.as_str()), Some(depth));
        }
        assert_eq!(ShelfObjectDepth::parse("on-top"), None);
        assert!(ShelfObjectDepth::Behind.is_anchored());
        assert!(ShelfObjectDepth::Front.is_anchored());
        assert!(ShelfObjectDepth::Top.is_on_top());
        assert!(!ShelfObjectDepth::Board.is_anchored());
    }

    #[test]
    fn a_scaled_size_keeps_proportions_and_rounds_like_the_wall() {
        // At scale 100 every kind paints exactly its catalogue box.
        for kind in [ShelfObjectKind::Skull, ShelfObjectKind::Candle] {
            assert_eq!(
                object_scaled_size_px(kind, OBJECT_SCALE_DEFAULT_PCT),
                object_size_px(kind)
            );
        }
        // A skull is 128 x 128: half and double are exact.
        assert_eq!(
            object_scaled_size_px(ShelfObjectKind::Skull, 50),
            ShelfObjectSize {
                width: 64,
                height: 64
            }
        );
        assert_eq!(
            object_scaled_size_px(ShelfObjectKind::Skull, 200),
            ShelfObjectSize {
                width: 256,
                height: 256
            }
        );
        // A frame is 70 x 85: at 133% that is 93.1 x 113.05, rounding to
        // 93 x 113 — the same numbers `Math.round` gives on the web.
        assert_eq!(
            object_scaled_size_px(ShelfObjectKind::Frame, 133),
            ShelfObjectSize {
                width: 93,
                height: 113
            }
        );
    }

    #[test]
    fn the_sizes_are_the_art_rules_measured_against_a_book() {
        // A skull is at least 55% of a 228 px standing book; a car below 12%
        // reads as a speck.
        assert!(object_size_px(ShelfObjectKind::Skull).height >= 125);
        assert!(object_size_px(ShelfObjectKind::Car).height >= 27);
        // The dragon on a skull uses the surveyed 220 x 178 prototype box.
        let dragon = object_size_px(ShelfObjectKind::Dragon);
        assert_eq!((dragon.width, dragon.height), (220, 178));
    }
}
