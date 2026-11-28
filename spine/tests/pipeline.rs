//! Host tests. The pure tests always run. The route tests load the real
//! models through ONNX Runtime when they are present (this repo's `.scratch`
//! evidence tree) and skip otherwise, so `cargo test` stays green on a clean
//! checkout without the 39 MB bundle.

use image::{GrayImage, RgbImage};
use pocketlibrary_spine::crop;
use pocketlibrary_spine::detect::Detector;
use pocketlibrary_spine::fallback;
use pocketlibrary_spine::mask;
use pocketlibrary_spine::ops;
use pocketlibrary_spine::{BookInput, Engine, Models, Route, Verdict};
use std::path::{Path, PathBuf};
use std::sync::Once;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crate lives at <repo>/spine")
        .to_path_buf()
}

fn models_dir() -> PathBuf {
    repo().join(".scratch/spine-cover-art-prototype/v8-app/models")
}

fn migan_model() -> PathBuf {
    repo().join(
        ".scratch/spine-cover-art-prototype/v8-models/dist/inpaint-migan/migan_pipeline_v2.onnx",
    )
}

const ORT_CANDIDATES: [&str; 3] = [
    "/tmp/opencode/venv/lib/python3.13/site-packages/onnxruntime/capi/libonnxruntime.so.1.32.0",
    "/tmp/opencode/ortlib/libonnxruntime.so",
    "/usr/lib/libonnxruntime.so",
];

/// The `ort` crate aborts on load when the dynamic library is missing, so a
/// clean checkout (with the models but without ONNX Runtime) must skip before
/// constructing an engine.
fn ort_available() -> bool {
    if let Some(path) = std::env::var_os("ORT_DYLIB_PATH") {
        return Path::new(&path).is_file();
    }
    ORT_CANDIDATES.iter().any(|path| Path::new(path).is_file())
}

fn set_ort() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if std::env::var_os("ORT_DYLIB_PATH").is_some() {
            return;
        }
        if let Some(p) = ORT_CANDIDATES.iter().find(|p| Path::new(p).is_file()) {
            std::env::set_var("ORT_DYLIB_PATH", p);
        }
    });
}

fn host_engine(with_migan: bool) -> Option<Engine> {
    let models = models_dir();
    if !models.join("det.onnx").is_file()
        || !models.join("rec.onnx").is_file()
        || !models.join("keys.txt").is_file()
    {
        eprintln!("models missing; skipping host route test");
        return None;
    }
    if !ort_available() {
        eprintln!("ONNX Runtime missing; skipping host route test");
        return None;
    }
    set_ort();
    let migan = with_migan.then(migan_model);
    if let Some(m) = &migan {
        if !m.is_file() {
            eprintln!("MI-GAN missing; skipping inpaint route test");
            return None;
        }
    }
    match Engine::new(Models {
        det: models.join("det.onnx"),
        rec: models.join("rec.onnx"),
        keys: models.join("keys.txt"),
        migan,
    }) {
        Ok(e) => Some(e),
        Err(e) => {
            eprintln!("engine unavailable ({e:#}); skipping host route test");
            None
        }
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!("spine-test-{tag}-{n}"));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn book(cover: PathBuf, title: &str, author: &str, pages: u32) -> BookInput {
    BookInput {
        cover,
        title: title.to_string(),
        author: author.to_string(),
        pages,
    }
}

fn assert_contract_files(dir: &Path) {
    let mut got: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    got.sort();
    let want = vec![
        "art.jpg",
        "fallback-spine.jpg",
        "mask.png",
        "qa.json",
        "run.json",
        "source.jpg",
        "spine-2x.jpg",
    ];
    assert_eq!(
        got, want,
        "generate must write exactly the seven contract files"
    );

    let spine = image::open(dir.join("spine-2x.jpg")).unwrap();
    assert_eq!(spine.width(), 104);
    assert_eq!(spine.height(), 472);
    let fallback = image::open(dir.join("fallback-spine.jpg")).unwrap();
    assert_eq!((fallback.width(), fallback.height()), (52, 236));
    let mask = image::open(dir.join("mask.png")).unwrap();
    assert_eq!(mask.color(), image::ColorType::L8);

    let run: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("run.json")).unwrap()).unwrap();
    let crop = run["final"]["crop_box_work"]
        .as_array()
        .expect("run.json keeps final.crop_box_work");
    assert_eq!(crop.len(), 4);
    assert!(crop.iter().all(|v| v.as_u64().is_some()));
    let qa: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("qa.json")).unwrap()).unwrap();
    assert!(qa["decision"]["verdict"].is_string());

    // The final-strip gate is part of the contract: every route records the
    // 52x236 probability/OCR measurement and how many repair attempts it took.
    assert!(
        run["final"]["strip_text"].is_object(),
        "run.json must record final.strip_text"
    );
    assert!(
        run["final"]["strip_text"]["mean_prob"].is_number()
            && run["final"]["strip_text"]["over_18_pct"].is_number(),
        "strip_text must carry mean_prob and over_18_pct"
    );
    assert!(
        run["final"]["attempts"].is_u64(),
        "run.json must record final.attempts"
    );
    assert!(
        matches!(
            run["final"]["strip"].as_str(),
            Some("text-free-crop" | "repaired-window" | "paper-board")
        ),
        "final.strip must name the strip source: {}",
        run["final"]["strip"]
    );
}

