/**
 * Alignment wire constants mirrored from Rust.
 *
 * Keep the bundle id, event names and verdict threshold in sync with
 * `src-tauri/src/align_assets.rs` and `core/src/align.rs`; the contract check
 * reads both sides so drift fails before the UI silently disagrees.
 */
export const ALIGN_BUNDLE_ID = "align-wav2vec2-base960h-int8-en-v1";
export const ALIGN_QUEUE_EVENT = "align://queue";
export const ALIGN_PROGRESS_EVENT = "align://progress";
export const ALIGN_CONFIDENCE_THRESHOLD = 0.45;
