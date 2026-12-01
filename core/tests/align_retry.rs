//! The retry policy over the pure queue: attempts, backoff and the hole.
//!
//! A failed window used to be dropped from the queue and left as a silent gap
//! in the map. These tests pin what replaced that: a job stays owed with a
//! bounded number of attempts, a repeated failure stops the policy, and a job
//! the policy gives up on stays visible across a restart until the listener
//! asks for it again.

use pocketlibrary_core::align::AlignWindow;
use pocketlibrary_core::align_queue::{
    ALIGN_RETRY_BACKOFF_MS, ALIGN_RETRY_LIMIT, AlignWorkItem, QueueCore, load_queue,
    save_queue_split,
};

fn window(start_minutes: i64) -> AlignWindow {
    AlignWindow {
        start_ms: start_minutes * 60_000,
        duration_ms: 10 * 60_000,
    }
}

fn playhead(core: &mut QueueCore, start_minutes: i64) -> AlignWorkItem {
    let item = AlignWorkItem::window(1, 0, window(start_minutes));
    assert!(core.enqueue_priority(item.clone()));
    item
}

#[test]
fn a_failed_window_stays_owed_with_a_backoff_instead_of_leaving_a_hole() {
    let mut core = QueueCore::default();
    core.set_now_ms(1_000);
    let failed = playhead(&mut core, 10);
    assert_eq!(
        core.take_next_work(false).expect("first").window,
        failed.window
    );

    core.fail_current("decode failed");
    let state = core.snapshot_at(1_000);
    assert_eq!(state.failed, 0, "the window has not been given up on");
    assert_eq!(state.pending, 1, "it is still owed");
    assert_eq!(state.owed.len(), 1);
    assert_eq!(state.owed[0].attempts, 1);
    assert_eq!(state.owed[0].due_in_ms, ALIGN_RETRY_BACKOFF_MS[0]);
    assert!(!state.owed[0].exhausted);
    assert_eq!(state.owed[0].window, failed.window);

    // The backoff has not elapsed: nothing is due, so the worker must not
    // busy-loop on it (that is the battery the foreground service pays for).
    assert!(!core.has_work(false));
    assert_eq!(core.take_next_work(false), None);

    core.set_now_ms(1_000 + ALIGN_RETRY_BACKOFF_MS[0]);
    let retried = core.take_next_work(false).expect("retry is due");
    assert_eq!(retried.window, failed.window);
    assert_eq!(
        retried.retry.expect("the attempt record travels").attempts,
        1
    );
}

#[test]
fn the_same_failure_twice_is_structural_and_becomes_a_reported_hole() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    playhead(&mut core, 20);
    core.take_next_work(false).expect("first");
    core.fail_current("alignment window is too large (9 cells)");

    core.set_now_ms(ALIGN_RETRY_BACKOFF_MS[0]);
    core.take_next_work(false).expect("second attempt");
    core.fail_current("alignment window is too large (9 cells)");

    let state = core.snapshot_at(ALIGN_RETRY_BACKOFF_MS[0]);
    assert_eq!(state.pending, 0, "nothing is being retried");
    assert_eq!(state.failed, 1);
    assert_eq!(state.owed.len(), 1);
    assert!(state.owed[0].exhausted);
    assert_eq!(state.owed[0].attempts, 2);
    assert_eq!(
        state.owed[0].code,
        "alignment window is too large (9 cells)"
    );
    assert!(!core.has_work(true), "the policy stopped paying for it");
}

#[test]
fn different_failures_get_one_more_try_and_then_the_cap_ends_it() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    playhead(&mut core, 30);
    core.take_next_work(false).expect("first");
    core.fail_current("decode failed");

    core.set_now_ms(ALIGN_RETRY_BACKOFF_MS[0]);
    core.take_next_work(false).expect("second");
    core.fail_current("no run of sentences matched");

    // A different failure is still a transient, but the wait is longer.
    let state = core.snapshot_at(ALIGN_RETRY_BACKOFF_MS[0]);
    assert!(!state.owed[0].exhausted);
    assert_eq!(state.owed[0].attempts, 2);
    assert_eq!(
        state.owed[0].due_in_ms, ALIGN_RETRY_BACKOFF_MS[1],
        "the second wait is the long one"
    );

    core.set_now_ms(ALIGN_RETRY_BACKOFF_MS[0] + ALIGN_RETRY_BACKOFF_MS[1]);
    core.take_next_work(false).expect("third");
    core.fail_current("memory ran out");

    let state = core.snapshot_at(0);
    assert_eq!(state.pending, 0);
    assert_eq!(state.owed[0].attempts, ALIGN_RETRY_LIMIT);
    assert!(state.owed[0].exhausted);
}

#[test]
fn a_terminal_verdict_is_not_retried() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    core.enqueue_in_order(4, 2, 0);
    core.take_next_work(true).expect("first");
    core.abandon_current("mismatch: this narration does not match this text");

    let state = core.snapshot();
    assert!(state.owed.is_empty(), "a verdict is not a transient");
    assert_eq!(state.failed, 1);
    assert_eq!(state.pending, 1, "the rest of the book is untouched");
    assert_eq!(
        core.take_next_work(true).expect("next"),
        AlignWorkItem::chapter(4, 1)
    );
}

