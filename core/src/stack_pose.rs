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

/// A lying book's depth as a fraction of its (scaled) length. A book is longer
/// than it is deep; the prototype's bands measured ~210 × 146, i.e. 0.70.
pub const STACK_DEPTH_RATIO: f64 = 0.70;

/// The tallest a pile may paint: the case's cavity (264 px), less a little air
/// so the top band never touches the cavity's clip.
pub const STACK_MAX_HEIGHT_PX: f64 = 256.0;

/// The turn a hand-placed pile uses, in the order the reader stacks them. The
/// reference row from the user's photo is 18 / −9 / 18; a taller pile cycles
/// the same disagreement rather than reading as one slab that slid.
pub const STACK_YAW_STEPS: [f64; 3] = [18.0, -9.0, 18.0];

/// The reference turn the pile layout anchors to: the widest default step.
/// The layout origin measures every band at this yaw, never at its stored
/// yaw, so turning a band cannot move any band's centre in layout
/// coordinates. Mirrors `PILE_REFERENCE_YAW_DEG` in `src/library/stackPose.ts`.
pub const PILE_REFERENCE_YAW_DEG: f64 = 18.0;

/// The furthest a band may be turned from the shelf's own axis.
pub const MAX_BAND_YAW_DEG: f64 = 45.0;

/// The furthest a band may slide sideways inside its pile, in CSS pixels.
pub const MAX_BAND_DX_PX: f64 = 80.0;

/// The furthest a band may be pushed into or out of the room, in CSS pixels.
pub const MAX_BAND_DZ_PX: f64 = 160.0;

/// A lying book's painted length against its standing spine, owner-set after
/// the cf0a6b9 pile spanned ~80% of the case: length paints at 0.8× (thickness
/// stays the spine-width identity; depth follows the scaled length). Room
/// math charges this painted footprint. Mirrors `STACK_LENGTH_SCALE` in
/// `src/library/stackPose.ts`.
pub const STACK_LENGTH_SCALE: f64 = 0.8;

/// A lying book's length along the shelf: its standing spine's height at
/// [`STACK_LENGTH_SCALE`].
pub fn band_length_px(seed: u32) -> f64 {
    (198 + i64::from((seed >> 3) % 41)) as f64 * STACK_LENGTH_SCALE
}

/// A lying book's thickness: its standing spine's width, unchanged.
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

/// The sideways slide the default pile gives a band, css px: a small
/// deterministic stagger (−9, +1, +9…) so a fresh pile reads placed by hand.
pub const STACK_DX_STEPS: [f64; 3] = [-9.0, 1.0, 9.0];

pub fn default_dx_px(position: usize) -> f64 {
    STACK_DX_STEPS[position % STACK_DX_STEPS.len()]
}

/// The depth step the default pile gives a band, css px: each higher band
/// sits a little further back, the middle band nudged proud — the
/// prototype's `stepBack` stagger under the pitched camera.
pub fn default_dz_px(position: usize) -> f64 {
    (-6.6 * position as f64 + if position == 1 { 10.2 } else { 0.0 }).round()
}

/// Half the width a band paints when turned `yaw_deg` about its own centre.
///
/// A band is `length` along x and `depth` along z, so turning it in the shelf
/// plane moves both into x: `(L·|cos θ| + D·|sin θ|) / 2`.
pub fn band_half_extent_px(length_px: f64, depth_px: f64, yaw_deg: f64) -> f64 {
    let turn = yaw_deg.to_radians();
    (length_px * turn.cos().abs() + depth_px * turn.sin().abs()) / 2.0
}

/// The full extent a turned band presents along the room's depth axis.
///
/// The same turn that widens the footprint on x also folds part of the book's
/// length into z: `L·|sin θ| + D·|cos θ|`. This is the depth the pitched camera
/// sees as the band's cover, and the number the height guard must use.
pub fn band_spread_px(length_px: f64, depth_px: f64, yaw_deg: f64) -> f64 {
    let turn = yaw_deg.to_radians();
    length_px * turn.sin().abs() + depth_px * turn.cos().abs()
}

