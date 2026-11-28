//! Production wrapper around the v8 pipeline: one engine, one book at a time,
//! seven files per book.
//!
//! The crop route is behaviourally identical to the proven v8 prototype. The
//! inpaint route removes text only inside the spine-aspect window the shelf
//! will paint, using MI-GAN when `Models::migan` is present and the flat-ring
//! fill when it is not. An all-lettering jacket becomes a clean flat ground
//! sampled from its own dominant colour instead of a hallucinated blob. Cloth
//! is reserved for unreadable or broken input, never a QA retry outcome.

use anyhow::{Context, Result};
use image::{imageops::FilterType, GrayImage, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::crop::{self, SPINE_H, SPINE_W};
use crate::detect::Detector;
use crate::fallback;
use crate::fill;
use crate::mask;
use crate::migan::Migan;
use crate::ocr::Ocr;
use crate::ops;
use crate::qa;

/// Working side used by the v8 app: det limit 960, work side 720.
pub const MAX_SIDE: u32 = 720;
pub const DET_LIMIT: u32 = 960;

/// Paths to the required models, plus the optional MI-GAN inpaint model.
pub struct Models {
    pub det: PathBuf,
    pub rec: PathBuf,
    pub keys: PathBuf,
    pub migan: Option<PathBuf>,
}

/// The three inputs the rest of the app knows about a book.
pub struct BookInput {
    pub cover: PathBuf,
    pub title: String,
    pub author: String,
    pub pages: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    Crop,
    Inpaint,
    Fallback,
}

impl Route {
    /// The v8 `run.json` / `qa.json` spelling. The JSON schema is unchanged on
    /// disk; only the public report uses the short contract spelling.
    pub fn as_v8(self) -> &'static str {
        match self {
            Route::Crop => "text-free crop",
            Route::Inpaint => "inpaint",
            Route::Fallback => "fallback",
        }
    }

    pub fn from_v8(s: &str) -> Self {
        match s {
            "text-free crop" => Route::Crop,
            "inpaint" => Route::Inpaint,
            _ => Route::Fallback,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Review,
    Fallback,
}

impl Verdict {
    pub fn from_v8(s: &str) -> Self {
        match s {
            "pass" => Verdict::Pass,
            "review" => Verdict::Review,
            _ => Verdict::Fallback,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Pass => "pass",
            Verdict::Review => "review",
            Verdict::Fallback => "fallback",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Timings {
    pub detection: f64,
    pub mask_total: f64,
    /// Chroma-ring pre-ranker scoring time for the 24 repair candidates.
    pub pre_rank: f64,
    pub inpaint_flat: f64,
    pub inpaint_migan: f64,
    pub crop_search: f64,
    pub qa: f64,
    pub total: f64,
}

/// Coarse, honest pipeline stages reported to the queue. The engine never
/// reports fake per-pixel progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Cover decode, text detection and mask construction.
    Art,
    /// MI-GAN or flat-ring text removal.
    Text,
    /// Crop search and residual-text QA.
    Check,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpineReport {
    pub route: Route,
    pub verdict: Verdict,
    pub mask_pct: f32,
    pub timings: Timings,
    /// The v8 `run.json` payload (includes `final.crop_box_work`).
    pub run: serde_json::Value,
    /// The v8 `qa.json` payload.
    pub qa: serde_json::Value,
}

pub struct Engine {
    models: Models,
    inner: Mutex<Inner>,
}

struct Inner {
    det: Detector,
    ocr: Ocr,
    migan: Option<Migan>,
}

impl Engine {
    /// Validate every model path, then load the detector, recogniser and (when
    /// configured) MI-GAN into one process-local engine.
    pub fn new(models: Models) -> Result<Self> {
        require_file(&models.det, "detector")?;
        require_file(&models.rec, "recogniser")?;
        require_file(&models.keys, "recognition dictionary")?;
        if let Some(m) = &models.migan {
            require_file(m, "MI-GAN")?;
        }

        let det_path = path_str(&models.det)?;
        let rec_path = path_str(&models.rec)?;
        let keys_path = path_str(&models.keys)?;
        let det = Detector::new(det_path, DET_LIMIT, "min")?;
        let ocr = Ocr::new(det_path, rec_path, keys_path)?;
        let migan = match &models.migan {
            Some(p) => Some(Migan::new(p)?),
            None => None,
        };

        Ok(Self {
            models,
            inner: Mutex::new(Inner { det, ocr, migan }),
        })
    }

    /// Run the pipeline and write the seven contract files into `out_dir`.
    pub fn generate(&self, input: &BookInput, out_dir: &Path) -> Result<SpineReport> {
        self.generate_with_progress(input, out_dir, &mut |_| {})
    }

    /// Run the pipeline, calling `progress` as each real stage begins. The
    /// callback is synchronous and runs on the generating thread.
    pub fn generate_with_progress(
        &self,
        input: &BookInput,
        out_dir: &Path,
        progress: &mut dyn FnMut(Stage),
    ) -> Result<SpineReport> {
        if !input.cover.is_file() {
            anyhow::bail!(
                "cover not found: {} (no spine job was started)",
                input.cover.display()
            );
        }
        std::fs::create_dir_all(out_dir)
            .with_context(|| format!("create output directory {}", out_dir.display()))?;
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| anyhow::anyhow!("spine engine lock poisoned"))?;
        inner.run(input, out_dir, progress)
    }

    pub fn models(&self) -> &Models {
        &self.models
    }
}

impl Inner {
    fn run(
        &mut self,
        input: &BookInput,
        out_dir: &Path,
        progress: &mut dyn FnMut(Stage),
    ) -> Result<SpineReport> {
        let t_all = Instant::now();
        let src = image::open(&input.cover)
            .with_context(|| format!("open cover {}", input.cover.display()))?
            .to_rgb8();
        let (src_w, src_h) = src.dimensions();

        // --- detection + mask ------------------------------------------------
        progress(Stage::Art);
        let t0 = Instant::now();
        let mask_res = mask::build_mask_multiscale(&mut self.det, &src)?;
        let mask_full = mask_res.mask;
        let boxes = mask_res.boxes;
        let mask_scales = mask_res.scales;
        let det_s = mask_res.secs;
        let mask_s = t0.elapsed().as_secs_f64();

        let det_text = self.ocr.texts(&src, 0.5)?;

        let (src_work, work_mask, (ww, wh), scale) =
            fill::prepare_work(&src, &mask_full, MAX_SIDE)?;

        // --- fast path: a text-free crop on the untouched cover --------------
        let t0 = Instant::now();
        let (crop_opt, crop_checks) =
            crop::pick_text_free_crop(&src_work, &work_mask, &mut self.ocr, 6)?;
        let crop_s = t0.elapsed().as_secs_f64();

        let qa_start = Instant::now();
        let crop_img = crop_opt.as_ref().map(|c| crop::crop_box(&src_work, c.box_));
        let crop_metrics = match &crop_img {
            Some(ci) => {
                let mut m = qa::qa_report(
                    &src_work,
                    &src_work,
                    &work_mask,
                    ci,
                    crop_opt.as_ref().unwrap().box_,
                    &mut self.ocr,
                    true,
                )?;
                m.score = crop_opt.as_ref().unwrap().score;
                Some(m)
            }
            None => None,
        };
        let crop_dec = match &crop_metrics {
            Some(m) => qa::decide("crop", m),
            None => qa::Decision {
                verdict: "fallback".into(),
                reasons: vec!["no zero-coverage crop candidate".into()],
            },
        };
        let crop_strip = crop_img
            .as_ref()
            .map(|ci| ops::resize_rgb(ci, SPINE_W, SPINE_H, FilterType::Lanczos3));
        let crop_strip_text = match &crop_strip {
            Some(s) => Some(qa::strip_text_metrics(&mut self.det, &mut self.ocr, s)?),
            None => None,
        };
        let crop_ok = crop_opt.is_some()
            && crop_dec.verdict != "fallback"
            && crop_strip_text
                .as_ref()
                .map(|t| !t.text_like)
                .unwrap_or(false);

        // --- repaired crop: remove text only where the spine will show it ----
        // Full-cover MI-GAN over a 60% display-title mask hallucinates the
        // jacket (it invents a figure where the crane was). The shelf only
        // paints 52 x 236, so the honest repair is the chosen window: keep the
        // cover art everywhere else, and inpaint the glyphs inside the strip
        // with the strip's own neighbouring texture as context.
        let mut art = src_work.clone();
        let chosen_mask = mask_full.clone();
        let cover_mask_pct = pct(chosen_mask.as_raw());
        let mut flat_s = 0.0f64;
        let mut migan_s = 0.0f64;
        let mut rank_s = 0.0f64;
        let mut migan_available = false;
        let mut art_metrics_opt: Option<qa::QaMetrics> = None;
        let mut art_dec_opt: Option<qa::Decision> = None;
        let mut repaired_opt: Option<RepairedCrop> = None;

        if !crop_ok {
            progress(Stage::Text);
            // Coloured-outline type the luminance detector missed (the US
            // Ready Player One paperback's hollow orange "ONE"). This pass is
            // used for the repair window only: it never enters the cover mask
            // or the window ranking, so window choice and the accepted control
            // jackets are unchanged.
            let chroma_mask = mask::chroma_mask(&src_work, &mut self.det)?;
            let all: Vec<crop::CropCand> = crop::find_crops(&src_work, Some(&work_mask), 0.55);
            let mut candidates: Vec<crop::CropCand> = all
                .iter()
                .filter(|c| c.coverage <= 0.65)
                .take(RANK_CANDIDATES)
                .cloned()
                .collect();
            if candidates.is_empty() {
                // Fully typographic jacket (e.g. the US red Ready Player One):
                // every window is mostly letters. Try the best window; the
                // typographic gate below will turn it into a paper board if
                // there is no art behind the words.
                candidates = all.into_iter().take(1).collect();
            }
            let rank = rank_windows(&src_work, &work_mask, &mut candidates);
            rank_s = rank.as_ref().map(|r| r.seconds).unwrap_or(0.0);
            let shortlist: Vec<crop::CropCand> = candidates.into_iter().take(2).collect();
            let mut best: Option<RepairedCrop> = None;
            let mut best_score = f32::MAX;
            for cand in shortlist {
                let raw = crop::crop_box(&src_work, cand.box_);
                let local_mask = crop_gray(&work_mask, cand.box_);
                // The gate and the board use the same mask the repair uses:
                // the local detection widened by 6 px, so antialiased glyph
                // edges do not count as "art between the letters".
                let board_mask = mask::strengthen(&local_mask, RANK_BODY_DILATE);
                // All-lettering jacket: the window has no art to preserve, so
                // MI-GAN would only invent a blob. Build a printed-paper board
                // in the jacket's own colour instead.
                if let Some((board, cleaned)) = qa::paper_board(&raw, &board_mask) {
                    let strip = ops::resize_rgb(&cleaned, SPINE_W, SPINE_H, FilterType::Lanczos3);
                    let strip_text = qa::strip_text_metrics(&mut self.det, &mut self.ocr, &strip)?;
                    best = Some(RepairedCrop {
                        cand,
                        cleaned,
                        strip,
                        strip_text,
                        attempts: 0,
                        flat_s: 0.0,
                        migan_s: 0.0,
                        flat_pct: 0.0,
                        migan_available: false,
                        ground: Some(board),
                        rank: rank.clone(),
                        grew_flat: false,
                        flat_failed: false,
                        chroma_pct: 0.0,
                        chroma_border: false,
                        grow_pct: 0.0,
                    });
                    break;
                }
                let mut rep = if cand.coverage < 0.02 {
                    // Less than 2% of the window touches the text mask: the
                    // strip is already art, and running MI-GAN over it would
                    // only blur the window for a handful of pixels.
                    let cleaned = raw;
                    let strip = ops::resize_rgb(&cleaned, SPINE_W, SPINE_H, FilterType::Lanczos3);
                    let strip_text = qa::strip_text_metrics(&mut self.det, &mut self.ocr, &strip)?;
                    RepairedCrop {
                        cand,
                        cleaned,
                        strip,
                        strip_text,
                        attempts: 0,
                        flat_s: 0.0,
                        migan_s: 0.0,
                        flat_pct: 0.0,
                        migan_available: false,
                        ground: None,
                        rank: rank.clone(),
                        grew_flat: false,
                        flat_failed: false,
                        chroma_pct: 0.0,
                        chroma_border: false,
                        grow_pct: 0.0,
                    }
                } else {
                    repair_crop(
                        &src_work,
                        &work_mask,
                        &chroma_mask,
                        cand,
                        &mut self.det,
                        &mut self.ocr,
                        self.migan.as_mut(),
                    )?
                };
                rep.rank = rank.clone();
                flat_s += rep.flat_s;
                migan_s += rep.migan_s;
                migan_available = rep.migan_available;
                let stats = qa::image_stats(&rep.strip);
                let usable = stats.luma_std >= 10.0 && stats.edge_density >= 0.006;
                let score = if rep.strip_text.text_like { 100.0 } else { 0.0 }
                    + rep.strip_text.over_18_pct
                    + rep.strip_text.mean_prob * 100.0
                    + rep.cand.coverage * 10.0;
                let clean = !rep.strip_text.text_like && usable;
                if clean || score < best_score {
                    best_score = score;
                    best = Some(rep);
                }
                if clean {
                    break;
                }
            }
            let Some(rep) = best else {
                anyhow::bail!("no spine-aspect crop candidate for the cleaned art");
            };
            art = src_work.clone();
            image::imageops::replace(
                &mut art,
                &rep.cleaned,
                rep.cand.box_[0] as i64,
                rep.cand.box_[1] as i64,
            );

            let [cx, cy, cw, ch] = rep.cand.box_;
            let raw_crop = crop::crop_box(&src_work, rep.cand.box_);
            let crop_mask = crop_gray(&work_mask, [cx, cy, cw, ch]);
            let mut m = qa::qa_report(
                &raw_crop,
                &rep.cleaned,
                &crop_mask,
                &rep.cleaned,
                [0, 0, cw, ch],
                &mut self.ocr,
                false,
            )?;
            // Keep the full-cover coverage for the queue's reconstruction
            // diagnostic; the crop-local value is what the seam/flat metrics
            // were measured against.
            m.mask_coverage_pct = cover_mask_pct;
            m.crop_mask_coverage_pct = rep.cand.coverage * 100.0;
            m.score = rep.cand.score;
            let mut dec = match &rep.ground {
                Some(ground) => qa::Decision {
                    verdict: "review".into(),
                    reasons: vec![format!(
                        "typographic jacket ({:.1}% of the window masked, unmasked luma std {:.1}); the spine is a clean {} printed-paper board in the jacket's own colour, not a reconstruction",
                        ground.window_mask_coverage * 100.0, ground.unmasked_luma_std, ground.colour
                    )],
                },
                None => qa::decide("inpaint", &m),
            };
            let usable_art = m.spine.luma_std >= 10.0 && m.spine.edge_density >= 0.006;
            if dec.verdict == "fallback" && usable_art {
                // The cleaned window kept its art; the cloth face stays
                // reserved for unreadable or broken input.
                dec.verdict = "review".into();
                dec.reasons.push(
                    "cleaned window kept after bounded mask retries (no cloth fallback)".into(),
                );
            }
            if rep.attempts > 1 {
                dec.reasons.push(format!(
                    "text mask retried across {} attempts",
                    rep.attempts
                ));
            }
            escalate_pale_fill(&mut dec, rep.grew_flat, rep.flat_failed);
            if rep.strip_text.text_like && usable_art && rep.ground.is_none() {
                // The bounded retries did not completely clear the strip. Keep
                // the cleaned art, but do not claim it passed.
                dec.verdict = "review".into();
                dec.reasons.push(format!(
                    "final strip still measures text-like ({:.2}% above 0.18, mean {:.3})",
                    rep.strip_text.over_18_pct, rep.strip_text.mean_prob
                ));
            }
            art_metrics_opt = Some(m);
            art_dec_opt = Some(dec);
            repaired_opt = Some(rep);
        }
        let qa_s = qa_start.elapsed().as_secs_f64();

        progress(Stage::Check);
        let chosen = if crop_ok {
            Chosen {
                route: "text-free crop",
                metrics: crop_metrics.clone().unwrap(),
                dec: crop_dec.clone(),
                crop: crop_img.clone().unwrap(),
                box_: crop_opt.as_ref().unwrap().box_,
                strip_text: crop_strip_text.clone(),
                attempts: 0,
                flat_pct: 0.0,
                visual: None,
                ground: None,
                rank: None,
                chroma_pct: 0.0,
                chroma_border: false,
                grow_pct: 0.0,
            }
        } else {
            let rep = repaired_opt
                .take()
                .ok_or_else(|| anyhow::anyhow!("repaired path must produce a crop"))?;
            let metrics = art_metrics_opt
                .take()
                .ok_or_else(|| anyhow::anyhow!("inpaint path must produce art metrics"))?;
            let dec = art_dec_opt
                .take()
                .ok_or_else(|| anyhow::anyhow!("inpaint path must decide"))?;
            let box_ = rep.cand.box_;
            let visual = rep.cand.clone();
            let attempts = rep.attempts;
            let flat_pct = rep.flat_pct;
            let ground = rep.ground;
            Chosen {
                route: "inpaint",
                metrics,
                dec,
                crop: rep.cleaned,
                box_,
                strip_text: Some(rep.strip_text),
                attempts,
                flat_pct,
                visual: Some(visual),
                ground,
                rank: rep.rank,
                chroma_pct: rep.chroma_pct,
                chroma_border: rep.chroma_border,
                grow_pct: rep.grow_pct,
            }
        };

        let flat_pct_report = chosen.flat_pct;
        let visual_opt = chosen.visual.clone();

        let route = Route::from_v8(chosen.route);
        let verdict = Verdict::from_v8(&chosen.dec.verdict);

        let spine = ops::resize_rgb(&chosen.crop, SPINE_W, SPINE_H, FilterType::Lanczos3);
        let spine2 = ops::resize_rgb(&spine, SPINE_W * 2, SPINE_H * 2, FilterType::Nearest);
        let fallback = fallback::fallback_spine(&input.title, &input.author);

        // --- exactly the seven contract files --------------------------------
        save_jpg(&out_dir.join("source.jpg"), &src, 92)?;
        save_jpg(&out_dir.join("art.jpg"), &art, 92)?;
        save_jpg(&out_dir.join("spine-2x.jpg"), &spine2, 92)?;
        save_jpg(&out_dir.join("fallback-spine.jpg"), &fallback, 92)?;
        save_png(&out_dir.join("mask.png"), &chosen_mask)?;

        let total_s = t_all.elapsed().as_secs_f64();
        let timings = Timings {
            detection: round2(det_s),
            mask_total: round2(mask_s),
            pre_rank: round2(rank_s),
            inpaint_flat: round2(flat_s),
            inpaint_migan: round2(migan_s),
            crop_search: round2(crop_s),
            qa: round2(qa_s),
            total: round2(total_s),
        };

        let text_remover = if chosen.ground.is_some() {
            "printed-paper board in the jacket's own colour (typographic sleeve; no inpaint)"
        } else if migan_available {
            "MI-GAN migan_pipeline_v2.onnx + flat-ring fill"
        } else if self.migan.is_some() {
            // The crop route passed, so MI-GAN was never needed.
            "MI-GAN ready (crop route; no fill needed)"
        } else {
            "flat-ring fill + local substitute (MI-GAN not configured)"
        };
        let strip_kind = if chosen.ground.is_some() {
            "paper-board"
        } else if chosen.route == "text-free crop" {
            "text-free-crop"
        } else {
            "repaired-window"
        };

        let report = json!({
            "slug": slugify(&input.title),
            "engine": "rust/ort/pocketlibrary-spine",
            "book": {
                "title": input.title,
                "author": input.author,
                "pages": input.pages,
                "cover": input.cover.display().to_string(),
            },
            "generated_epoch": SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),
            "route": chosen.route,
            "verdict": chosen.dec.verdict,
            "decision_reasons": chosen.dec.reasons,
            "manual_intervention": 0,
            "model": {
                "text_detector": "PP-OCRv3 DBNet (det.onnx, ONNX Runtime)",
                "text_remover": text_remover,
                "ocr_qa": "PP-OCRv3 recogniser (rec.onnx)",
                "crop_search": "integral-image spine-aspect scan + residual OCR",
            },
            "runtime_s": {
                "detection": timings.detection,
                "mask_total": timings.mask_total,
                "pre_rank": timings.pre_rank,
                "inpaint_flat": timings.inpaint_flat,
                "inpaint_migan": timings.inpaint_migan,
                // Retained for v8-app schema compatibility; MI-GAN replaces LaMa.
                "inpaint_lama": 0.0,
                "crop_search": timings.crop_search,
                "qa": timings.qa,
                "total": timings.total,
            },
            "source": { "width": src_w, "height": src_h },
            "working": { "width": ww, "height": wh, "scale": round2(scale) },
            "mask": {
                "coverage_pct": round2(pct(chosen_mask.as_raw())),
                "components": count_components(&chosen_mask),
                "detection_boxes": boxes.len(),
                "detection_scales": mask_scales,
                "flat_fill_pct": round2(flat_pct_report),
            },
            "detected_text": det_text,
            "crop_options": {
                "text_free": crop_opt,
                "text_free_ocr_checks": crop_checks,
                "inpaint_visual": visual_opt,
            },
            "qa": {
                "chosen": chosen.metrics,
                "text_free": crop_metrics,
                "inpaint": art_metrics_opt,
            },
            "final": {
                "route": chosen.route,
                "verdict": chosen.dec.verdict,
                "spine": "spine-2x.jpg",
                "spine_2x": "spine-2x.jpg",
                "fallback_spine": "fallback-spine.jpg",
                "crop_box_work": chosen.box_,
                "mask_coverage_in_crop_pct": chosen.metrics.crop_mask_coverage_pct,
                "strip": strip_kind,
                "attempts": chosen.attempts,
                "strip_text": chosen.strip_text,
                "paper_board": chosen.ground,
                "window_rank": chosen.rank,
                "chroma_window_pct": chosen.chroma_pct,
                "chroma_touches_border": chosen.chroma_border,
                "grow_flat_pct": chosen.grow_pct,
            },
        });
        let qa = json!({
            "qa": report["qa"],
            "decision": {
                "route": chosen.route,
                "verdict": chosen.dec.verdict,
                "reasons": chosen.dec.reasons,
            },
            "final": report["final"],
        });
        std::fs::write(
            out_dir.join("run.json"),
            serde_json::to_string_pretty(&report)?,
        )?;
        std::fs::write(out_dir.join("qa.json"), serde_json::to_string_pretty(&qa)?)?;

        Ok(SpineReport {
            route,
            verdict,
            mask_pct: chosen.metrics.mask_coverage_pct,
            timings,
            run: report,
            qa,
        })
    }
}

/// Decisive-spread constants for the chroma-ring pre-ranker.
const RANK_CANDIDATES: usize = 24;
/// The original spread gate. It only says the candidate set has a low-chroma
/// outlier; it is not enough to justify a switch.
const RANK_TRIGGER_SPREAD: f32 = 1.5;
/// The winner must beat the incumbent by this much, not merely rank first.
/// RPO UK's margin is 2.41; the 1.5 spread gate alone was too weak on the
/// popular corpus.
const RANK_MARGIN_MIN: f32 = 2.0;
/// The winner's ring must be genuinely low-chroma: the clean RPO windows
/// measure 4.34-4.77, the blob windows 6.76-7.20. A lower-but-still-high
/// winner is not the clean class.
const RANK_GOOD_RING_MAX: f32 = 5.0;
/// A wild spread means the minimum is an outlier, not a representative clean
/// window (Project Hail Mary 15.65, To Kill a Mockingbird 17.89).
const RANK_SPREAD_MAX: f32 = 5.0;
/// The incumbent must be a typical or high-chroma window, not already in the
/// low tail. Project Hail Mary's incumbent (7.08) is already far below its
/// median (18.68), so a lower min is not evidence of a better window.
const RANK_INCUMBENT_MEDIAN_FRAC: f32 = 0.9;
const RANK_RING_RADIUS: usize = 5;
const RANK_BODY_DILATE: usize = 6;

/// Pre-ranker record for one repaired-window decision.
#[derive(Clone, Debug, serde::Serialize)]
struct WindowRank {
    /// Chroma std of the winning window's 5 px ring (the minimum when fired).
    pub ring_chroma_std: f32,
    pub ring_median: f32,
    pub ring_min: f32,
    /// Ring score of the crop-score pick (the incumbent).
    pub incumbent_ring: f32,
    /// How much better the winner's ring score is than the incumbent's.
    pub margin: f32,
    pub ring_spread: f32,
    /// The original spread gate fired.
    pub triggered: bool,
    /// The stricter acceptance rule actually re-ranked the window.
    pub re_ranked: bool,
    /// Crop-score order index of the window actually chosen.
    pub selected_index: usize,
    pub candidates: usize,
    pub seconds: f64,
}

/// The route, metrics and strip chosen for the seven-file contract.
struct Chosen {
    route: &'static str,
    metrics: qa::QaMetrics,
    dec: qa::Decision,
    crop: RgbImage,
    box_: [u32; 4],
    strip_text: Option<qa::StripText>,
    attempts: usize,
    flat_pct: f32,
    visual: Option<crop::CropCand>,
    ground: Option<qa::PaperBoard>,
    rank: Option<WindowRank>,
    chroma_pct: f32,
    chroma_border: bool,
    grow_pct: f32,
}

/// A crop whose own window has been repaired, plus the final strip metrics.
struct RepairedCrop {
    cand: crop::CropCand,
    cleaned: RgbImage,
    strip: RgbImage,
    strip_text: qa::StripText,
    attempts: usize,
    flat_s: f64,
    migan_s: f64,
    flat_pct: f32,
    migan_available: bool,
    /// Set when the strip is a printed-paper board rather than repaired art.
    ground: Option<qa::PaperBoard>,
    rank: Option<WindowRank>,
    /// The pale-fill retry grew the window mask.
    grew_flat: bool,
    /// The pale-fill flood exceeded its bound, so the retry could not run.
    flat_failed: bool,
    /// Cr-pass coverage of the window, for diagnostics.
    chroma_pct: f32,
    chroma_border: bool,
    grow_pct: f32,
}

/// Score the repair windows by the colour variation in a 5 px ring around the
/// removal mask, before any MI-GAN run. Low ring chroma std means the fill
/// boundary sits in a chromatically consistent neighbourhood, where MI-GAN
/// stays photographic; high means it is bridging a colourful boundary (the RPO
/// UK bus stripe) and may invent a blob.
///
/// The rule is deliberately decisive-only: re-rank when the spread between the
/// median and the minimum is greater than 1.5. A blind re-rank makes The Shadow
/// Friend worse (its ring minimum is a brown-smear window), so the guard is the
/// mechanism that makes the cheap feature safe.
/// The acceptance rule for a window switch. A spread above 1.5 only makes a
/// candidate eligible; the winner must also:
///
/// - beat the incumbent by at least 2.0 ring-chroma std (RPO UK 2.41),
/// - be genuinely low-chroma (<= 5.0; the clean RPO windows are 4.34-4.77,
///   the blob windows 6.76-7.20), so a lower-but-still-colourful window is not
///   mistaken for the clean class,
/// - come from a distribution whose spread is <= 5.0, so a wild outlier is not
///   treated as a representative clean window (Project Hail Mary 15.65, To Kill
///   a Mockingbird 17.89), and
/// - replace an incumbent that is itself typical or high-chroma (>= 0.9 x
///   median). Project Hail Mary's incumbent is 7.08 against a 18.68 median, so
///   a lower min is not evidence of a better window.
fn rank_is_decisive(incumbent: f32, median: f32, min: f32, spread: f32) -> bool {
    spread > RANK_TRIGGER_SPREAD
        && incumbent - min >= RANK_MARGIN_MIN
        && min <= RANK_GOOD_RING_MAX
        && spread <= RANK_SPREAD_MAX
        && incumbent >= RANK_INCUMBENT_MEDIAN_FRAC * median
}

fn rank_windows(
    work: &RgbImage,
    work_mask: &GrayImage,
    candidates: &mut [crop::CropCand],
) -> Option<WindowRank> {
    if candidates.is_empty() || work.width() == 0 || work.height() == 0 {
        return None;
    }
    let t0 = Instant::now();
    let (ww, wh) = work.dimensions();
    // Lab a/b for the whole work image, converted once rather than once per
    // candidate. The ring pass is then a single index read per pixel and needs
    // no model, no allocation per window and no colour conversion.
    let chroma: Vec<[f32; 2]> = work
        .pixels()
        .map(|p| {
            let lab = ops::rgb_to_lab([p[0], p[1], p[2]]);
            [lab[1], lab[2]]
        })
        .collect();
    let _ = wh;
    let mut values: Vec<f32> = Vec::with_capacity(candidates.len());
    for cand in candidates.iter() {
        let [x, y, w, h] = cand.box_;
        let local = crop_gray(work_mask, cand.box_);
        let body = mask::strengthen(&local, RANK_BODY_DILATE);
        let mut ring_data = body.as_raw().clone();
        ops::dilate_binary(&mut ring_data, w as usize, h as usize, RANK_RING_RADIUS);
        let ring = GrayImage::from_raw(w, h, ring_data).expect("ring dimensions");
        let mut vals: Vec<f32> = Vec::new();
        for yy in 0..h {
            for xx in 0..w {
                if ring.get_pixel(xx, yy)[0] == 0 || body.get_pixel(xx, yy)[0] > 0 {
                    continue;
                }
                let gi = (y + yy) as usize * ww as usize + (x + xx) as usize;
                vals.push(chroma[gi][0]);
                vals.push(chroma[gi][1]);
            }
        }
        values.push(ops::std_dev(&vals));
    }
    let mut sorted = values.clone();
    let median = ops::median_f32(&mut sorted);
    let min = values.iter().cloned().fold(f32::MAX, f32::min);
    let spread = median - min;
    let incumbent = values[0];
    let margin = incumbent - min;
    let triggered = spread > RANK_TRIGGER_SPREAD;
    let re_ranked = rank_is_decisive(incumbent, median, min, spread);
    let mut selected_index = 0usize;
    if re_ranked {
        let mut order: Vec<usize> = (0..values.len()).collect();
        order.sort_by(|&a, &b| {
            values[a]
                .partial_cmp(&values[b])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        selected_index = order[0];
        let mut reordered = Vec::with_capacity(candidates.len());
        for i in order {
            reordered.push(candidates[i].clone());
        }
        for (slot, cand) in candidates.iter_mut().zip(reordered) {
            *slot = cand;
        }
    }
    Some(WindowRank {
        ring_chroma_std: values[selected_index],
        ring_median: median,
        ring_min: min,
        incumbent_ring: incumbent,
        margin,
        ring_spread: spread,
        triggered,
        re_ranked,
        selected_index,
        candidates: values.len(),
        seconds: t0.elapsed().as_secs_f64(),
    })
}

/// Inpaint only the glyphs inside one spine-aspect window. The window carries
/// its own context, so MI-GAN is not asked to invent the whole jacket. Retries
/// widen the same mask; the cloth face is never a retry outcome.
/// The pale-fill class is a reconstruction, not a clean pass. The 52x236
/// DBNet/PP-OCR gate cannot see a cut hollow glyph (it measured 6e-8 max
/// probability on a strip a human reads as a giant letter), so the verdict
/// escalation lives here rather than in `qa::decide`.
fn escalate_pale_fill(dec: &mut qa::Decision, grew_flat: bool, flat_failed: bool) {
    if !grew_flat && !flat_failed {
        return;
    }
    if dec.verdict == "pass" {
        dec.verdict = "review".into();
    }
    if grew_flat {
        dec.reasons.push(
            "pale-fill glyph recovered with a bounded grow_flat retry; reviewed, not passed".into(),
        );
    }
    if flat_failed {
        dec.reasons
            .push("pale-fill flood exceeded its bound; reviewed, not passed".into());
    }
}

fn repair_crop(
    src_work: &RgbImage,
    work_mask: &GrayImage,
    chroma_mask: &GrayImage,
    cand: crop::CropCand,
    det: &mut Detector,
    ocr: &mut Ocr,
    mut migan: Option<&mut Migan>,
) -> Result<RepairedCrop> {
    const MAX_REPAIR_ATTEMPTS: usize = 2;
    let [x, y, w, h] = cand.box_;
    let raw = crop::crop_box(src_work, cand.box_);
    // The crop cuts through display glyphs. DBNet + the line-box expansion
    // still leave a few pixels of white/red outline at the cut, and any fill
    // then smears that letter colour across the window. Start the local repair
    // mask a little wider than the cover mask.
    //
    // The Cr mask is unioned here, in the window only. It recovers coloured
    // outlines that the luminance detector misses; it is deliberately not
    // unioned into the cover mask or the ranking.
    let chroma_local = crop_gray(chroma_mask, [x, y, w, h]);
    let chroma_pct = chroma_local.as_raw().iter().filter(|v| **v > 0).count() as f32
        / (w * h).max(1) as f32
        * 100.0;
    let chroma_border = (0..w)
        .any(|xx| chroma_local.get_pixel(xx, 0)[0] > 0 || chroma_local.get_pixel(xx, h - 1)[0] > 0)
        || (0..h).any(|yy| {
            chroma_local.get_pixel(0, yy)[0] > 0 || chroma_local.get_pixel(w - 1, yy)[0] > 0
        });
    let local = mask::union(&crop_gray(work_mask, [x, y, w, h]), &chroma_local);
    // A cut hollow glyph leaves a large pale component connected to the mask
    // but not enclosed by it. Detect that before the first repair: if the
    // bounded flood grows the mask by more than 2% of the window, use the
    // grown mask. A sky/pale background floods past the bound and returns
    // None; that is not a glyph, so the chroma-only mask is kept.
    let mut grew_flat = false;
    let mut flat_failed = false;
    let mut grow_pct = 0.0f32;
    let local = if chroma_pct > 15.0 {
        match mask::grow_flat(&local, &raw) {
            Some(grown) => {
                let before = local.as_raw().iter().filter(|v| **v > 0).count();
                let after = grown.as_raw().iter().filter(|v| **v > 0).count();
                let threshold = (w * h) as usize / 50;
                grow_pct = after.saturating_sub(before) as f32 / (w * h).max(1) as f32 * 100.0;
                if after.saturating_sub(before) > threshold {
                    grew_flat = true;
                    grown
                } else {
                    local
                }
            }
            None => {
                // A pale background, not a glyph fill. Keep the chroma-only mask.
                local
            }
        }
    } else {
        local
    };
    let body = mask::strengthen(&local, 6);
    let coverage = body.as_raw().iter().filter(|v| **v > 0).count() as f32 / (w * h).max(1) as f32;
    let attempts_allowed = if coverage < 0.005 {
        1
    } else {
        MAX_REPAIR_ATTEMPTS
    };

    let mut best: Option<RepairedCrop> = None;
    let mut best_score = f32::MAX;
    let mut flat_s = 0.0f64;
    let mut migan_s = 0.0f64;
    let mut migan_available = false;
    for attempt in 0..attempts_allowed {
        let mask_try = if coverage < 0.005 {
            GrayImage::new(w, h)
        } else if attempt == 0 {
            body.clone()
        } else {
            // The pale-fill retry: a glyph cut by the window keeps a flat,
            // pale fill that `fill_holes` cannot close. Flood it, bounded to
            // the window and to half the window's pixels. If the flood would
            // escape into a sky/background, do not claim a clean pass.
            match mask::grow_flat(&local, &raw) {
                Some(grown) => {
                    let before = local.as_raw().iter().filter(|v| **v > 0).count();
                    let after = grown.as_raw().iter().filter(|v| **v > 0).count();
                    grew_flat = after > before;
                    if grew_flat {
                        mask::strengthen(&grown, 6)
                    } else {
                        mask::strengthen(&body, 5)
                    }
                }
                None => {
                    flat_failed = true;
                    mask::strengthen(&body, 5)
                }
            }
        };
        let (cleaned, fs, ms, fp, ma) = if mask_try.as_raw().iter().all(|v| *v == 0) {
            (raw.clone(), 0.0, 0.0, 0.0, false)
        } else {
            let filled = fill::inpaint(
                &raw,
                &mask_try,
                raw.width().max(raw.height()),
                migan.as_deref_mut(),
            )?;
            (
                filled.art,
                filled.flat_s,
                filled.migan_s,
                filled.flat_pct,
                filled.migan_available,
            )
        };
        flat_s += fs;
        migan_s += ms;
        migan_available |= ma;

        let strip = ops::resize_rgb(&cleaned, SPINE_W, SPINE_H, FilterType::Lanczos3);
        let strip_text = qa::strip_text_metrics(det, ocr, &strip)?;
        let score = strip_text.over_18_pct + strip_text.mean_prob * 100.0;
        let rep = RepairedCrop {
            cand: cand.clone(),
            cleaned,
            strip,
            strip_text,
            attempts: attempt + 1,
            flat_s,
            migan_s,
            flat_pct: fp,
            migan_available,
            ground: None,
            rank: None,
            grew_flat,
            flat_failed,
            chroma_pct,
            chroma_border,
            grow_pct,
        };
        let stats = qa::image_stats(&rep.strip);
        let usable = stats.luma_std >= 10.0 && stats.edge_density >= 0.006;
        let clean = !rep.strip_text.text_like && usable;
        if clean || score < best_score {
            best_score = score;
            best = Some(rep);
        }
        if clean {
            break;
        }
    }
    best.ok_or_else(|| anyhow::anyhow!("no repair attempt produced a window"))
}

fn crop_gray(img: &GrayImage, b: [u32; 4]) -> GrayImage {
    let [x, y, w, h] = b;
    image::imageops::crop_imm(img, x, y, w, h).to_image()
}

fn require_file(path: &Path, role: &str) -> Result<()> {
    if !path.is_file() {
        anyhow::bail!("{role} model not found: {}", path.display());
    }
    Ok(())
}

fn path_str(path: &Path) -> Result<&str> {
    path.to_str()
        .with_context(|| format!("model path is not valid UTF-8: {}", path.display()))
}

fn pct(raw: &[u8]) -> f32 {
    raw.iter().filter(|v| **v > 0).count() as f32 / raw.len().max(1) as f32 * 100.0
}

fn count_components(mask: &GrayImage) -> usize {
    let (w, h) = mask.dimensions();
    ops::connected_components(mask.as_raw(), w as usize, h as usize)
        .1
        .len()
}

fn round2(v: impl Into<f64>) -> f64 {
    let v: f64 = v.into();
    (v * 100.0).round() / 100.0
}

fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "book".into()
    } else {
        out
    }
}

pub fn save_jpg(path: &Path, img: &RgbImage, quality: u8) -> Result<()> {
    let file = std::fs::File::create(path)?;
    let mut w = std::io::BufWriter::new(file);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, quality);
    enc.encode_image(img)?;
    Ok(())
}

pub fn save_png(path: &Path, img: &GrayImage) -> Result<()> {
    img.save(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{escalate_pale_fill, rank_is_decisive};
    use crate::qa;

    #[test]
    fn rpo_uk_switches_on_a_decisive_margin() {
        // inc 6.75, median 6.81, min 4.34, spread 2.47.
        assert!(rank_is_decisive(6.75, 6.81, 4.34, 2.47));
    }

    #[test]
    fn a_wild_spread_is_not_a_better_window() {
        // Project Hail Mary: inc 7.08, median 18.68, min 3.03, spread 15.65.
        assert!(!rank_is_decisive(7.08, 18.68, 3.03, 15.65));
    }

    #[test]
    fn a_lower_but_colourful_winner_is_not_the_clean_class() {
        // Midnight Library: inc 14.69, median 14.68, min 12.25, spread 1.76.
        assert!(!rank_is_decisive(14.69, 14.68, 12.25, 1.76));
    }

    #[test]
    fn an_incumbent_already_in_the_low_tail_is_left_alone() {
        // Shadow Friend: inc 13.7, median 13.7, min 13.67, spread 0.04.
        assert!(!rank_is_decisive(13.7, 13.7, 13.67, 0.04));
    }

    #[test]
    fn a_clean_grow_flat_retry_is_review_not_pass() {
        let mut dec = qa::Decision {
            verdict: "pass".into(),
            reasons: Vec::new(),
        };
        escalate_pale_fill(&mut dec, true, false);
        assert_eq!(dec.verdict, "review");
        assert!(dec.reasons.iter().any(|r| r.contains("grow_flat")));
    }

    #[test]
    fn a_failed_pale_fill_flood_is_review() {
        let mut dec = qa::Decision {
            verdict: "pass".into(),
            reasons: Vec::new(),
        };
        escalate_pale_fill(&mut dec, false, true);
        assert_eq!(dec.verdict, "review");
        assert!(dec.reasons.iter().any(|r| r.contains("exceeded its bound")));
    }

    #[test]
    fn a_normal_clean_repair_stays_pass() {
        let mut dec = qa::Decision {
            verdict: "pass".into(),
            reasons: Vec::new(),
        };
        escalate_pale_fill(&mut dec, false, false);
        assert_eq!(dec.verdict, "pass");
    }
}
