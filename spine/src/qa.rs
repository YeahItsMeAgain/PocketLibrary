//! Spine-scale QA and the pass / review / fallback decision.

use anyhow::Result;
use image::{imageops::FilterType, GrayImage, RgbImage};

use crate::crop::{SPINE_H, SPINE_W};
use crate::ocr::{Ocr, OcrHit};
use crate::ops;

#[derive(Clone, Debug, serde::Serialize)]
pub struct ImageStats {
    pub luma_std: f32,
    pub luma_p5: f32,
    pub luma_p95: f32,
    pub non_dark_pct: f32,
    pub edge_density: f32,
    pub laplacian_var: f32,
    pub width_px: u32,
    pub height_px: u32,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct SeamMetrics {
    pub seam_ratio: f32,
    pub inside_vs_ring_delta_e: f32,
    pub inside_ring_std_ratio: f32,
    pub boundary_px: usize,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct QaMetrics {
    pub mask_coverage_pct: f32,
    pub crop_mask_coverage_pct: f32,
    /// Share of masked pixels whose 9x9 local luma std is below 3.5: a large
    /// value after inpainting means MI-GAN produced a flat slab, not art.
    pub masked_flat_pct: f32,
    pub art_residual_ocr: Vec<OcrHit>,
    pub crop_residual_ocr: Vec<OcrHit>,
    pub spine_residual_ocr: Vec<OcrHit>,
    pub spine: ImageStats,
    pub palette_corr: f32,
    pub seam: SeamMetrics,
    pub score: f32,
}

/// DBNet text probability measured on the final 52 x 236 strip, at 4x. This is
/// the gate that catches letter fragments a recognition line cannot read.
///
/// Calibration: a clean strip measures 0.00% over 0.18. The RPO fragment strip
/// measured 3.3% with a confident "AY"; textured *non-text* art measures higher
/// (fingerprint 10%, weapon line art 12%) without recogniser hits. The gate is
/// therefore OCR-first, with a high probability-only backstop (15% / 0.10) for
/// a display letter the recogniser misses.
#[derive(Clone, Debug, serde::Serialize)]
pub struct StripText {
    pub mean_prob: f32,
    pub over_18_pct: f32,
    pub max_prob: f32,
    pub ocr: Vec<OcrHit>,
    pub text_like: bool,
}

pub fn strip_text_metrics(
    det: &mut crate::detect::Detector,
    ocr: &mut Ocr,
    spine: &RgbImage,
) -> Result<StripText> {
    let strip = ops::resize_rgb(spine, SPINE_W * 4, SPINE_H * 4, FilterType::Triangle);
    det.limit_side = 960;
    det.limit_type = "max".to_string();
    let pre = det.preprocess(&strip);
    let (prob, _, _) = det.run_map(&pre)?;
    let n = prob.len().max(1) as f32;
    let mean_prob = prob.iter().sum::<f32>() / n;
    let over_18_pct = prob.iter().filter(|p| **p > 0.18).count() as f32 / n * 100.0;
    let max_prob = prob.iter().cloned().fold(0.0f32, f32::max);
    let ocr = ocr
        .texts(&strip, 0.45)?
        .into_iter()
        .filter(|h| {
            let text = h.text.trim();
            if text.is_empty() {
                return false;
            }
            // Match clean(): a single character needs a confident read. A
            // 0.53 "茶" on tree branches is art, not residual type; a real
            // one-character fragment on a display title reads above 0.60.
            if text.chars().count() < 2 {
                h.conf >= 0.60
            } else {
                h.conf >= 0.45
            }
        })
        .collect::<Vec<_>>();
    let text_like = strip_is_text_like(mean_prob, over_18_pct, ocr.is_empty());
    Ok(StripText {
        mean_prob,
        over_18_pct,
        max_prob,
        ocr,
        text_like,
    })
}

/// The final-strip gate: any confident OCR hit is text. A probability-only
/// backstop fires only when both the over-0.18 share and the mean are high, so
/// textured non-text art (fingerprint, line drawing, brick) is not miscalled.
pub fn strip_is_text_like(mean_prob: f32, over_18_pct: f32, ocr_empty: bool) -> bool {
    !ocr_empty || (over_18_pct > 15.0 && mean_prob > 0.10)
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Decision {
    pub verdict: String,
    pub reasons: Vec<String>,
}

pub fn image_stats(img: &RgbImage) -> ImageStats {
    let gray = ops::to_gray(img);
    let (w, h) = gray.dimensions();
    let g: Vec<f32> = gray.as_raw().iter().map(|v| *v as f32).collect();
    let lap = ops::laplacian_abs(gray.as_raw(), w as usize, h as usize);
    let edges = ops::edge_mask(gray.as_raw(), w as usize, h as usize, 100.0);
    let mut sorted = g.clone();
    let p5 = ops::percentile_f32(&mut sorted, 0.05);
    let mut sorted2 = g.clone();
    let p95 = ops::percentile_f32(&mut sorted2, 0.95);
    let non_dark = g.iter().filter(|v| **v > 40.0).count() as f32 / g.len() as f32;
    let edge_density = edges.iter().filter(|v| **v > 0).count() as f32 / edges.len() as f32;
    ImageStats {
        luma_std: ops::std_dev(&g),
        luma_p5: p5,
        luma_p95: p95,
        non_dark_pct: non_dark * 100.0,
        edge_density,
        laplacian_var: {
            let m = ops::mean(&lap);
            lap.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / lap.len() as f32
        },
        width_px: w,
        height_px: h,
    }
}

pub fn palette_corr(crop: &RgbImage, cover: &RgbImage, cover_mask: Option<&GrayImage>) -> f32 {
    let keep = match cover_mask {
        Some(m) if m.as_raw().iter().any(|v| *v > 0) => {
            let mut keep = cover.clone();
            let mut rs = Vec::new();
            let mut gs = Vec::new();
            let mut bs = Vec::new();
            for (x, y, p) in cover.enumerate_pixels() {
                if m.get_pixel(x, y)[0] == 0 {
                    rs.push(p[0] as f32);
                    gs.push(p[1] as f32);
                    bs.push(p[2] as f32);
                }
            }
            let col = [
                ops::median_f32(&mut rs) as u8,
                ops::median_f32(&mut gs) as u8,
                ops::median_f32(&mut bs) as u8,
            ];
            for (x, y, p) in keep.enumerate_pixels_mut() {
                if m.get_pixel(x, y)[0] > 0 {
                    *p = image::Rgb(col);
                }
            }
            keep
        }
        _ => cover.clone(),
    };
    let a = ops::palette_hist(crop);
    let b = ops::palette_hist(&keep);
    ops::hist_correlation(&a, &b)
}

pub fn seam_metrics(source: &RgbImage, art: &RgbImage, mask: &GrayImage) -> SeamMetrics {
    let (w, h) = mask.dimensions();
    let (w, h) = (w as usize, h as usize);
    let m: Vec<u8> = mask
        .as_raw()
        .iter()
        .map(|v| if *v > 0 { 255 } else { 0 })
        .collect();
    if !m.iter().any(|v| *v > 0) {
        return SeamMetrics {
            seam_ratio: 0.0,
            inside_vs_ring_delta_e: 0.0,
            inside_ring_std_ratio: 0.0,
            boundary_px: 0,
        };
    }
    let mut d1 = m.clone();
    ops::dilate_binary(&mut d1, w, h, 1);
    let mut e1 = m.clone();
    ops::erode_binary(&mut e1, w, h, 1);
    let mut d7 = m.clone();
    ops::dilate_binary(&mut d7, w, h, 7);
    let mut boundary_n = 0usize;
    let mut ring_n = 0usize;
    for i in 0..w * h {
        if d1[i] > 0 && e1[i] == 0 {
            boundary_n += 1;
        }
        if d7[i] > 0 && d1[i] == 0 {
            ring_n += 1;
        }
    }
    let g = ops::laplacian_abs(ops::to_gray(art).as_raw(), w, h);
    let mut seam = 0.0f32;
    let mut refv = 0.0f32;
    for i in 0..w * h {
        if d1[i] > 0 && e1[i] == 0 {
            seam += g[i];
        }
        if d7[i] > 0 && d1[i] == 0 {
            refv += g[i];
        }
    }
    let seam = if boundary_n > 0 {
        seam / boundary_n as f32
    } else {
        0.0
    };
    let refv = if ring_n > 0 {
        refv / ring_n as f32
    } else {
        0.0
    };
    let ratio = seam / (refv + 1e-6);

    let src_gray = ops::to_gray(source);
    let art_gray = ops::to_gray(art);
    let mut ring_l = Vec::new();
    let mut ring_a = Vec::new();
    let mut ring_b = Vec::new();
    for i in 0..w * h {
        if d7[i] > 0 && d1[i] == 0 {
            let x = (i % w) as u32;
            let y = (i / w) as u32;
            let p = src_gray.get_pixel(x, y);
            let rgb = source.get_pixel(x, y);
            let lab = ops::rgb_to_lab([rgb[0], rgb[1], rgb[2]]);
            ring_l.push(lab[0]);
            ring_a.push(lab[1]);
            ring_b.push(lab[2]);
            let _ = p;
        }
    }
    let ring_med = [
        ops::median_f32(&mut ring_l.clone()),
        ops::median_f32(&mut ring_a.clone()),
        ops::median_f32(&mut ring_b.clone()),
    ];
    let mut de_sum = 0.0f64;
    let mut de_n = 0usize;
    let mut inside_l = Vec::new();
    for (i, &v) in m.iter().enumerate().take(w * h) {
        if v > 0 {
            let x = (i % w) as u32;
            let y = (i / w) as u32;
            let p = art.get_pixel(x, y);
            let lab = ops::rgb_to_lab([p[0], p[1], p[2]]);
            let d = ((lab[0] - ring_med[0]).powi(2)
                + (lab[1] - ring_med[1]).powi(2)
                + (lab[2] - ring_med[2]).powi(2))
            .sqrt();
            de_sum += d as f64;
            de_n += 1;
            inside_l.push(lab[0]);
        }
    }
    let de = if de_n > 0 {
        (de_sum / de_n as f64) as f32
    } else {
        0.0
    };
    let mut sstd = ops::std_dev(&inside_l);
    let mut rstd = ops::std_dev(&ring_l);
    if ring_l.is_empty() {
        sstd = 0.0;
        rstd = 0.0;
    }
    let std_ratio = sstd / (rstd + 1e-6);
    let _ = (src_gray, art_gray);
    SeamMetrics {
        seam_ratio: ratio,
        inside_vs_ring_delta_e: de,
        inside_ring_std_ratio: std_ratio,
        boundary_px: boundary_n,
    }
}

pub fn qa_report(
    source: &RgbImage,
    art: &RgbImage,
    mask: &GrayImage,
    crop: &RgbImage,
    crop_box: [u32; 4],
    ocr: &mut Ocr,
    skip_art_ocr: bool,
) -> Result<QaMetrics> {
    let (w, h) = mask.dimensions();
    let mut crop_cov_n = 0usize;
    let [cx, cy, cw, ch] = crop_box;
    for y in cy..(cy + ch).min(h) {
        for x in cx..(cx + cw).min(w) {
            if mask.get_pixel(x, y)[0] > 0 {
                crop_cov_n += 1;
            }
        }
    }
    let crop_cov = crop_cov_n as f32 / (cw * ch).max(1) as f32 * 100.0;
    let spine = ops::resize_rgb(crop, SPINE_W, SPINE_H, FilterType::Lanczos3);
    let mut stats = image_stats(&spine);
    stats.width_px = SPINE_W;
    stats.height_px = SPINE_H;

    let art_hits = if skip_art_ocr {
        Vec::new()
    } else {
        clean(ocr.texts(art, 0.5)?)
    };
    let crop_hits = clean(ocr.texts(crop, 0.55)?);
    let spine4 = ops::resize_rgb(&spine, SPINE_W * 4, SPINE_H * 4, FilterType::Triangle);
    let spine_hits = clean(ocr.texts(&spine4, 0.5)?);

    let total = (w * h) as f32;
    let mask_n = mask.as_raw().iter().filter(|v| **v > 0).count() as f32;
    Ok(QaMetrics {
        mask_coverage_pct: mask_n / total * 100.0,
        crop_mask_coverage_pct: crop_cov,
        masked_flat_pct: masked_flat_pct(art, mask),
        art_residual_ocr: art_hits,
        crop_residual_ocr: crop_hits,
        spine_residual_ocr: spine_hits,
        spine: stats,
        palette_corr: palette_corr(crop, source, Some(mask)),
        seam: seam_metrics(source, art, mask),
        score: 0.0,
    })
}

/// Percentage of masked pixels whose local 9x9 luma standard deviation is
/// below 3.5. MI-GAN can leave a flat, plastered block over a large title;
/// that is a quality regression even when it contains no readable text.
fn masked_flat_pct(art: &RgbImage, mask: &GrayImage) -> f32 {
    flat_pct(art, mask, true)
}

/// Share of selected pixels whose 9x9 local luma standard deviation is below
/// 3.5. `want_masked` picks the mask interior; false picks the ground around
/// it. The ground share is the signal for an all-lettering jacket: if the
/// jacket has no art between the letters, that ground is flat.
pub fn flat_pct(img: &RgbImage, mask: &GrayImage, want_masked: bool) -> f32 {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return 0.0;
    }
    let gray = ops::to_gray(img);
    let vals: Vec<f32> = gray.as_raw().iter().map(|v| *v as f32).collect();
    let sq: Vec<f32> = vals.iter().map(|v| v * v).collect();
    let ii = ops::Integral::new(&vals, w as usize, h as usize);
    let ii2 = ops::Integral::new(&sq, w as usize, h as usize);
    let r = 4usize;
    let mut flat = 0usize;
    let mut n = 0usize;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let masked = mask.get_pixel(x as u32, y as u32)[0] > 0;
            if masked != want_masked {
                continue;
            }
            let x0 = x.saturating_sub(r);
            let y0 = y.saturating_sub(r);
            let x1 = (x + r + 1).min(w as usize);
            let y1 = (y + r + 1).min(h as usize);
            let area = ((x1 - x0) * (y1 - y0)).max(1) as f64;
            let mean = ii.sum(x0, y0, x1, y1) / area;
            let var = (ii2.sum(x0, y0, x1, y1) / area - mean * mean).max(0.0);
            if var.sqrt() < 3.5 {
                flat += 1;
            }
            n += 1;
        }
    }
    if n == 0 {
        0.0
    } else {
        flat as f32 / n as f32 * 100.0
    }
}

