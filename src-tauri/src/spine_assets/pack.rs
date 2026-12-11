/// The spine bundle id. The installed directory under
/// `<app_data_dir>/spine/models/` carries this name, so the bundle id and
/// the model directory name are one value with one source.
pub const BUNDLE_ID: &str = "spine-v1";
/// Subdirectory under `<app_data_dir>/spine/models/` holding the verified set.
pub const MODEL_DIR_NAME: &str = BUNDLE_ID;

/// Size of the hosted pack archive, as built by
/// `scripts/stage-spine-android-assets.sh` (zstd -19 `--single-thread` over
/// the concatenated model files; the multithreaded encoder is not
/// byte-stable, which is why the release tooling pins the single-threaded
/// form).
pub(crate) const PACK_BYTES: u64 = 36_161_135;

/// SHA-256 of the hosted pack archive. This is the pin the fetcher verifies
/// the download against; the URL's content-addressed name is derived from
/// its first 16 hex characters.
pub(crate) const PACK_SHA256: &str =
    "20db4697ba29124a4f34a0032571bad7439cc1814ad2cca995dc9de87ed86611";

/// Project-hosted release assets only — never a third-party upstream URL.
const RELEASES_DOWNLOAD_BASE: &str =
    "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download";

/// File name of the downloaded pack inside its hash-keyed staging directory
/// (the directory name already carries the pack hash).
pub(super) const PACK_LOCAL_NAME: &str = "pack.zst";

/// Model asset name, byte size, SHA-256. Must stay in sync with
/// `scripts/stage-spine-android-assets.sh` and `v8-models/MANIFEST.json`.
pub(super) const SPINE_MODELS: [(&str, u64, &str); 4] = [
    (
        "det.onnx",
        2_432_880,
        "3439588c030faea393a54515f51e983d8e155b19a2e8aba7891934c1cf0de526",
    ),
    (
        "rec.onnx",
        10_690_752,
        "897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615",
    ),
    (
        "keys.txt",
        26_250,
        "a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492",
    ),
    (
        "migan_pipeline_v2.onnx",
        28_079_181,
        "6f1f3530a1a2324b19752018ce756088b07973cda8d7d890034ace5c8a48c40b",
    ),
];

/// The installed size of the whole bundle: the sum of the pinned files
/// (2,432,880 + 10,690,752 + 26,250 + 28,079,181 = 41,229,063). The pack
/// catalog imports this instead of copying the sum.
pub(crate) const TOTAL_INSTALLED_BYTES: u64 = 2_432_880 + 10_690_752 + 26_250 + 28_079_181;

pub(super) fn total_installed_bytes(entries: &[(&str, u64, &str)]) -> u64 {
    entries.iter().map(|entry| entry.1).sum()
}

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
/// or dev build overrides the base with `SPINE_BUNDLE_BASE_URL` (a directory
/// base the content-addressed pack name is appended to).
pub(super) fn pack_download_url() -> String {
    match std::env::var("SPINE_BUNDLE_BASE_URL") {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_bundle_id_and_pack_pin_are_pinned() {
        assert_eq!(BUNDLE_ID, "spine-v1");
        assert_eq!(MODEL_DIR_NAME, "spine-v1");
        assert_eq!(
            SPINE_MODELS,
            [
                (
                    "det.onnx",
                    2_432_880,
                    "3439588c030faea393a54515f51e983d8e155b19a2e8aba7891934c1cf0de526"
                ),
                (
                    "rec.onnx",
                    10_690_752,
                    "897a3ededb38fee0dae2c1ccee38241f37df202c9509e3abca02e9217c5ee615"
                ),
                (
                    "keys.txt",
                    26_250,
                    "a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492"
                ),
                (
                    "migan_pipeline_v2.onnx",
                    28_079_181,
                    "6f1f3530a1a2324b19752018ce756088b07973cda8d7d890034ace5c8a48c40b"
                ),
            ]
        );
        assert_eq!(total_installed_bytes(&SPINE_MODELS), 41_229_063);
        assert_eq!(TOTAL_INSTALLED_BYTES, 41_229_063);
        // The hosted pack pin (single-threaded zstd -19 of the concatenated
        // files, built by scripts/stage-spine-android-assets.sh).
        assert_eq!(PACK_BYTES, 36_161_135);
        assert_eq!(
            PACK_SHA256,
            "20db4697ba29124a4f34a0032571bad7439cc1814ad2cca995dc9de87ed86611"
        );
    }

    #[test]
    fn pack_name_and_url_are_content_addressed_on_project_releases() {
        assert_eq!(pack_name(), "spine-v1-20db4697ba29124a.zst");
        assert_eq!(
            pack_url(),
            "https://github.com/YeahItsMeAgain/PocketLibrary/releases/download/\
                 assets-v1/spine-v1-20db4697ba29124a.zst"
        );
    }
}
