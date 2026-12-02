//! The queue's own tests: order, persistence and the retry policy beside the
//! state machine they exercise.

use super::*;

use std::fs;

use super::store::QUEUE_FILE;

#[test]
fn listening_order_starts_at_the_anchor_then_wraps() {
    assert_eq!(listening_order(5, 2), vec![2, 3, 4, 0, 1]);
    assert_eq!(listening_order(3, 0), vec![0, 1, 2]);
    assert_eq!(listening_order(3, 99), vec![2, 0, 1]);
    assert!(listening_order(0, 0).is_empty());
}

#[test]
fn enqueue_dedupes_and_keeps_the_given_order() {
    let mut core = QueueCore::default();
    assert_eq!(core.enqueue_in_order(7, 4, 2), 4);
    assert_eq!(core.enqueue_in_order(7, 4, 2), 0, "already queued");
    let order: Vec<_> = core.pending.iter().map(|item| item.chapter_index).collect();
    assert_eq!(order, vec![2, 3, 0, 1]);

    let first = core.take_next().expect("first");
    assert_eq!(first.chapter_index, 2);
    assert_eq!(core.take_next(), None, "one chapter at a time");
    core.complete_current();
    assert_eq!(core.take_next().expect("second").chapter_index, 3);
}

#[test]
fn pause_stops_new_chapters_until_resumed() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(1, 2, 0);
    core.set_paused(true);
    assert!(!core.can_start());
    assert_eq!(core.take_next(), None);

    core.set_paused(false);
    assert_eq!(core.take_next().expect("chapter").chapter_index, 0);
    core.complete_current();
    assert_eq!(core.snapshot().completed, 1);
    assert_eq!(core.take_next().expect("next").chapter_index, 1);
}

#[test]
fn waiting_keeps_every_pending_chapter() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(3, 3, 1);
    core.mark_waiting();
    let state = core.snapshot();
    assert_eq!(state.pending, 3);
    assert!(!state.running);
    core.set_paused(false);
    assert_eq!(core.take_next().expect("first").chapter_index, 1);
}

#[test]
fn stop_clears_pending_but_completed_work_is_already_on_disk() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(4, 3, 0);
    let item = core.take_next().expect("first");
    core.complete_current();
    core.enqueue_in_order(4, 3, 0);
    assert_eq!(core.snapshot().completed, 1);

    core.stop();
    let state = core.snapshot();
    assert!(state.stopped);
    assert_eq!(state.pending, 0);
    assert!(!core.can_start());

    // A later explicit enqueue starts again; the worker skips chapters the
    // artifact already holds.
    core.enqueue_in_order(4, 3, 2);
    assert!(!core.is_stopped());
    assert_eq!(core.take_next().expect("restart").chapter_index, 2);
    let _ = item;
}

#[test]
fn a_stop_ends_when_the_person_plays_again() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(5, 2, 0);
    core.stop();
    assert!(core.is_stopped());
    assert!(!core.can_start(), "a stop drops the pending work");

    core.resume();
    assert!(!core.is_stopped());
    // Clearing the stop is not itself a queue: a playhead the map already
    // covers asks for no job, and the next edge queues one when it is due.
    assert!(!core.can_start());
}

#[test]
fn the_current_chapter_persists_first() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("align").join(QUEUE_FILE);
    let mut core = QueueCore::default();
    core.enqueue_in_order(9, 3, 1);
    let current = core.take_next().expect("current");
    assert_eq!(current.chapter_index, 1);

    save_queue(&path, &core.persist_items()).expect("save");
    let restored = load_queue(&path);
    assert_eq!(
        restored
            .priority
            .into_iter()
            .chain(restored.background)
            .collect::<Vec<_>>(),
        vec![
            AlignWorkItem::chapter(9, 1),
            AlignWorkItem::chapter(9, 2),
            AlignWorkItem::chapter(9, 0),
        ]
    );

    let mut reloaded = QueueCore::default();
    let restored = load_queue(&path);
    for item in restored.priority.into_iter().chain(restored.background) {
        reloaded.enqueue(item.book_id, [item.chapter_index]);
    }
    assert_eq!(reloaded.take_next().expect("resume").chapter_index, 1);
}