/// Typographic-jacket gate. A window is treated as an all-lettering jacket
/// when the removal mask covers more than 60% of it *and* the pixels left
/// between the letters are flat (unmasked luma std below 30). The US red Ready
/// Player One measures 70.1% window coverage and 13-15 unmasked luma std; the
/// next-most typographic jacket (UK Ready Player One) is 30.7% coverage, so the
/// gate does not fire there. "Coverage" here is the window, not the whole
/// jacket: the jacket's red ground is 32% of the pixels.
pub const TYPE_MASK_COVERAGE_MIN: f32 = 0.60;
pub const TYPE_UNMASKED_LUMA_STD_MAX: f32 = 30.0;
/// Heavy-type slab branch: the window is not "almost all lettering" (Sapiens
/// 33%, Atomic Habits 42%) but there is no art between the letters either.
/// At this coverage a nearly uniform unmasked luma (std < 15) means the repair
/// can only leave a slab.
pub const SLAB_MASK_COVERAGE_MIN: f32 = 0.25;
pub const SLAB_UNMASKED_LUMA_STD_MAX: f32 = 15.0;

#[derive(Clone, Debug, serde::Serialize)]
pub struct PaperBoard {
    /// Base colour sampled from the jacket's own unmasked ground.
    pub rgb: [u8; 3],
    pub colour: String,
    /// "all-type" (coverage > 0.60) or "slab" (coverage > 0.25 and a flat
    /// unmasked field).
    pub gate: String,
    /// Masked share of the chosen window, 0-1.
    pub window_mask_coverage: f32,
    /// Luma standard deviation of the unmasked pixels in the window.
    pub unmasked_luma_std: f32,
    pub threshold_mask_coverage: f32,
    pub threshold_unmasked_luma_std: f32,
}