/// One band's physical facts, as the room rule and the camera need them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandShape {
    pub length_px: f64,
    pub depth_px: f64,
    pub thickness_px: f64,
    pub yaw_deg: f64,
    pub dx_px: f64,
    pub dz_px: f64,
}

/// The layout origin: the pile's leftmost edge with every band measured at
/// [`PILE_REFERENCE_YAW_DEG`] instead of its stored yaw. No stored yaw feeds
/// it, so turning any band leaves every band's centre (`dx - anchor`) where
/// it was. Mirrors `pileAnchorLeft` in `src/library/stackPose.ts`.
pub fn pile_anchor_left_px(bands: &[BandShape]) -> f64 {
    let mut anchor = f64::INFINITY;
    for band in bands {
        let half = band_half_extent_px(
            band.length_px,
            band.depth_px,
            PILE_REFERENCE_YAW_DEG,
        );
        anchor = anchor.min(band.dx_px - half);
    }
    if bands.is_empty() {
        0.0
    } else {
        anchor
    }
}

/// The width a pile occupies on the board: the union of its bands' x-extents,
/// never the first band's own box, widened when the reference anchor sits
/// left of that union so the web layout's paint stays inside its box.
/// Mirrors `pileFootprint` in `src/library/stackPose.ts`.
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
        (right - left).max(right - pile_anchor_left_px(bands)).ceil()
    }
}

/// The pile's screen-space extents in the projection's own down-positive `y`:
/// `(lowest, highest)`. Every band is lifted by the thicknesses below it, then
/// projected. A turned band's near corner hangs lower, which is the part the
/// declared thickness sum misses.
pub fn pile_screen_extents_px(bands: &[BandShape]) -> (f64, f64) {
    let cos = STACK_PITCH_DEG.to_radians().cos();
    let sin = STACK_PITCH_DEG.to_radians().sin();
    let mut lowest = f64::NEG_INFINITY;
    let mut highest = f64::INFINITY;
    let mut base = 0.0;
    for band in bands {
        let spread = band_spread_px(band.length_px, band.depth_px, band.yaw_deg);
        // The nearest corner of the bottom face paints lowest...
        lowest = lowest.max(-(base * cos) + (spread / 2.0 + band.dz_px) * sin);
        // ...and the farthest corner of the top face paints highest.
        highest =
            highest.min(-((base + band.thickness_px) * cos) - (spread / 2.0 - band.dz_px) * sin);
        base += band.thickness_px;
    }
    (lowest, highest)
}

/// How tall a pile paints, in CSS pixels, from its lowest painted pixel to its
/// highest. A depth shift moves every band together, so it cancels here; a turn
/// does not, because it changes the spread each band presents.
pub fn pile_height_px(bands: &[BandShape]) -> f64 {
    if bands.is_empty() {
        return 0.0;
    }
    let (lowest, highest) = pile_screen_extents_px(bands);
    lowest - highest
}

