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

/// YCrCb's Cr plane, as an RGB image the detector can read. A coloured
/// display outline (an orange stroke on a pale jacket) is a strong red
/// difference and survives here even when its hollow interior reads as
/// background in the luminance image.
fn cr_plate(img: &RgbImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels() {
        let r = p[0] as f32;
        let g = p[1] as f32;
        let b = p[2] as f32;
        let yy = 0.299 * r + 0.587 * g + 0.114 * b;
        let cr = (128.0 + 0.713 * (r - yy)).clamp(0.0, 255.0) as u8;
        out.put_pixel(x, y, image::Rgb([cr, cr, cr]));
    }
    out
}

/// A text mask derived from the Cr chroma plane, for repair windows only.
///
/// Hollow display type with a coloured outline (the US Ready Player One
/// paperback's orange-stroked white letters) reads as background in the
/// luminance detector: the fill is pale and the stroke is thin, so the whole
/// "ONE" word scores under 0.18. The outline itself is a strong red difference,
/// and DBNet sees it as text at a 480 px detector input. This mask is never
/// unioned into the cover mask (that would change window choice and over-mask
/// colourful art); the repair adds it to the chosen window's local mask only.
pub fn chroma_mask(img: &RgbImage, det: &mut Detector) -> Result<GrayImage> {
    let (w, h) = img.dimensions();
    let plate = cr_plate(img);
    det.limit_side = 480;
    det.limit_type = "max".to_string();
    let pre = det.preprocess(&plate);
    let (prob, pw, ph) = det.run_map(&pre)?;
    let mut map = GrayImage::new(pw as u32, ph as u32);
    for y in 0..ph {
        for x in 0..pw {
            let v = (prob[y * pw + x].clamp(0.0, 1.0) * 255.0).round() as u8;
            map.put_pixel(x as u32, y as u32, image::Luma([v]));
        }
    }
    let up = ops::resize_gray(&map, w, h, image::imageops::FilterType::Triangle);
    let mut mask: Vec<u8> = up
        .as_raw()
        .iter()
        .map(|p| {
            if *p as f32 / 255.0 > MASK_PROB_THRESH {
                255
            } else {
                0
            }
        })
        .collect();
    expand_text_components(&mut mask, w as usize, h as usize);
    ops::close_binary(&mut mask, w as usize, h as usize, MASK_CLOSE_R);
    ops::fill_holes_binary(&mut mask, w as usize, h as usize);
    ops::dilate_binary(&mut mask, w as usize, h as usize, MASK_DILATE_R);
    Ok(GrayImage::from_raw(w, h, mask).expect("chroma mask dimensions"))
}

/// Grow a repair mask through flat, pale pixels that touch it.
///
/// A display glyph cut by the window keeps a large white fill: the coloured
/// outline is masked but the counter/fill is not enclosed, so `fill_holes`
/// cannot take it. The fill is flat and pale; the cover art around it is
/// textured. Flood from the mask through low-gradient, pale pixels only, inside
/// the window, so the whole glyph body is repaired without a blanket dilate.
///
/// Returns `None` when the flood would take more than half the window: that is
/// a pale background or sky, not a glyph fill, and the caller must not claim a
/// clean pass after a failed retry.
pub fn grow_flat(mask: &GrayImage, window: &RgbImage) -> Option<GrayImage> {
    use std::collections::VecDeque;
    let (w, h) = mask.dimensions();
    let (wi, hi) = (w as usize, h as usize);
    if wi == 0 || hi == 0 {
        return Some(mask.clone());
    }
    let gray = ops::to_gray(window);
    let edges = ops::edge_mask(gray.as_raw(), wi, hi, 28.0);
    let original = mask.as_raw().clone();
    let mut data = original.clone();
    let mut queue: VecDeque<usize> = data
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0)
        .map(|(i, _)| i)
        .collect();
    // A glyph fill cut by the window border has no masked seed on that side.
    // Pale, flat border pixels are the fill or the sky; both are safe to
    // repair and otherwise keep their letter shape.
    for x in 0..wi {
        for y in [0, hi - 1] {
            let i = y * wi + x;
            if data[i] == 0 && edges[i] == 0 && gray.as_raw()[i] > 170 {
                data[i] = 255;
                queue.push_back(i);
            }
        }
    }
    for y in 0..hi {
        for x in [0, wi - 1] {
            let i = y * wi + x;
            if data[i] == 0 && edges[i] == 0 && gray.as_raw()[i] > 170 {
                data[i] = 255;
                queue.push_back(i);
            }
        }
    }
    let limit = wi * hi / 2;
    let mut grown = data.iter().filter(|v| **v > 0).count();
    if grown > limit {
        return None;
    }
    while let Some(i) = queue.pop_front() {
        let x = i % wi;
        let y = i / wi;
        let mut push = |n: usize, data: &mut Vec<u8>, queue: &mut VecDeque<usize>| {
            if data[n] == 0 && edges[n] == 0 && gray.as_raw()[n] > 170 {
                data[n] = 255;
                queue.push_back(n);
                grown += 1;
            }
        };
        if x > 0 {
            push(i - 1, &mut data, &mut queue);
        }
        if x + 1 < wi {
            push(i + 1, &mut data, &mut queue);
        }
        if y > 0 {
            push(i - wi, &mut data, &mut queue);
        }
        if y + 1 < hi {
            push(i + wi, &mut data, &mut queue);
        }
        if grown > limit {
            return None;
        }
    }
    Some(GrayImage::from_raw(w, h, data).expect("grown mask dimensions"))
}

/// Pixel-wise union of two same-size masks.
pub fn union(a: &GrayImage, b: &GrayImage) -> GrayImage {
    let (w, h) = a.dimensions();
    let mut data = a.as_raw().clone();
    for (i, v) in b.as_raw().iter().enumerate() {
        if *v > 0 {
            data[i] = 255;
        }
    }
    GrayImage::from_raw(w, h, data).expect("union dimensions")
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

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma, Rgb, RgbImage};

    #[test]
    fn grow_flat_takes_an_open_pale_fill() {
        let (w, h) = (100u32, 100u32);
        let mut window = RgbImage::from_pixel(w, h, Rgb([30, 30, 30]));
        // A pale glyph fill cut open at the window border, next to a masked
        // stroke. The border seed is what lets the flood enter the fill.
        for y in 20..50 {
            for x in 20..100 {
                window.put_pixel(x, y, Rgb([245, 245, 245]));
            }
        }
        let mut mask = GrayImage::new(w, h);
        for y in 20..50 {
            for x in 18..20 {
                mask.put_pixel(x, y, Luma([255]));
            }
        }
        let before = mask.as_raw().iter().filter(|v| **v > 0).count();
        let grown = grow_flat(&mask, &window).expect("bounded fill");
        let after = grown.as_raw().iter().filter(|v| **v > 0).count();
        assert!(
            after > before + 800,
            "the open pale fill must be taken: {before} -> {after}"
        );
    }

    #[test]
    fn grow_flat_refuses_a_whole_pale_background() {
        let (w, h) = (100u32, 100u32);
        let window = RgbImage::from_pixel(w, h, Rgb([245, 245, 245]));
        let mut mask = GrayImage::new(w, h);
        for y in 0..10 {
            for x in 0..10 {
                mask.put_pixel(x, y, Luma([255]));
            }
        }
        assert!(
            grow_flat(&mask, &window).is_none(),
            "a sky/background flood must hit the bound and return None"
        );
    }
}