/// A synthetic, legally safe jacket whose display words are baked into the
/// cover. It reproduces the failure this pipeline fixes without committing a
/// copyrighted jacket: the title spans every spine-aspect column, so there is
/// no text-free crop, and the old whole-cover inpaint reconstructed ~90% of the
/// cover.
fn synthetic_display_cover() -> RgbImage {
    let (w, h) = (600u32, 900u32);
    let mut img = RgbImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels_mut() {
        // A bold two-colour ground, so the window has real structure to keep
        // and the flat-fill ring is not mistaken for a uniform field.
        *p = if ((x / 24) + (y / 24)) % 2 == 0 {
            image::Rgb([14, 38, 56])
        } else {
            image::Rgb([154, 122, 70])
        };
    }
    for (text, y, scale) in [
        ("POCKET", 110u32, 16u32),
        ("LIBRARY", 330, 14),
        ("SECRETS", 560, 14),
    ] {
        let advance = 6 * scale;
        let tw = (text.chars().count() as u32 * advance).saturating_sub(scale);
        let x0 = (w - tw) / 2;
        let mut x = x0 as i32;
        for ch in text.chars() {
            for (gy, row) in glyph(ch).iter().enumerate() {
                for (gx, v) in row.chars().enumerate() {
                    if v != '1' {
                        continue;
                    }
                    for yy in 0..scale {
                        for xx in 0..scale {
                            let px = x + (gx as u32 * scale + xx) as i32;
                            let py = y as i32 + (gy as u32 * scale + yy) as i32;
                            if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                                img.put_pixel(px as u32, py as u32, image::Rgb([238, 226, 198]));
                            }
                        }
                    }
                }
            }
            x += advance as i32;
        }
    }
    img
}

/// A 5x7 bitmap alphabet, enough to draw the synthetic display title.
fn glyph(ch: char) -> [&'static str; 7] {
    match ch {
        'P' => [
            "11110", "10001", "10001", "11110", "10000", "10000", "10000",
        ],
        'O' => [
            "01110", "10001", "10001", "10001", "10001", "10001", "01110",
        ],
        'C' => [
            "01111", "10000", "10000", "10000", "10000", "10000", "01111",
        ],
        'K' => [
            "10001", "10010", "10100", "11000", "10100", "10010", "10001",
        ],
        'E' => [
            "11111", "10000", "10000", "11110", "10000", "10000", "11111",
        ],
        'T' => [
            "11111", "00100", "00100", "00100", "00100", "00100", "00100",
        ],
        'L' => [
            "10000", "10000", "10000", "10000", "10000", "10000", "11111",
        ],
        'I' => [
            "11111", "00100", "00100", "00100", "00100", "00100", "11111",
        ],
        'B' => [
            "11110", "10001", "10001", "11110", "10001", "10001", "11110",
        ],
        'R' => [
            "11110", "10001", "10001", "11110", "10100", "10010", "10001",
        ],
        'A' => [
            "01110", "10001", "10001", "11111", "10001", "10001", "10001",
        ],
        'Y' => [
            "10001", "10001", "01010", "00100", "00100", "00100", "00100",
        ],
        'S' => [
            "01111", "10000", "10000", "01110", "00001", "00001", "11110",
        ],
        _ => [
            "00000", "00000", "00000", "00000", "00000", "00000", "00000",
        ],
    }
}