#[test]
fn a_transient_chapter_failure_stays_owed_instead_of_being_dropped() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(5, 2, 0);
    let item = core.take_next().expect("first");
    core.fail_current("decode failed");
    let state = core.snapshot();
    assert_eq!(state.failed, 0, "a retry is not a finished failure");
    assert_eq!(state.pending, 2, "the failed chapter is still owed");
    assert_eq!(state.owed.len(), 1);
    assert_eq!(state.owed[0].attempts, 1);
    assert!(!state.owed[0].exhausted);
    assert_eq!(state.error.as_deref(), Some("decode failed"));
    let _ = item;
}

fn window(start_minutes: i64) -> AlignWindow {
    AlignWindow {
        start_ms: start_minutes * 60_000,
        duration_ms: 10 * 60_000,
    }
}

#[test]
fn the_playing_books_window_jumps_another_books_queued_window() {
    let mut core = QueueCore::default();
    core.enqueue_priority(AlignWorkItem::window(1, 0, window(10)));
    let playing = AlignWorkItem::window(2, 0, window(400));
    assert!(core.enqueue_playhead(playing.clone()));
    assert_eq!(core.take_next().expect("playing Book"), playing);
}

#[test]
fn a_playhead_window_jumps_background_work() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(1, 5, 0);
    let playhead = AlignWorkItem::window(1, 0, window(120));
    assert!(core.enqueue_priority(playhead.clone()));

    assert_eq!(core.snapshot().priority, 1);
    assert_eq!(core.take_next().expect("first"), playhead);
    // The background chapters are still there, in listening order.
    core.complete_current();
    assert_eq!(core.take_next().expect("background").chapter_index, 0);
}

#[test]
fn windows_are_taken_in_listening_order_and_a_seek_clears_stale_ones() {
    let mut core = QueueCore::default();
    core.enqueue_priority(AlignWorkItem::window(1, 0, window(10)));
    core.enqueue_priority(AlignWorkItem::window(1, 0, window(20)));
    assert_eq!(core.snapshot().priority, 2);
    assert_eq!(
        core.take_next().expect("current").window,
        Some(window(10)),
        "the window covering the listener is not overtaken by the next"
    );
    core.complete_current();

    // A jump back to minute 90 drops the stale minute-20 window.
    core.enqueue_priority(AlignWorkItem::window(1, 0, window(20)));
    assert_eq!(core.clear_windows(1), 1);
    core.enqueue_priority(AlignWorkItem::window(1, 0, window(90)));
    assert_eq!(core.take_next().expect("seek").window, Some(window(90)));
}

#[test]
fn background_work_waits_while_playing_but_a_playhead_window_runs() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(1, 3, 0);
    assert!(!core.has_work(false), "only background work");
    assert_eq!(core.take_next_work(false), None);

    core.enqueue_priority(AlignWorkItem::window(1, 0, window(30)));
    assert!(core.has_work(false));
    assert_eq!(
        core.take_next_work(false).expect("priority").window,
        Some(window(30))
    );
}

#[test]
fn a_pause_requeues_the_window_in_flight_at_the_front() {
    let mut core = QueueCore::default();
    core.enqueue_priority(AlignWorkItem::window(1, 0, window(10)));
    core.enqueue_priority(AlignWorkItem::window(1, 0, window(20)));
    let current = core.take_next_work(false).expect("window");
    assert_eq!(current.window, Some(window(10)));

    assert!(core.pause_and_requeue());
    let state = core.snapshot();
    assert!(state.paused);
    assert!(!state.running);
    assert_eq!(state.pending, 2, "nothing was thrown away");
    assert_eq!(core.snapshot().current_book_id, None);

    // Resuming takes the same window first, then its extension.
    core.set_paused(false);
    assert_eq!(
        core.take_next().expect("same window").window,
        Some(window(10))
    );
}

#[test]
fn a_pause_returns_a_background_chapter_to_the_background_queue() {
    let mut core = QueueCore::default();
    core.enqueue_in_order(2, 3, 0);
    let current = core.take_next_work(true).expect("chapter");
    assert_eq!(current.chapter_index, 0);

    core.pause_and_requeue();
    let state = core.snapshot();
    assert_eq!(state.priority, 0, "a background chapter stays background");
    assert_eq!(state.pending, 3);
    assert!(!core.has_work(false), "it still waits for the player");
    core.set_paused(false);
    assert_eq!(core.take_next_work(true).expect("resumed").chapter_index, 0);
}