/// Detect an all-lettering jacket and build a printed-paper board in its own
/// colour. The repair window is the wrong tool when there is no art behind the
/// words: MI-GAN can only hallucinate a blob. A board with a gentle head-to-tail
/// ramp, low-frequency mottle, a vignette and fine grain reads as printed paper
/// and cannot produce a glyph-shaped artefact.
pub fn paper_board(img: &RgbImage, mask: &GrayImage) -> Option<(PaperBoard, RgbImage)> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let total = (w * h) as f32;
    let masked = mask.as_raw().iter().filter(|v| **v > 0).count() as f32;
    let coverage = masked / total;
    let gray = ops::to_gray(img);
    let unmasked: Vec<f32> = gray
        .as_raw()
        .iter()
        .zip(mask.as_raw())
        .filter(|(_, m)| **m == 0)
        .map(|(v, _)| *v as f32)
        .collect();
    if unmasked.is_empty() {
        return None;
    }
    let luma_std = ops::std_dev(&unmasked);
    let (gate, threshold_coverage, threshold_std) =
        if coverage > TYPE_MASK_COVERAGE_MIN && luma_std < TYPE_UNMASKED_LUMA_STD_MAX {
            (
                "all-type",
                TYPE_MASK_COVERAGE_MIN,
                TYPE_UNMASKED_LUMA_STD_MAX,
            )
        } else if coverage > SLAB_MASK_COVERAGE_MIN && luma_std < SLAB_UNMASKED_LUMA_STD_MAX {
            ("slab", SLAB_MASK_COVERAGE_MIN, SLAB_UNMASKED_LUMA_STD_MAX)
        } else {
            return None;
        };
    let base = median_colour(img, mask);
    let board = render_paper_board(w, h, base);
    Some((
        PaperBoard {
            rgb: base,
            colour: format!("#{:02x}{:02x}{:02x}", base[0], base[1], base[2]),
            gate: gate.to_string(),
            window_mask_coverage: coverage,
            unmasked_luma_std: luma_std,
            threshold_mask_coverage: threshold_coverage,
            threshold_unmasked_luma_std: threshold_std,
        },
        board,
    ))
}

