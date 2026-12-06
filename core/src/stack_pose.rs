//! The camera and the pure geometry of a pile of books lying flat.
//!
//! A stack is drawn with its own orthographic camera, pitched 10 degrees above
//! the board, while the standing spines stay straight on (`stack-pose.md`). The
//! projection is the one ported from `prototype/stack-pose/two-pitch.html`:
//!
//! ```text
//! screenX = x
//! screenY = -(y·cos φ) + (z·sin φ)      (nearer points sit lower)
//! depth   =  (y·sin φ) + (z·cos φ)
//! ```
//!
//! Everything a band needs comes from its binding identity, so this module is
//! pure and the service, the UI and the tests all ask it the same question. The
//! web's `src/library/stackPose.ts` carries the same table; change both.

/// The pile's camera pitch. The uprights have their own camera and stay at 0.
pub const STACK_PITCH_DEG: f64 = 10.0;

/// A lying book's depth as a fraction of its length. A book is longer than it
/// is deep; the prototype's bands measured ~210 × 146, i.e. 0.70, and the app's
/// spine height is 198–238, so a pile reads at the same proportions.
pub const STACK_DEPTH_RATIO: f64 = 0.70;

/// The tallest a pile may paint: the case's cavity, less a little air so the
/// top band never touches the cavity's clip.
pub const STACK_MAX_HEIGHT_PX: f64 = 256.0;

/// The turn a hand-placed pile uses, in the order the reader stacks them. The
/// reference row from the user's photo is 18 / −9 / 18; a taller pile cycles
/// the same disagreement rather than reading as one slab that slid.
pub const STACK_YAW_STEPS: [f64; 3] = [18.0, -9.0, 18.0];

/// The furthest a band may be turned from the shelf's own axis.
pub const MAX_BAND_YAW_DEG: f64 = 45.0;

/// The furthest a band may slide sideways inside its pile, in CSS pixels.
pub const MAX_BAND_DX_PX: f64 = 80.0;

/// The furthest a band may be pushed into or out of the room, in CSS pixels.
pub const MAX_BAND_DZ_PX: f64 = 160.0;

/// A lying book's length along the shelf: the same number as its standing
/// spine's height, because the book did not change size when it lay down.
pub fn band_length_px(seed: u32) -> f64 {
    (198 + i64::from((seed >> 3) % 41)) as f64
}

/// A lying book's thickness: its standing spine's width.
pub fn band_thickness_px(seed: u32) -> f64 {
    (crate::spine_width::SPINE_MIN_WIDTH_PX + i64::from(seed % 8)) as f64
}

/// A lying book's depth into the room.
pub fn band_depth_px(length_px: f64) -> f64 {
    (length_px * STACK_DEPTH_RATIO).round()
}

/// The turn the default pile gives the band at one position.
pub fn default_yaw_deg(position: usize) -> f64 {
    STACK_YAW_STEPS[position % STACK_YAW_STEPS.len()]
}

/// Half the width a band paints when turned `yaw_deg` about its own centre.
///
/// A band is `length` along x and `depth` along z, so turning it in the shelf
/// plane moves both into x: `(L·|cos θ| + D·|sin θ|) / 2`.
pub fn band_half_extent_px(length_px: f64, depth_px: f64, yaw_deg: f64) -> f64 {
    let turn = yaw_deg.to_radians();
    (length_px * turn.cos().abs() + depth_px * turn.sin().abs()) / 2.0
}

/// One band's physical facts, as the room rule needs them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandShape {
    pub length_px: f64,
    pub depth_px: f64,
    pub yaw_deg: f64,
    pub dx_px: f64,
}

/// The width a pile occupies on the board: the union of its bands' x-extents,
/// never the first band's own box. This is the bug the memory note records.
pub fn pile_footprint_px(bands: &[BandShape]) -> f64 {
    let mut left = f64::INFINITY;
    let mut right = f64::NEG_INFINITY;
    for band in bands {
        let half = band_half_extent_px(band.length_px, band.depth_px, band.yaw_deg);
        left = left.min(band.dx_px - half);
        right = right.max(band.dx_px + half);
    }
    if bands.is_empty() {
        0.0
    } else {
        (right - left).ceil()
    }
}