#[test]
fn a_window_counts_down_and_reports_aligned_audio() {
    let budget = (10.0 * 60.0 * ALIGN_WINDOW_WALL_RATE).round() as i64 * 1_000;
    let progress = estimate_window_progress(window(0), 0);
    assert_eq!(progress.aligned_ms, 0);
    assert_eq!(progress.eta_ms, budget, "ten minutes at the wall rate");

    let half_at = budget / 2;
    let half = estimate_window_progress(window(0), half_at);
    assert_eq!(
        half.aligned_ms,
        (half_at as f64 / ALIGN_WINDOW_WALL_RATE).round() as i64
    );
    assert_eq!(half.eta_ms, budget - half_at);

    let done = estimate_window_progress(window(0), 99 * 60_000);
    assert_eq!(done.aligned_ms, 10 * 60_000);
    assert_eq!(done.eta_ms, 0);
}

#[test]
fn a_window_in_flight_appears_in_the_queue_state() {
    let mut core = QueueCore::default();
    core.enqueue_priority(AlignWorkItem::window(4, 0, window(60)));
    let item = core.take_next().expect("window");
    core.set_stage(&item, AlignStage::Transcribing);
    let state = core.snapshot();
    let progress = state.window.expect("window progress");
    assert_eq!(progress.start_ms, 60 * 60_000);
    assert_eq!(progress.duration_ms, 10 * 60_000);
    assert!(progress.eta_ms > 0);
    assert_eq!(state.stage.as_deref(), Some("transcribing"));
}

#[test]
fn priority_and_background_survive_a_restart_in_their_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("align").join(QUEUE_FILE);
    let mut core = QueueCore::default();
    core.enqueue_in_order(2, 3, 1);
    let playhead = AlignWorkItem::window(2, 0, window(120));
    core.enqueue_priority(playhead.clone());
    save_queue_split(
        &path,
        &core.persist_priority(),
        &core.persist_background(),
        &core.persist_gaps(),
    )
    .expect("save split");

    let restored = load_queue(&path);
    assert_eq!(restored.priority, vec![playhead]);
    assert_eq!(restored.background.len(), 3);
    assert!(restored.gaps.is_empty());

    let mut restored_core = QueueCore::default();
    for item in restored.priority {
        restored_core.enqueue_priority(item);
    }
    for item in restored.background {
        restored_core.enqueue(item.book_id, [item.chapter_index]);
    }
    assert_eq!(
        restored_core.take_next().expect("playhead").window,
        Some(window(120))
    );
}

#[test]
fn an_old_queue_file_without_windows_retry_or_gaps_still_loads() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("queue.json");
    fs::write(
        &path,
        r#"{"version":1,"pending":[{"bookId":3,"chapterIndex":2}]}"#,
    )
    .expect("old queue");
    let restored = load_queue(&path);
    assert!(restored.priority.is_empty());
    assert!(restored.gaps.is_empty());
    assert_eq!(restored.background, vec![AlignWorkItem::chapter(3, 2)]);
    assert!(restored.background[0].retry.is_none());
}

fn span(start_ms: i64, end_ms: i64) -> AlignWindow {
    AlignWindow {
        start_ms,
        duration_ms: end_ms - start_ms,
    }
}

#[test]
fn a_playhead_window_that_mostly_overlaps_completed_audio_is_covered() {
    let done = span(2_672, 602_672);
    // The reported case: the artifact holds 2672..602672 and a relaunch at the
    // start derives 0..600000, which is the same ten minutes.
    assert_eq!(covered_window(span(0, 600_000), &[done]), Some(done));
}

#[test]
fn half_of_the_shorter_window_is_enough_to_count_as_covered() {
    let done = span(300_000, 900_000);
    assert_eq!(covered_window(span(0, 600_000), &[done]), Some(done));
}

#[test]
fn a_seek_near_the_end_of_completed_audio_extends_instead_of_jumping_back() {
    let done = span(2_672, 602_672);
    // 52 s of overlap in a fresh ten-minute window: extending from 602672
    // serves the listener better than re-queuing audio that is already done.
    assert_eq!(covered_window(span(550_000, 1_150_000), &[done]), None);
    assert_eq!(
        covered_window(span(602_672, 1_202_672), &[done]),
        None,
        "touching bounds are not an overlap"
    );
}

#[test]
fn the_furthest_completed_end_wins_when_a_candidate_spans_two_windows() {
    let first = span(0, 600_000);
    let second = span(600_000, 1_200_000);
    assert_eq!(
        covered_window(span(500_000, 1_100_000), &[first, second]),
        Some(second),
        "the cursor must move past every overlapped window"
    );
}

#[test]
fn a_book_with_no_completed_windows_covers_nothing() {
    assert_eq!(covered_window(span(0, 600_000), &[]), None);
}
