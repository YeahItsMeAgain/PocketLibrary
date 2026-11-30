//! Alignment windows across the queue and the artifact cache.
//!
//! The shell's worker is thin; these tests pin the contract it relies on: a
//! playhead window jumps background chapters, a completed window is written as
//! a partial artifact, and that artifact is usable only where it covers.

use pocketlibrary_core::align::{ALIGN_WINDOW_MS, AlignWindow, AlignmentVerdict};
use pocketlibrary_core::align_cache::{
    AlignCache, AlignmentArtifact, ChapterAlignment, SentenceAlignment,
};
use pocketlibrary_core::align_queue::{
    AlignStage, AlignWorkItem, QueueCore, load_queue_split, save_queue_split,
};

fn window(start_ms: i64) -> AlignWindow {
    AlignWindow {
        start_ms,
        duration_ms: ALIGN_WINDOW_MS,
    }
}

#[test]
fn a_playhead_window_jumps_the_background_and_persists_first() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(4, 6, 2);
    let playhead = AlignWorkItem::window(4, 0, window(120 * 60_000));
    assert!(core.enqueue_priority(playhead.clone()));

    assert_eq!(core.take_next().expect("playhead"), playhead);
    core.set_stage(&playhead, AlignStage::Transcribing);
    assert_eq!(
        core.snapshot().stage.as_deref(),
        Some("transcribing"),
        "the live stage is on the queue state"
    );

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("align").join("queue.json");
    save_queue_split(&path, &core.persist_priority(), &core.persist_background()).expect("save");
    let (priority, background) = load_queue_split(&path);
    assert_eq!(priority, vec![playhead], "the running window resumes first");
    assert_eq!(background.len(), 6, "the chapters are not lost");
}

#[test]
fn a_completed_window_is_a_partial_but_usable_artifact() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = AlignCache::new(dir.path());
    let mut artifact = AlignmentArtifact::new(7, "text", "narration", "align-v1");
    artifact.record_pairing(0.94);

    let audio = window(10 * 60_000);
    let chapter = ChapterAlignment {
        index: audio.start_ms as usize,
        title: "Book".to_owned(),
        start_ms: audio.start_ms,
        duration_ms: audio.duration_ms,
        confidence: 0.82,
        sentences: vec![
            SentenceAlignment {
                text: "The first sentence in the window.".to_owned(),
                start_ms: 10 * 60_000 + 1_000,
                end_ms: 10 * 60_000 + 5_000,
                confidence: 0.82,
            },
            SentenceAlignment {
                text: "The second sentence in the window.".to_owned(),
                start_ms: 10 * 60_000 + 5_000,
                end_ms: 10 * 60_000 + 9_000,
                confidence: 0.82,
            },
        ],
    };
    artifact = cache
        .write_chapter(artifact, chapter)
        .expect("write window");

    assert!(!artifact.complete, "ten minutes of a book is not the book");
    assert_eq!(artifact.verdict(), AlignmentVerdict::Pending);
    assert!(artifact.window(audio).is_some());
    assert!(artifact.aligned_at(10 * 60_000 + 2_000));
    assert!(
        !artifact.aligned_at(0),
        "nothing is aligned before the window"
    );
    assert!(
        !artifact.aligned_at(20 * 60_000),
        "the edge is where Follow must stop"
    );

    // A later window is a separate entry, and the first is still usable.
    let later = window(20 * 60_000);
    artifact = cache
        .write_chapter(
            artifact,
            ChapterAlignment {
                index: later.start_ms as usize,
                title: "Book".to_owned(),
                start_ms: later.start_ms,
                duration_ms: later.duration_ms,
                confidence: 0.8,
                sentences: vec![SentenceAlignment {
                    text: "The next window.".to_owned(),
                    start_ms: later.start_ms + 1_000,
                    end_ms: later.start_ms + 4_000,
                    confidence: 0.8,
                }],
            },
        )
        .expect("write second window");
    assert_eq!(artifact.chapters.len(), 2);
    assert!(artifact.aligned_at(10 * 60_000 + 2_000));
    assert!(artifact.aligned_at(20 * 60_000 + 2_000));
}