/// The painted height of the pile's top face's **near edge**, measured up from
/// the pile's lowest painted pixel.
///
/// This is the surface an object's chin must touch. The cover paints above and
/// behind this line, so seating at the near edge puts the chin on the front lip
/// of the paper rather than floating over the declared box.
pub fn pile_top_face_px(bands: &[BandShape]) -> f64 {
    let Some(top) = bands.last() else {
        return 0.0;
    };
    let cos = STACK_PITCH_DEG.to_radians().cos();
    let sin = STACK_PITCH_DEG.to_radians().sin();
    let (lowest, _) = pile_screen_extents_px(bands);
    let base = bands[..bands.len() - 1]
        .iter()
        .map(|band| band.thickness_px)
        .sum::<f64>();
    let spread = band_spread_px(top.length_px, top.depth_px, top.yaw_deg);
    let near_edge = -((base + top.thickness_px) * cos) + (spread / 2.0 + top.dz_px) * sin;
    lowest - near_edge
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
            thickness_px: 30.0,
            yaw_deg: yaw,
            dx_px: dx,
            dz_px: 0.0,
        }
    }

    #[test]
    fn the_footprint_is_the_union_not_the_first_band() {
        // A wide band at the bottom, a narrower one turned and pushed right.
        let bands = [band(210.0, 147.0, 0.0, 0.0), band(150.0, 105.0, 40.0, 60.0)];
        let first = 2.0 * band_half_extent_px(210.0, 147.0, 0.0);
        let footprint = pile_footprint_px(&bands);
        assert!(
            footprint > first,
            "the shifted band extends the pile beyond the first band: {footprint} vs {first}"
        );
        // ±(75·cos40 + 52.5·sin40) + 60 = ±(57.45 + 33.75) + 60 → 151.2..60.
        let right = 60.0 + band_half_extent_px(150.0, 105.0, 40.0);
        let left = -band_half_extent_px(210.0, 147.0, 0.0);
        // The charged width also reaches from the reference anchor (the 210
        // band at 18°: −122.57) to that right edge: ceil(151.2 + 122.57) = 274.
        let anchor = -band_half_extent_px(210.0, 147.0, PILE_REFERENCE_YAW_DEG);
        assert_eq!(footprint, (right - left).max(right - anchor).ceil());
        assert_eq!(footprint, 274.0);
    }

    #[test]
    fn turning_any_band_never_moves_the_anchor() {
        // The turn-in-place invariant on the Rust side: the anchor reads no
        // stored yaw, so sweeping any band's turn leaves every centre
        // (`dx - anchor`) exactly where it was.
        let bands = [band(190.0, 133.0, 18.0, -9.0), band(210.0, 147.0, -9.0, 1.0)];
        let anchor = pile_anchor_left_px(&bands);
        for yaw in [-45.0, 0.0, 45.0] {
            let mut turned = bands;
            turned[1].yaw_deg = yaw;
            assert_eq!(pile_anchor_left_px(&turned), anchor, "top at {yaw}");
            let mut turned = bands;
            turned[0].yaw_deg = yaw;
            assert_eq!(pile_anchor_left_px(&turned), anchor, "bottom at {yaw}");
        }
    }

    #[test]
    fn a_turned_band_is_wider_than_its_length_only_when_depth_adds_more() {
        // At 45°: (L+D)/2 per side, i.e. L·0.707 + D·0.707.
        let half = band_half_extent_px(200.0, 140.0, 45.0);
        assert!((half - (200.0 + 140.0) * std::f64::consts::FRAC_1_SQRT_2 / 2.0).abs() < 1e-9);
        assert!((band_half_extent_px(200.0, 140.0, 0.0) - 100.0).abs() < 1e-9);
        assert!(
            (band_half_extent_px(200.0, 140.0, -18.0) - band_half_extent_px(200.0, 140.0, 18.0))
                .abs()
                < 1e-9
        );
        // The spread is the depth axis's share of the same turn.
        assert!((band_spread_px(200.0, 140.0, 0.0) - 140.0).abs() < 1e-9);
        assert!((band_spread_px(200.0, 140.0, 90.0) - 200.0).abs() < 1e-9);
    }

    #[test]
    fn a_pile_grows_by_its_thicknesses_plus_the_top_cover() {
        let one = pile_height_px(&[band(210.0, 147.0, 0.0, 0.0)]);
        let three = pile_height_px(&[
            band(210.0, 147.0, 0.0, 0.0),
            band(210.0, 147.0, 0.0, 0.0),
            band(210.0, 147.0, 0.0, 0.0),
        ]);
        assert!(three > one);
        let declared = 3.0 * 30.0 * STACK_PITCH_DEG.to_radians().cos()
            + 147.0 * STACK_PITCH_DEG.to_radians().sin();
        assert!(
            (three - declared).abs() < 1e-9,
            "square bands paint their thicknesses plus the top cover: {three} vs {declared}"
        );
        assert!(pile_fits_height(pile_height_px(
            &[band(210.0, 147.0, 0.0, 0.0); 6]
        )));
        assert!(!pile_fits_height(pile_height_px(
            &[band(210.0, 147.0, 0.0, 0.0); 9]
        )));
    }

    #[test]
    fn a_turn_paints_taller_than_the_declared_thicknesses() {
        let straight = band(238.0, 167.0, 0.0, 0.0);
        let mut turned = straight;
        turned.yaw_deg = MAX_BAND_YAW_DEG;
        assert!(
            pile_height_px(&[turned]) > pile_height_px(&[straight]),
            "a turned band's near corner hangs lower than a square band's"
        );
        // A depth shift moves the whole pile, so it cannot change its height.
        let mut shifted = straight;
        shifted.dz_px = MAX_BAND_DZ_PX;
        assert!((pile_height_px(&[shifted]) - pile_height_px(&[straight])).abs() < 1e-9);
    }

    #[test]
    fn the_top_face_is_the_top_bands_near_edge() {
        // Three 30 px bands, square to the camera: the near edge is exactly the
        // projected thicknesses above the pile's lowest pixel.
        let bands = [
            band(210.0, 147.0, 0.0, 0.0),
            band(210.0, 147.0, 0.0, 0.0),
            band(210.0, 147.0, 0.0, 0.0),
        ];
        let face = pile_top_face_px(&bands);
        let front = 3.0 * 30.0 * STACK_PITCH_DEG.to_radians().cos();
        assert!((face - front).abs() < 1e-9);
        assert!(pile_height_px(&bands) > face, "the cover paints above it");
        assert!(face > 0.0);
    }

    #[test]
    fn the_tallest_legal_pile_fits_the_cavity_even_fully_turned() {
        // The worst legal turn and the widest binding the app draws: seven
        // 34 px bands paint past the cavity, six do not. The guard is on the
        // projection, so a turned pile is not quietly taller than its budget.
        let mut bands = vec![
            BandShape {
                length_px: 238.0,
                depth_px: 167.0,
                thickness_px: 34.0,
                yaw_deg: MAX_BAND_YAW_DEG,
                dx_px: 0.0,
                dz_px: MAX_BAND_DZ_PX,
            };
            7
        ];
        assert!(
            !pile_fits_height(pile_height_px(&bands)),
            "seven fully turned bands are refused"
        );
        bands.remove(0);
        let legal = pile_height_px(&bands);
        assert!(pile_fits_height(legal), "six bands fit: {legal}");
        assert!(
            legal < 264.0,
            "a legal pile fits the 264 px cavity: {legal}"
        );
    }

    #[test]
    fn lengths_and_thicknesses_come_from_the_binding_identity() {
        let seed = crate::spine_width::spine_identity_seed("hash", "T", &[]);
        let length = band_length_px(seed);
        assert!((198.0 * STACK_LENGTH_SCALE..=238.0 * STACK_LENGTH_SCALE).contains(&length));
        assert!((27.0..=34.0).contains(&band_thickness_px(seed)));
        assert_eq!(default_yaw_deg(0), 18.0);
        assert_eq!(default_yaw_deg(1), -9.0);
        assert_eq!(default_yaw_deg(2), 18.0);
        assert_eq!(default_yaw_deg(3), 18.0);
    }

    #[test]
    fn the_default_pile_staggers_sideways_and_steps_back() {
        assert_eq!(
            (0..4).map(default_dx_px).collect::<Vec<_>>(),
            vec![-9.0, 1.0, 9.0, -9.0]
        );
        assert_eq!(
            (0..4).map(default_dz_px).collect::<Vec<_>>(),
            vec![0.0, 4.0, -13.0, -20.0]
        );
    }
}