#[test]
fn lab_roundtrip_is_close() {
    for rgb in [
        [216u8, 21, 25],
        [188, 187, 185],
        [20, 80, 140],
        [0, 0, 0],
        [255, 255, 255],
    ] {
        let lab = ops::rgb_to_lab(rgb);
        let back = ops::lab_to_rgb(lab);
        for c in 0..3 {
            let d = (back[c] as i32 - rgb[c] as i32).abs();
            assert!(d <= 3, "rgb {rgb:?} -> lab {lab:?} -> {back:?} (d={d})");
        }
    }
}

#[test]
fn quad_angle_axis_aligned_is_zero() {
    let b = [[10.0, 20.0], [110.0, 20.0], [110.0, 70.0], [10.0, 70.0]];
    assert!(ops::quad_angle(&b).abs() < 0.001);
}

#[test]
fn connected_components_counts_islands() {
    let mut m = vec![0u8; 20 * 20];
    for y in 2..8 {
        for x in 2..8 {
            m[y * 20 + x] = 255;
        }
    }
    for y in 12..18 {
        for x in 12..18 {
            m[y * 20 + x] = 255;
        }
    }
    let (labels, comps) = ops::connected_components(&m, 20, 20);
    assert_eq!(comps.len(), 2);
    assert_eq!(comps.iter().map(|c| c.area).sum::<usize>(), 72);
    assert!(labels[3 * 20 + 3] > 0);
}

#[test]
fn integral_sum_matches_manual() {
    let src: Vec<f32> = (0..100).map(|i| i as f32).collect();
    let ii = ops::Integral::new(&src, 10, 10);
    let got = ii.sum(2, 3, 6, 7);
    let mut want = 0.0;
    for y in 3..7 {
        for x in 2..6 {
            want += src[y * 10 + x];
        }
    }
    assert!((got - want as f64).abs() < 1e-9);
}

#[test]
fn fallback_spine_is_52x236() {
    let s = fallback::fallback_spine("The Hound of the Baskervilles", "Arthur Conan Doyle");
    assert_eq!(s.dimensions(), (52, 236));
}

#[test]
fn crop_search_finds_in_bounds_windows() {
    let mut img = RgbImage::new(200, 400);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let v = ((x * 3 + y) % 255) as u8;
        *p = image::Rgb([v, v / 2, 255 - v]);
    }
    let mask = GrayImage::new(200, 400);
    let cands = crop::find_crops(&img, Some(&mask), 0.55);
    assert!(!cands.is_empty());
    let c = &cands[0];
    assert!(c.box_[0] + c.box_[2] <= 200);
    assert!(c.box_[1] + c.box_[3] <= 400);
}

#[test]
fn crop_search_excludes_flat_red_edge_band() {
    let (w, h) = (200u32, 400u32);
    let band_x = w - (w as f32 * crop::EDGE_MARGIN_FRAC).round() as u32;
    let mut img = RgbImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels_mut() {
        *p = if x >= band_x {
            // A printed red publisher band, like the RPS cover edge.
            image::Rgb([230, 31, 28])
        } else {
            // Structured front-cover artwork.
            image::Rgb([
                ((x * 5 + y * 3) % 200) as u8,
                ((x * 2 + y * 7) % 180) as u8,
                ((x * 9 + y) % 160) as u8,
            ])
        };
    }
    let mask = GrayImage::new(w, h);
    let cands = crop::find_crops(&img, Some(&mask), 0.55);
    assert!(!cands.is_empty());
    for c in &cands {
        assert!(
            c.box_[0] + c.box_[2] <= band_x,
            "crop {:?} includes the red edge band (band starts at {band_x})",
            c.box_
        );
    }
    let chosen = &cands[0];
    assert!(
        chosen.box_[0] + chosen.box_[2] <= band_x,
        "chosen crop {:?} includes the red edge band",
        chosen.box_
    );
}

