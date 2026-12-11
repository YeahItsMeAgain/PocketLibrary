//! The width a book's spine occupies on a shelf, in CSS pixels.
//!
//! The wall draws every spine at a width derived from its binding identity:
//! FNV-1a over the file's content hash (falling back to `title|authors`), then
//! `27 + (seed % 8)`, exactly as `src/library/spine.ts` does it. The Rust side
//! needs the same number to know how much room a shelf has spent, so it is
//! derived from the same inputs and the same hash rather than kept as a second
//! table. `core/tests/spine_width_fixture.json` pins this port against values
//! produced by the TypeScript implementation.
//!
//! Two details matter for parity: JavaScript hashes UTF-16 code units (not
//! Unicode scalar values), and `Math.imul` is a 32-bit wrapping multiply.
//! `u32::wrapping_mul` plus `encode_utf16` reproduces both.

/// FNV-1a offset basis and prime, as `src/library/spine.ts` uses them.
const FNV_OFFSET: u32 = 2_166_136_261;
const FNV_PRIME: u32 = 16_777_619;

/// The narrowest and widest spine the wall draws.
pub const SPINE_MIN_WIDTH_PX: i64 = 27;
const SPINE_WIDTH_STEPS: u32 = 8;

/// The identity seed shared by width, palette and wear in the UI.
///
/// `content_hash` is the file's BLAKE3 hash. An empty hash falls back to
/// `title|author|author...`, matching the UI's `contentHash || ...`.
pub fn spine_identity_seed(content_hash: &str, title: &str, authors: &[String]) -> u32 {
    let owned;
    let identity = if content_hash.is_empty() {
        owned = format!("{title}|{}", authors.join("|"));
        owned.as_str()
    } else {
        content_hash
    };

    let mut hash = FNV_OFFSET;
    for unit in identity.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// The width this book's spine occupies, in CSS pixels (27..=34).
pub fn spine_width_px(content_hash: &str, title: &str, authors: &[String]) -> i64 {
    let seed = spine_identity_seed(content_hash, title, authors);
    SPINE_MIN_WIDTH_PX + i64::from(seed % SPINE_WIDTH_STEPS)
}

/// Every width the wall can draw, narrowest first. Used by tests and by the
/// room rule's "is there space for the narrowest spine" question.
pub fn spine_widths_px() -> impl Iterator<Item = i64> {
    SPINE_MIN_WIDTH_PX..SPINE_MIN_WIDTH_PX + i64::from(SPINE_WIDTH_STEPS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values produced by `src/library/spine.ts` (`shelfSpineStyle`) for the
    /// same books, including a non-ASCII fallback identity. Independent source
    /// of truth: regenerate with
    /// `node /tmp/opencode/gen-fixture.mjs` if the UI formula ever changes.
    #[test]
    fn widths_match_the_typescript_spine_style() {
        let fixture: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../tests/spine_width_fixture.json"))
                .expect("fixture is JSON");

        assert!(!fixture.is_empty());
        for case in fixture {
            let content_hash = case["contentHash"].as_str().expect("hash");
            let title = case["title"].as_str().expect("title");
            let authors: Vec<String> = case["authors"]
                .as_array()
                .expect("authors")
                .iter()
                .map(|author| author.as_str().expect("author").to_owned())
                .collect();
            let seed = u32::try_from(case["seed"].as_u64().expect("seed")).expect("u32 seed");
            let width = case["widthPx"].as_i64().expect("width");
            let height = case["heightPx"].as_i64().expect("height");

            assert_eq!(
                spine_identity_seed(content_hash, title, &authors),
                seed,
                "seed for {content_hash:?} / {title:?}"
            );
            assert_eq!(
                spine_width_px(content_hash, title, &authors),
                width,
                "width for {content_hash:?} / {title:?}"
            );
            // The same height is what a lying book's length becomes, so a drift
            // here silently changes a pile's footprint and whether it fits.
            assert_eq!(
                crate::stack_pose::band_length_px(seed),
                height as f64 * crate::stack_pose::STACK_LENGTH_SCALE,
                "height at the lying scale (band length) for {content_hash:?} / {title:?}"
            );
        }
    }

    #[test]
    fn every_drawn_width_is_within_the_declared_range() {
        let widths: Vec<i64> = spine_widths_px().collect();
        assert_eq!(widths.first(), Some(&27));
        assert_eq!(widths.last(), Some(&34));
        for hash in ["a", "b", "c", "book-0", "book-7", "shelf-lean-1194"] {
            let width = spine_width_px(hash, "T", &[]);
            assert!((27..=34).contains(&width), "{hash} -> {width}");
        }
    }
}