/// Median RGB of the unmasked pixels. If the mask covers everything, the whole
/// image is used.
fn median_colour(img: &RgbImage, mask: &GrayImage) -> [u8; 3] {
    let mut rs: Vec<f32> = Vec::new();
    let mut gs: Vec<f32> = Vec::new();
    let mut bs: Vec<f32> = Vec::new();
    let mut any = false;
    for (x, y, p) in img.enumerate_pixels() {
        if mask.get_pixel(x, y)[0] > 0 {
            continue;
        }
        any = true;
        rs.push(p[0] as f32);
        gs.push(p[1] as f32);
        bs.push(p[2] as f32);
    }
    if !any {
        for p in img.pixels() {
            rs.push(p[0] as f32);
            gs.push(p[1] as f32);
            bs.push(p[2] as f32);
        }
    }
    [
        ops::median_f32(&mut rs) as u8,
        ops::median_f32(&mut gs) as u8,
        ops::median_f32(&mut bs) as u8,
    ]
}

/// Printed-paper board: flat base, 4.5% head-to-tail ramp, low-frequency mottle
/// (paper fibre), 5% vignette and fine grain. Deterministic; no model.
fn render_paper_board(w: u32, h: u32, base: [u8; 3]) -> RgbImage {
    let mut rng: u64 = 0x853c49e6748fea9b;
    let mut rnd = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng >> 33) as f32 / (1u64 << 31) as f32 - 1.0
    };
    let mw = (w / 4).max(2);
    let mh = (h / 6).max(2);
    let mut noise = RgbImage::new(mw, mh);
    for p in noise.pixels_mut() {
        let v = rnd() * 7.0;
        *p = image::Rgb(clamp_rgb([128.0 + v, 128.0 + v, 128.0 + v]));
    }
    let mottle = ops::resize_rgb(&noise, w, h, FilterType::Triangle);
    let mut out = RgbImage::new(w, h);
    for y in 0..h {
        let t = y as f32 / (h - 1).max(1) as f32;
        let lum = 1.045 - 0.09 * t;
        for x in 0..w {
            let m = mottle.get_pixel(x, y)[0] as f32 - 128.0;
            out.put_pixel(
                x,
                y,
                image::Rgb(clamp_rgb([
                    base[0] as f32 * lum + m,
                    base[1] as f32 * lum + m,
                    base[2] as f32 * lum + m,
                ])),
            );
        }
    }
    // 5% vignette, then fine grain.
    for y in 0..h {
        for x in 0..w {
            let nx = x as f32 / (w - 1).max(1) as f32 * 2.0 - 1.0;
            let ny = y as f32 / (h - 1).max(1) as f32 * 2.0 - 1.0;
            let r = (nx * nx + ny * ny).sqrt();
            let f = 1.0 - 0.05 * (r * r * 0.5).min(1.0);
            let p = out.get_pixel(x, y);
            out.put_pixel(
                x,
                y,
                image::Rgb(clamp_rgb([
                    p[0] as f32 * f,
                    p[1] as f32 * f,
                    p[2] as f32 * f,
                ])),
            );
        }
    }
    let mut rng: u64 = 0x243f6a8885a308d3;
    for y in 0..h {
        for x in 0..w {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let g = ((rng >> 33) as f32 / (1u64 << 31) as f32 - 1.0) * 2.6;
            let p = out.get_pixel(x, y);
            out.put_pixel(
                x,
                y,
                image::Rgb(clamp_rgb([
                    p[0] as f32 + g,
                    p[1] as f32 + g,
                    p[2] as f32 + g,
                ])),
            );
        }
    }
    out
}