#[test]
fn missing_model_is_an_error() {
    let missing = std::env::temp_dir().join("definitely-not-a-spine-model.onnx");
    let err = Engine::new(Models {
        det: missing.clone(),
        rec: missing.clone(),
        keys: missing.clone(),
        migan: None,
    })
    .err()
    .expect("missing det model must fail");
    assert!(format!("{err:#}").contains("not found"), "{err:#}");
}

#[test]
fn missing_cover_is_an_error() {
    let Some(engine) = host_engine(false) else {
        return;
    };
    let out = TempDir::new("missing-cover");
    let err = engine
        .generate(
            &book(
                out.path().join("no-such-cover.jpg"),
                "Missing",
                "Nobody",
                100,
            ),
            out.path(),
        )
        .expect_err("missing cover must fail");
    assert!(format!("{err:#}").contains("cover not found"), "{err:#}");
}

#[test]
fn crop_route_end_to_end() {
    let Some(engine) = host_engine(false) else {
        return;
    };
    let cover = repo().join(".scratch/spine-cover-art-prototype/reproducibility/book/cover.jpg");
    if !cover.is_file() {
        eprintln!("crop cover missing; skipping");
        return;
    }
    let out = TempDir::new("crop");
    let report = engine
        .generate(
            &book(
                cover,
                "The Hound of the Baskervilles",
                "Arthur Conan Doyle",
                170,
            ),
            out.path(),
        )
        .expect("crop route");
    assert_eq!(report.route, Route::Crop);
    assert_eq!(report.verdict, Verdict::Pass);
    assert!(report.mask_pct < 20.0, "mask {}%", report.mask_pct);
    assert_eq!(report.timings.inpaint_migan, 0.0);
    assert!(report.run["final"]["crop_box_work"].is_array());
    assert_contract_files(out.path());
}

/// The US movie-tie-in paperback's "ONE" is hollow pale type with a thin
/// orange outline. The luminance DBNet pass misses the word; the Cr pass must
/// recover the outline in the chosen window. This uses the real jacket that
/// produced the device report (committed as test evidence); it skips on a
/// checkout without the models.
#[test]
fn chroma_pass_recovers_the_us_paperback_hollow_outline() {
    let models = models_dir();
    if !models.join("det.onnx").is_file() || !ort_available() {
        eprintln!("models/ONNX Runtime missing; skipping chroma regression");
        return;
    }
    set_ort();
    let Some(cover) = load_evidence("ed-600x900.jpg") else {
        eprintln!("US paperback evidence missing; skipping chroma regression");
        return;
    };
    let mut det = Detector::new(
        models.join("det.onnx").to_str().expect("model path"),
        960,
        "max",
    )
    .expect("detector");
    let luma = mask::build_mask_multiscale(&mut det, &cover)
        .expect("luma mask")
        .mask;
    let chroma = mask::chroma_mask(&cover, &mut det).expect("chroma mask");
    // The chosen repair window on the 600x900 plate (source coordinates).
    let window = [292u32, 389, 109, 495];
    let luma_pct = mask_pct(&luma, window);
    let chroma_pct = mask_pct(&chroma, window);
    assert!(
        chroma_pct > 25.0,
        "Cr pass should recover the hollow outline, got {chroma_pct:.1}%"
    );
    assert!(
        chroma_pct > luma_pct + 10.0,
        "Cr pass must add the undetected word: luma {luma_pct:.1}% vs chroma {chroma_pct:.1}%"
    );

    // The 300x450 plate follows the same geometry after normalisation.
    let small = image::imageops::resize(&cover, 300, 450, image::imageops::FilterType::Lanczos3);
    let mut det = Detector::new(
        models.join("det.onnx").to_str().expect("model path"),
        960,
        "max",
    )
    .expect("detector");
    let luma = mask::build_mask_multiscale(&mut det, &small)
        .expect("luma mask")
        .mask;
    let chroma = mask::chroma_mask(&small, &mut det).expect("chroma mask");
    let window = [146u32, 194, 55, 248];
    let luma_pct = mask_pct(&luma, window);
    let chroma_pct = mask_pct(&chroma, window);
    assert!(
        chroma_pct > luma_pct + 5.0,
        "300x450 Cr pass must add the undetected word: luma {luma_pct:.1}% vs chroma {chroma_pct:.1}%"
    );
}