/// How tall a pile paints, in CSS pixels.
///
/// Each band paints `thickness·cos φ`, and the top band's cover adds
/// `depth·sin φ`; nothing is clipped. `thicknesses` are bottom-first.
pub fn pile_height_px(thicknesses: &[f64], top_depth_px: f64) -> f64 {
    let cos = STACK_PITCH_DEG.to_radians().cos();
    let sin = STACK_PITCH_DEG.to_radians().sin();
    thicknesses.iter().sum::<f64>() * cos + top_depth_px * sin
}

/// The height of the top band's painted top face's front edge, from the board.
///
/// This is the surface an object rests on: the bands' projected thicknesses
/// and nothing else. A cover paints *above* this line, so seating an object at
/// this height is what makes its chin touch the paper rather than float.
pub fn pile_top_face_px(thicknesses: &[f64]) -> f64 {
    thicknesses.iter().sum::<f64>() * STACK_PITCH_DEG.to_radians().cos()
}

/// Whether a pile fits under the case's head.
pub fn pile_fits_height(height_px: f64) -> bool {
    height_px <= STACK_MAX_HEIGHT_PX
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(length: f64, depth: f64, yaw: f64, dx: f64) -> BandShape {
        BandShape {
            length_px: length,
            depth_px: depth,
            yaw_deg: yaw,
            dx_px: dx,
        }
    }

    #[test]
    fn the_footprint_is_the_union_not_the_first_band() {
        // A wide band at the bottom, a narrower one turned and pushed right.
        let bands = [
            band(210.0, 147.0, 0.0, 0.0),
            band(150.0, 105.0, 40.0, 60.0),
        ];
        let first = 2.0 * band_half_extent_px(210.0, 147.0, 0.0);
        let footprint = pile_footprint_px(&bands);
        assert!(
            footprint > first,
            "the shifted band extends the pile beyond the first band: {footprint} vs {first}"
        );
        // ±(75·cos40 + 52.5·sin40) + 60 = ±(57.45 + 33.75) + 60 → 151.2..60.
        let right = 60.0 + band_half_extent_px(150.0, 105.0, 40.0);
        let left = -band_half_extent_px(210.0, 147.0, 0.0);
        assert_eq!(footprint, (right - left).ceil());
    }

    #[test]
    fn a_turned_band_is_wider_than_its_length_only_when_depth_adds_more() {
        // At 45°: (L+D)/2 per side, i.e. L·0.707 + D·0.707.
        let half = band_half_extent_px(200.0, 140.0, 45.0);
        assert!((half - (200.0 + 140.0) * std::f64::consts::FRAC_1_SQRT_2 / 2.0).abs() < 1e-9);
        assert!((band_half_extent_px(200.0, 140.0, 0.0) - 100.0).abs() < 1e-9);
        assert!((band_half_extent_px(200.0, 140.0, -18.0)
            - band_half_extent_px(200.0, 140.0, 18.0))
        .abs()
            < 1e-9);
    }

    #[test]
    fn a_pile_grows_by_its_thicknesses_plus_the_top_cover() {
        let one = pile_height_px(&[30.0], 140.0);
        let three = pile_height_px(&[30.0, 30.0, 30.0], 140.0);
        assert!(three > one);
        assert!((three - one - 2.0 * 30.0 * STACK_PITCH_DEG.to_radians().cos()).abs() < 1e-9);
        assert!(pile_fits_height(pile_height_px(&[30.0; 6], 140.0)));
        assert!(!pile_fits_height(pile_height_px(&[34.0; 9], 160.0)));
    }

    #[test]
    fn the_top_face_is_the_top_bands_front_edge() {
        // Three 30 px bands paint their projection; the cover is above it.
        let thicknesses = [30.0; 3];
        let face = pile_top_face_px(&thicknesses);
        let front = 3.0 * 30.0 * STACK_PITCH_DEG.to_radians().cos();
        assert!((face - front).abs() < 1e-9);
        assert!(pile_height_px(&thicknesses, 140.0) > face);
    }

    #[test]
    fn lengths_and_thicknesses_come_from_the_binding_identity() {
        let seed = crate::spine_width::spine_identity_seed("hash", "T", &[]);
        let length = band_length_px(seed);
        assert!((198.0..=238.0).contains(&length));
        assert!((27.0..=34.0).contains(&band_thickness_px(seed)));
        assert_eq!(default_yaw_deg(0), 18.0);
        assert_eq!(default_yaw_deg(1), -9.0);
        assert_eq!(default_yaw_deg(2), 18.0);
        assert_eq!(default_yaw_deg(3), 18.0);
    }
}