fn clamp_rgb(c: [f32; 3]) -> [u8; 3] {
    [
        c[0].clamp(0.0, 255.0) as u8,
        c[1].clamp(0.0, 255.0) as u8,
        c[2].clamp(0.0, 255.0) as u8,
    ]
}

fn clean(hits: Vec<OcrHit>) -> Vec<OcrHit> {
    let mut out: Vec<OcrHit> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for h in hits {
        let t = h.text.trim().to_string();
        // A single confident character is a real fragment on a display title
        // ("K" from KING, "M" from PILGRIM). The old >=2 filter hid exactly
        // the failure this pipeline is meant to catch.
        if t.chars().count() < 2 && h.conf < 0.60 {
            continue;
        }
        let k = t.to_lowercase();
        if seen.contains(&k) {
            continue;
        }
        seen.insert(k);
        out.push(OcrHit { text: t, ..h });
    }
    out
}

pub fn decide(route: &str, m: &QaMetrics) -> Decision {
    let mut reasons: Vec<String> = Vec::new();
    if route == "crop" {
        if !m.crop_residual_ocr.is_empty() || !m.spine_residual_ocr.is_empty() {
            return Decision {
                verdict: "fallback".into(),
                reasons: vec!["residual text in the text-free crop".into()],
            };
        }
        if m.spine.luma_std < 10.0 || m.spine.edge_density < 0.006 {
            return Decision {
                verdict: "fallback".into(),
                reasons: vec!["crop is too flat or has too little structure".into()],
            };
        }
        if m.spine.luma_std < 16.0 || m.spine.edge_density < 0.012 {
            return Decision {
                verdict: "review".into(),
                reasons: vec!["crop survives but structure is marginal".into()],
            };
        }
        return Decision {
            verdict: "pass".into(),
            reasons: vec!["zero mask coverage, no residual OCR, structure at spine scale".into()],
        };
    }

    if !m.spine_residual_ocr.is_empty() {
        reasons.push("residual text is readable in the 52x236 spine".into());
    }
    if m.masked_flat_pct > 70.0 && m.mask_coverage_pct > 5.0 && m.crop_mask_coverage_pct > 15.0 {
        reasons.push(format!(
            "inpainted title area is {:.0}% flat (possible plastered block)",
            m.masked_flat_pct
        ));
    }
    if m.mask_coverage_pct > 55.0 {
        reasons.push("more than 55% of the cover was reconstructed".into());
    } else if m.mask_coverage_pct > 40.0 {
        reasons.push("40-55% of the cover was reconstructed".into());
    }
    if m.seam.seam_ratio > 3.0 {
        reasons.push("seam gradient is >3x the local reference".into());
    }
    if m.seam.inside_vs_ring_delta_e > 55.0 {
        reasons.push("inpainted region differs strongly from its ring".into());
    }
    if m.spine.luma_std < 10.0 || m.spine.edge_density < 0.006 {
        reasons.push("spine has too little structure".into());
    } else if m.spine.luma_std < 16.0 {
        reasons.push("spine structure is marginal".into());
    }

    // A large reconstructed area is a quality flag, not a failed
    // reconstruction: the residual-OCR guard above already rejects readable
    // text, and seam/palette outliers stay visible as review reasons. Only
    // readable text in the 52x236 spine or a spine with no usable structure
    // (edge density/luma below the floor) makes the route genuinely fail.
    let fallback = reasons
        .iter()
        .any(|r| r.contains("residual text") || r.contains("too little structure"));
    if fallback {
        Decision {
            verdict: "fallback".into(),
            reasons,
        }
    } else if !reasons.is_empty() {
        Decision {
            verdict: "review".into(),
            reasons,
        }
    } else {
        Decision {
            verdict: "pass".into(),
            reasons: vec!["no residual OCR, controlled mask, adequate spine structure".into()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics(coverage: f32, spine_ocr: bool, luma_std: f32, edge_density: f32) -> QaMetrics {
        QaMetrics {
            mask_coverage_pct: coverage,
            crop_mask_coverage_pct: coverage,
            masked_flat_pct: 0.0,
            art_residual_ocr: Vec::new(),
            crop_residual_ocr: Vec::new(),
            spine_residual_ocr: if spine_ocr {
                vec![OcrHit {
                    text: "FEENEY".into(),
                    conf: 0.91,
                    box_: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                }]
            } else {
                Vec::new()
            },
            spine: ImageStats {
                luma_std,
                luma_p5: 10.0,
                luma_p95: 220.0,
                non_dark_pct: 90.0,
                edge_density,
                laplacian_var: 500.0,
                width_px: 52,
                height_px: 236,
            },
            palette_corr: 0.93,
            seam: SeamMetrics {
                seam_ratio: 1.2,
                inside_vs_ring_delta_e: 8.0,
                inside_ring_std_ratio: 0.9,
                boundary_px: 300,
            },
            score: 0.0,
        }
    }

    #[test]
    fn a_large_reconstruction_with_a_clean_spine_is_review_not_fallback() {
        // Mi-GAN rebuilt most of the cover, but there is no readable text and
        // the spine still has structure. That is a quality flag for review,
        // not a failed reconstruction.
        let decision = decide("inpaint", &metrics(62.0, false, 40.0, 0.05));
        assert_eq!(decision.verdict, "review", "{:?}", decision.reasons);
        assert!(
            decision
                .reasons
                .iter()
                .any(|reason| reason.contains("more than 55%")),
            "the large mask stays visible as a review reason: {:?}",
            decision.reasons
        );
    }

    #[test]
    fn readable_residual_text_is_still_a_fallback() {
        let decision = decide("inpaint", &metrics(62.0, true, 40.0, 0.05));
        assert_eq!(decision.verdict, "fallback", "{:?}", decision.reasons);
        assert!(
            decision
                .reasons
                .iter()
                .any(|reason| reason.contains("residual text")),
            "{:?}",
            decision.reasons
        );
    }

    #[test]
    fn a_structureless_spine_is_still_a_fallback() {
        let decision = decide("inpaint", &metrics(44.0, false, 6.0, 0.002));
        assert_eq!(decision.verdict, "fallback", "{:?}", decision.reasons);
        assert!(
            decision
                .reasons
                .iter()
                .any(|reason| reason.contains("too little structure")),
            "{:?}",
            decision.reasons
        );
    }

    #[test]
    fn a_single_confident_character_is_residual_text() {
        // The old clean() dropped every one-character hit, which is exactly
        // how a 52 px slice through a display glyph ("K" from KING, "M" from
        // PILGRIM) passed the gate.
        let hit = |text: &str, conf: f32| OcrHit {
            text: text.into(),
            conf,
            box_: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        };
        assert_eq!(clean(vec![hit("K", 0.79)]).len(), 1);
        assert_eq!(clean(vec![hit("K", 0.50)]).len(), 0);
    }

    #[test]
    fn the_strip_probability_backstop_needs_fraction_and_mean() {
        // Textured art scores a high probability fraction with a lower mean;
        // a display letter scores both. The gate must not call the art text.
        assert!(!strip_is_text_like(0.04, 20.0, true));
        assert!(!strip_is_text_like(0.12, 10.0, true));
        assert!(strip_is_text_like(0.12, 20.0, true));
        assert!(strip_is_text_like(0.0, 0.0, false));
    }

    fn all_type_fixture(ground_noisy: bool, lettering_width: u32) -> (RgbImage, GrayImage) {
        let (w, h) = (200u32, 300u32);
        let mut img = RgbImage::from_pixel(w, h, image::Rgb([190, 30, 40]));
        let mut mask = GrayImage::new(w, h);
        // A lettering block; the remaining strip is the ground the rule samples.
        for y in 0..h {
            for x in 0..lettering_width {
                img.put_pixel(x, y, image::Rgb([230, 205, 80]));
                mask.put_pixel(x, y, image::Luma([255]));
            }
        }
        if ground_noisy {
            for (x, y, p) in img.enumerate_pixels_mut() {
                if mask.get_pixel(x, y)[0] == 0 {
                    let mut h = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
                        ^ (y as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    h ^= h >> 33;
                    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
                    h ^= h >> 29;
                    *p = image::Rgb([
                        (h & 255) as u8,
                        ((h >> 8) & 255) as u8,
                        ((h >> 16) & 255) as u8,
                    ]);
                }
            }
        }
        (img, mask)
    }

    #[test]
    fn an_all_lettering_jacket_gets_a_paper_board_in_its_colour() {
        let (img, mask) = all_type_fixture(false, 140);
        let (board, rendered) = paper_board(&img, &mask).expect("all-type jacket");
        assert_eq!(board.rgb, [190, 30, 40]);
        assert_eq!(board.colour, "#be1e28");
        assert_eq!(board.gate, "all-type");
        assert!(board.window_mask_coverage > TYPE_MASK_COVERAGE_MIN);
        assert!(board.unmasked_luma_std < TYPE_UNMASKED_LUMA_STD_MAX);
        assert_eq!(rendered.dimensions(), img.dimensions());
        // The board is textured, not a flat slab: it must have some local
        // variation from the ramp, mottle, vignette and grain.
        let stats = image_stats(&rendered);
        assert!(stats.luma_std > 1.0, "board luma std {}", stats.luma_std);
    }

    #[test]
    fn a_textured_ground_is_not_an_all_type_jacket() {
        let (img, mask) = all_type_fixture(true, 140);
        assert!(paper_board(&img, &mask).is_none());
    }

    #[test]
    fn a_small_title_is_not_an_all_type_jacket() {
        let (img, mask) = all_type_fixture(false, 40);
        assert!(paper_board(&img, &mask).is_none());
    }

    #[test]
    fn a_heavy_type_slab_gets_the_slab_branch() {
        // 35% lettering, flat cream field: too little for the all-type branch,
        // but there is no art to keep, so the board is still the honest output.
        let (img, mask) = all_type_fixture(false, 70);
        let (board, rendered) = paper_board(&img, &mask).expect("slab jacket");
        assert_eq!(board.gate, "slab");
        assert!(board.window_mask_coverage > SLAB_MASK_COVERAGE_MIN);
        assert!(board.unmasked_luma_std < SLAB_UNMASKED_LUMA_STD_MAX);
        assert_eq!(rendered.dimensions(), img.dimensions());
    }
}