fn load_evidence(name: &str) -> Option<image::RgbImage> {
    let path = repo().join(".scratch/spine-repro/assets").join(name);
    if !path.is_file() {
        return None;
    }
    Some(image::open(path).ok()?.to_rgb8())
}

fn mask_pct(mask: &GrayImage, b: [u32; 4]) -> f32 {
    let [x, y, w, h] = b;
    let crop = image::imageops::crop_imm(mask, x, y, w, h).to_image();
    crop.as_raw().iter().filter(|v| **v > 0).count() as f32 / (w * h).max(1) as f32 * 100.0
}

#[test]
fn inpaint_route_end_to_end_uses_migan() {
    let Some(engine) = host_engine(true) else {
        return;
    };
    let cover = repo().join(".scratch/spine-cover-art-prototype/v6/assets/modern/rps-cover.jpg");
    if !cover.is_file() {
        eprintln!("inpaint cover missing; skipping");
        return;
    }
    let out = TempDir::new("inpaint");
    let report = engine
        .generate(
            &book(cover, "Rock Paper Scissors", "Alice Feeney", 320),
            out.path(),
        )
        .expect("inpaint route");
    assert_eq!(report.route, Route::Inpaint);
    assert!(report.mask_pct > 20.0, "mask {}%", report.mask_pct);
    assert!(
        report.timings.inpaint_migan > 0.0,
        "MI-GAN did not run: {:?}",
        report.timings
    );
    // The window repair clears the readable text, so this is no longer a
    // review just because the old whole-cover pass rebuilt most of the jacket.
    assert_eq!(report.verdict, Verdict::Pass);
    assert_eq!(report.run["final"]["strip"], "repaired-window");
    assert_contract_files(out.path());
}

#[test]
fn baked_in_display_type_is_removed_inside_the_painted_window() {
    let Some(engine) = host_engine(true) else {
        return;
    };
    let out = TempDir::new("display-type");
    let source_dir = out.path().join("source");
    std::fs::create_dir_all(&source_dir).unwrap();
    let cover = source_dir.join("cover.png");
    synthetic_display_cover().save(&cover).expect("write cover");
    let generated = out.path().join("out");
    let report = engine
        .generate(
            &book(cover, "Pocket Library of Secrets", "Test Author", 320),
            &generated,
        )
        .expect("display-type route");

    assert_eq!(report.route, Route::Inpaint, "{:?}", report.run["route"]);
    assert_ne!(report.verdict, Verdict::Fallback);
    let final_ = &report.run["final"];
    assert_eq!(final_["strip"], "repaired-window");
    assert_eq!(
        final_["strip_text"]["text_like"], false,
        "the final 52x236 strip must not read as text: {}",
        final_["strip_text"]
    );
    // The old whole-cover inpaint reconstructed ~69-91% of this cover; the
    // local window repair has to stay near the title's own footprint.
    assert!(
        report.mask_pct < 50.0,
        "removal must stay local, mask {}%",
        report.mask_pct
    );
    let window = final_["mask_coverage_in_crop_pct"]
        .as_f64()
        .expect("window coverage");
    assert!(
        window < 60.0,
        "the repaired window must not be a whole-cover rebuild, got {window}%"
    );
    assert!(
        final_["attempts"].as_u64().unwrap_or(0) >= 1,
        "the repaired-window route must record its attempts"
    );
    assert!(
        final_["window_rank"].is_object(),
        "the repaired-window route must record its chroma-ring rank"
    );
    assert_contract_files(&generated);
}

#[test]
fn inpaint_route_without_migan_still_writes_seven_files() {
    let Some(engine) = host_engine(false) else {
        return;
    };
    let cover = repo().join(".scratch/spine-cover-art-prototype/v6/assets/modern/rps-cover.jpg");
    if !cover.is_file() {
        eprintln!("inpaint cover missing; skipping");
        return;
    }
    let out = TempDir::new("inpaint-flat");
    let report = engine
        .generate(
            &book(cover, "Rock Paper Scissors", "Alice Feeney", 320),
            out.path(),
        )
        .expect("flat inpaint route");
    assert_eq!(report.route, Route::Inpaint);
    assert_eq!(report.timings.inpaint_migan, 0.0);
    assert_contract_files(out.path());
}