#[test]
fn a_seek_does_not_throw_away_a_window_that_is_still_owed() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    playhead(&mut core, 40);
    core.take_next_work(false).expect("first");
    core.fail_current("decode failed");
    playhead(&mut core, 50);

    // The listener jumped: the queued minute-50 window is stale, the owed
    // minute-40 window is not.
    assert_eq!(core.clear_windows(1), 1);
    let state = core.snapshot();
    assert_eq!(state.pending, 1);
    assert_eq!(state.owed.len(), 1);

    core.set_now_ms(ALIGN_RETRY_BACKOFF_MS[0]);
    assert_eq!(
        core.take_next_work(false).expect("owed window").window,
        Some(window(40))
    );
}

#[test]
fn an_owed_window_is_not_queued_twice_by_a_playhead_tick() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    let item = playhead(&mut core, 60);
    core.take_next_work(false).expect("first");
    core.fail_current("decode failed");

    assert!(
        !core.enqueue_playhead(item.clone()),
        "the same audio is already owed"
    );
    let state = core.snapshot();
    assert_eq!(state.pending, 1);
    assert_eq!(state.owed.len(), 1);
}

#[test]
fn a_hole_survives_a_restart_and_try_again_reopens_it() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    let item = playhead(&mut core, 70);
    core.take_next_work(false).expect("first");
    core.fail_current("decode failed");
    core.set_now_ms(ALIGN_RETRY_BACKOFF_MS[0]);
    core.take_next_work(false).expect("second");
    core.fail_current("decode failed");

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("align").join("queue.json");
    save_queue_split(
        &path,
        &core.persist_priority(),
        &core.persist_background(),
        &core.persist_gaps(),
    )
    .expect("save");

    let restored = load_queue(&path);
    assert!(restored.priority.is_empty());
    assert_eq!(restored.gaps.len(), 1);
    let mut resumed = QueueCore::default();
    for gap in restored.gaps {
        resumed.restore_gap(gap);
    }
    let state = resumed.snapshot();
    assert_eq!(state.owed.len(), 1);
    assert!(state.owed[0].exhausted);
    assert_eq!(state.owed[0].window, item.window);

    // An explicit Try again clears the give-up record and makes the window
    // work again; a new attempt is a decision, not the automatic loop.
    assert_eq!(resumed.reopen_gaps(1), 1);
    let state = resumed.snapshot();
    assert!(!state.owed.iter().any(|item| item.exhausted));
    assert_eq!(state.pending, 1);
    let reopened = resumed.take_next_work(false).expect("reopened");
    assert_eq!(reopened.window, item.window);
    let retry = reopened.retry.expect("an owed job keeps its record");
    assert_eq!(
        retry.attempts, 0,
        "the attempt count is reset by the listener's request"
    );
    assert!(retry.code.is_empty(), "the old failure is not evidence now");

    // The fresh policy is not a repeat of the old failure: the same error may
    // happen again and still get the full bounded set of attempts.
    resumed.fail_current("decode failed");
    assert!(!resumed.snapshot().owed[0].exhausted);
}

#[test]
fn stopping_the_queue_keeps_an_owed_window_visible() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    playhead(&mut core, 80);
    core.take_next_work(false).expect("first");
    core.fail_current("decode failed");

    core.stop();
    let state = core.snapshot();
    assert!(state.stopped);
    assert_eq!(state.pending, 0);
    assert_eq!(state.owed.len(), 1);
    assert!(state.owed[0].exhausted, "a stopped job is not retrying");
}

#[test]
fn an_unpair_forgets_the_hole_with_the_rest_of_the_book() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    playhead(&mut core, 90);
    core.take_next_work(false).expect("first");
    core.fail_current("decode failed");
    core.set_now_ms(ALIGN_RETRY_BACKOFF_MS[0]);
    core.take_next_work(false).expect("second");
    core.fail_current("decode failed");

    core.forget_book(1);
    assert!(core.snapshot().owed.is_empty());
    assert!(!core.has_work(true));
}

#[test]
fn a_window_that_aligns_later_closes_its_hole() {
    let mut core = QueueCore::default();
    core.set_now_ms(0);
    let item = playhead(&mut core, 100);
    core.take_next_work(false).expect("first");
    core.fail_current("decode failed");
    core.set_now_ms(ALIGN_RETRY_BACKOFF_MS[0]);
    core.take_next_work(false).expect("second");
    core.fail_current("decode failed");
    assert_eq!(core.snapshot().owed.len(), 1, "a hole is reported");

    // A later seek queues the same audio again, and this time it aligns.
    assert!(core.enqueue_playhead(item.clone()));
    assert_eq!(
        core.take_next_work(false).expect("again").window,
        item.window
    );
    core.complete_current();
    let state = core.snapshot();
    assert!(state.owed.is_empty(), "the map covers the hole now");
    assert_eq!(state.completed, 1);
}
