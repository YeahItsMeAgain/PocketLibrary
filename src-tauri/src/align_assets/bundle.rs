/// Must match the ADR 0009 bundle id. `-en` is load-bearing.
pub const BUNDLE_ID: &str = "align-wav2vec2-base960h-int8-en-v1";

/// Size of the hosted pack archive, as built by
/// `scripts/stage-align-android-assets.sh` (zstd -19 `--single-thread` of the
/// concatenated asset files; the multithreaded encoder is not byte-stable,
/// which is why the release tooling pins the single-threaded form).
pub(crate) const PACK_BYTES: u64 = 60_952_420;

/// SHA-256 of the hosted pack archive. This is the pin the fetcher verifies
/// the download against; the URL's content-addressed name is derived from
/// its first 16 hex characters.
pub(crate) const PACK_SHA256: &str =
    "2c8fab2a905306b60d4ca7d7c45d1793db4302a778e233cf42e17d436f9415b0";

/// Project-hosted release assets only — never a third-party upstream URL.
const RELEASES_DOWNLOAD_BASE: &str =
    "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download";

/// File name of the downloaded pack inside its hash-keyed staging directory
/// (the directory name already carries the pack hash).
pub(super) const PACK_LOCAL_NAME: &str = "pack.zst";

pub(super) const VERIFIED_FILE: &str = "verified.json";

pub(crate) struct BundleFile {
    /// Name of this file inside the pack payload (and in the unpacked
    /// staging directory the asset installer copies from).
    pub(crate) payload: &'static str,
    /// Flat file name in the installed bundle.
    pub(crate) local: &'static str,
    /// Size and SHA-256 of the installed (decompressed) file.
    pub(crate) bytes: u64,
    pub(crate) sha256: &'static str,
    /// Size and SHA-256 of the payload bytes themselves, when the payload
    /// file is a compressed frame of the installed file.
    pub(crate) packed: Option<(u64, &'static str)>,
}

/// The files that ship as one bundle, in pack-payload order. Sizes and
/// hashes are checked before the model is ever loaded, and the pack payload
/// matches them bit for bit.
pub(super) const BUNDLE: [BundleFile; 4] = [
    BundleFile {
        payload: "model.onnx.zst",
        local: "model.onnx",
        // Re-pinned 2026-11-30: Xenova replaced the quantised weights upstream
        // (95,212,816 -> 95,286,046 bytes). The installed bytes below are the
        // vendored weights; the pack is self-hosted, so a further upstream
        // republish can no longer break an installed build.
        bytes: 95_286_046,
        sha256: "cd5040c147381580ed73258143dd8e0c28e800a09e74ee42ee2b3e8cb4d760a3",
        // zstd -19 of the same file: 60,950,669 bytes (36% smaller).
        packed: Some((
            60_950_669,
            "b460e98116cd99ae01b5bc56f4fab1e871b1aa2533d2cf539d306025c8e73ce6",
        )),
    },
    BundleFile {
        payload: "config.json",
        local: "config.json",
        bytes: 2_094,
        sha256: "ceff8f92e6670ad3633779bd43b3559628c1a64b0868ef6046b23d62b85c69d5",
        packed: None,
    },
    BundleFile {
        payload: "preprocessor_config.json",
        local: "preprocessor_config.json",
        bytes: 215,
        sha256: "8cdfd65ff4115423185a1512bdae100e2e0cd744f5b322417429944aaafd0827",
        packed: None,
    },
    BundleFile {
        payload: "vocab.json",
        local: "vocab.json",
        bytes: 358,
        sha256: "4178db26b3c7570f6a47f14ac6a1c7b32950b8c2800fb097287e53776934f1c5",
        packed: None,
    },
];

/// The content-addressed pack file name for a packed SHA-256:
/// `<bundle id>-<sha256[:16]>.zst`.
pub(crate) fn pack_name() -> String {
    pack_name_for(PACK_SHA256)
}

pub(super) fn pack_name_for(sha256: &str) -> String {
    let short = sha256.get(..16).unwrap_or(sha256);
    format!("{BUNDLE_ID}-{short}.zst")
}

/// The project-hosted pack URL for the pinned pack. Packs attach to the
/// stable `assets-v1` release (never the app release tag, and never GitHub's
/// Latest release — the app release owns Latest so the updater endpoint
/// `/releases/latest/download/latest.json` resolves). The content-addressed
/// name carries the pinned hash, so one stable tag serves every build whose
/// pins are unchanged; a pin change publishes a new file under a new name.
pub(crate) fn pack_url() -> String {
    format!("{RELEASES_DOWNLOAD_BASE}/assets-v1/{}", pack_name())
}

/// The URL to download from: the derived project-release URL, unless a host
/// or dev build overrides the base with `ALIGN_BUNDLE_BASE_URL` (a directory
/// base the content-addressed pack name is appended to).
pub(super) fn pack_download_url() -> String {
    match std::env::var("ALIGN_BUNDLE_BASE_URL") {
        Ok(base) if !base.is_empty() => {
            format!(
                "{}/{pack_name}",
                base.trim_end_matches('/'),
                pack_name = pack_name()
            )
        }
        _ => pack_url(),
    }
}

pub(super) fn total_bytes(files: &[BundleFile]) -> u64 {
    files.iter().map(|file| file.bytes).sum()
}

pub(super) fn manifest_document(files: &[BundleFile]) -> String {
    let files: Vec<serde_json::Value> = files
        .iter()
        .map(|file| {
            serde_json::json!({
                "name": file.local,
                "bytes": file.bytes,
                "sha256": file.sha256,
            })
        })
        .collect();
    serde_json::json!({
        "schema": 1,
        "bundleId": BUNDLE_ID,
        "files": files,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_and_bundle_id_are_pinned() {
        assert_eq!(BUNDLE_ID, "align-wav2vec2-base960h-int8-en-v1");
        assert_eq!(BUNDLE.len(), 4);
        assert!(manifest_document(&BUNDLE).contains(BUNDLE_ID));
        // The pack payload must reproduce exactly the pinned model.
        assert_eq!(BUNDLE[0].bytes, 95_286_046);
        assert_eq!(BUNDLE[0].packed.expect("model is compressed").0, 60_950_669);
        assert_eq!(BUNDLE[0].payload, "model.onnx.zst");
        // The hosted pack pin (single-threaded zstd -19 of the concatenated
        // payload files, built by scripts/stage-align-android-assets.sh).
        assert_eq!(PACK_BYTES, 60_952_420);
        assert_eq!(
            PACK_SHA256,
            "2c8fab2a905306b60d4ca7d7c45d1793db4302a778e233cf42e17d436f9415b0"
        );
    }

    #[test]
    fn pack_name_and_url_are_content_addressed_on_project_releases() {
        assert_eq!(
            pack_name(),
            "align-wav2vec2-base960h-int8-en-v1-2c8fab2a905306b6.zst"
        );
        assert_eq!(
            pack_url(),
            "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/\
             assets-v1/align-wav2vec2-base960h-int8-en-v1-2c8fab2a905306b6.zst"
        );
    }
}
