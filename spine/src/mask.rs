//! Multi-scale DBNet text mask.
//!
//! The mask is the union of the detector's own probability maps at four input
//! scales, thresholded at the detector's binarisation value. No polygon or
//! colour model is authored by hand: every pixel selected here is what DBNet
//! itself calls text, grown to the word's line box.
//!
//! This replaces the per-box CIELAB segmentation. A box is a rectangle around a
//! whole display word; on the Ready Player One jacket one such rectangle is 24%
//! of the cover, and the old line-colour completion pushed a naive union to 69%
//! and produced MI-GAN mush. The probability map follows the text region itself,
//! so the same title costs ~20-30% and keeps the art between words.

use anyhow::Result;
use image::{GrayImage, RgbImage};

use crate::detect::{Detector, TextBox};
use crate::ops;

/// Detector input sides used by the multi-scale mask. The app works at 600 x
/// 900, so `max` at 320/480/640/960 sees the display title at 224x320, 320x480,
/// 448x640 and 640x960. DBNet misses different words at each scale (the RPO
/// "ONE" is a sliver at 960 and a full blob at 480), so the probability maps
/// are unioned by maximum. `max` is also what the OCR pass uses, so the mask
/// and the QA detector agree on scale semantics.
pub const MASK_SCALES: [u32; 4] = [320, 480, 640, 960];

/// DBNet probability above which a pixel counts as text. The detector's own
/// binarisation threshold is 0.18; keeping the same value here means the mask
/// is the union of exactly what the detector itself would call text.
pub const MASK_PROB_THRESH: f32 = 0.18;

/// Closing radius at 600x900 that fills glyph counters and joins the strokes
/// of a display word into one removal region.
const MASK_CLOSE_R: usize = 6;
/// Extra margin over the probability blob so antialiased edges cannot ghost.
const MASK_DILATE_R: usize = 3;

pub struct MaskResult {
    pub mask: GrayImage,
    /// Detection boxes at the OCR scale, for reporting only.
    pub boxes: Vec<TextBox>,
    /// Inference time for every detection pass (mask scales + map reuse).
    pub secs: f64,
    /// The scales that contributed a detection.
    pub scales: Vec<u32>,
}

/// Multi-scale DBNet mask: union the detector probability maps, threshold at
/// the detector's own 0.18, grow each component to its line box, close to fill
/// hollow glyph interiors, then dilate for antialiasing.
pub fn build_mask_multiscale(det: &mut Detector, img: &RgbImage) -> Result<MaskResult> {
    let (w, h) = img.dimensions();
    let mut acc = vec![0.0f32; (w * h) as usize];
    let mut scales = Vec::new();
    // The 960 map is kept so the reported boxes do not need another inference.
    let mut report_map: Option<(Vec<f32>, usize, usize)> = None;
    let t0 = std::time::Instant::now();
    for &scale in &MASK_SCALES {
        det.limit_side = scale;
        det.limit_type = "max".to_string();
        let pre = det.preprocess(img);
        let (prob, pw, ph) = det.run_map(&pre)?;
        let mut map = GrayImage::new(pw as u32, ph as u32);
        for y in 0..ph {
            for x in 0..pw {
                let v = (prob[y * pw + x].clamp(0.0, 1.0) * 255.0).round() as u8;
                map.put_pixel(x as u32, y as u32, image::Luma([v]));
            }
        }
        let mut hit = false;
        let up = ops::resize_gray(&map, w, h, image::imageops::FilterType::Triangle);
        for (i, a) in acc.iter_mut().enumerate() {
            let v = up.as_raw()[i] as f32 / 255.0;
            if v > *a {
                *a = v;
            }
            if v > MASK_PROB_THRESH {
                hit = true;
            }
        }
        if hit {
            scales.push(scale);
        }
        if scale == 960 {
            report_map = Some((prob, pw, ph));
        }
    }

    let mut mask: Vec<u8> = acc
        .iter()
        .map(|p| if *p > MASK_PROB_THRESH { 255 } else { 0 })
        .collect();

    // DBNet predicts a *shrunken* text region: on the RPO jacket the
    // probability blob covers the middle of each 170 px display word but not
    // its top/bottom strokes, so a strip through the word still shows "R" and
    // "PL". Grow every text component to its line box before filling, which
    // removes the whole word (including counters) instead of a band.
    expand_text_components(&mut mask, w as usize, h as usize);
    ops::close_binary(&mut mask, w as usize, h as usize, MASK_CLOSE_R);
    ops::fill_holes_binary(&mut mask, w as usize, h as usize);
    ops::dilate_binary(&mut mask, w as usize, h as usize, MASK_DILATE_R);

    let boxes = match report_map {
        Some((prob, pw, ph)) => det.boxes_from_map(&prob, pw, ph, (w, h)),
        None => det.detect(img)?.0,
    };
    let secs = t0.elapsed().as_secs_f64();

    let out = GrayImage::from_raw(w, h, mask).expect("mask dimensions");
    Ok(MaskResult {
        mask: out,
        boxes,
        secs,
        scales,
    })
}

/// Grow each thresholded text component to its full line box. DBNet's output
/// is deliberately shrunken; the unclip step that restores it lives in the box
/// path, which the mask no longer uses. A word box is the honest removal
/// region: letters, counters and the gaps between them all belong to the word.
fn expand_text_components(mask: &mut [u8], w: usize, h: usize) {
    let (_, comps) = ops::connected_components(mask, w, h);
    let mut add = Vec::new();
    for c in comps {
        if c.area < 24 {
            continue;
        }
        let bw = (c.x1 - c.x0 + 1) as f32;
        let bh = (c.y1 - c.y0 + 1) as f32;
        let horizontal = bw >= bh;
        // A horizontal line needs 0.38 * height to restore the shrunken top
        // and bottom strokes, and 0.06 * length to cover the first and last
        // glyph. A vertical line uses the transpose.
        let pad_x = if horizontal { 0.06 * bw } else { 0.38 * bw };
        let pad_y = if horizontal { 0.38 * bh } else { 0.06 * bh };
        let x0 = (c.x0 as f32 - pad_x).floor().max(0.0) as usize;
        let x1 = (c.x1 as f32 + pad_x).ceil().min(w as f32 - 1.0) as usize;
        let y0 = (c.y0 as f32 - pad_y).floor().max(0.0) as usize;
        let y1 = (c.y1 as f32 + pad_y).ceil().min(h as f32 - 1.0) as usize;
        add.push((x0, y0, x1, y1));
    }
    for (x0, y0, x1, y1) in add {
        for y in y0..=y1 {
            for x in x0..=x1 {
                mask[y * w + x] = 255;
            }
        }
    }
}

/// Stronger mask for a retry: dilate the same detection further so thin
/// fragments and antialiased edges that survived the first pass are covered.
pub fn strengthen(mask: &GrayImage, extra_r: usize) -> GrayImage {
    let (w, h) = mask.dimensions();
    let mut data = mask.as_raw().clone();
    ops::dilate_binary(&mut data, w as usize, h as usize, extra_r);
    GrayImage::from_raw(w, h, data).expect("strengthened mask dimensions")
}
