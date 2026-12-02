//! The queue's event rules: what counts as new information.

use super::*;
use pocketlibrary_core::align_queue::{AlignOwed, AlignWindowProgress};

fn queue_state() -> AlignQueueState {
    AlignQueueState {
        running: false,
        paused: false,
        stopped: false,
        pending: 0,
        priority: 0,
        completed: 0,
        failed: 0,
        owed: Vec::new(),
        current_book_id: None,
        current_chapter: None,
        stage: None,
        window: None,
        error: None,
    }
}

fn status(queue: AlignQueueState) -> AlignStatus {
    AlignStatus {
        queue,
        model: AlignModelStatus::missing(),
    }
}

fn running_window(aligned_ms: i64, eta_ms: i64) -> AlignQueueState {
    AlignQueueState {
        running: true,
        current_book_id: Some(7),
        window: Some(AlignWindowProgress {
            start_ms: 60_000,
            duration_ms: 600_000,
            aligned_ms,
            eta_ms,
        }),
        ..queue_state()
    }
}

#[test]
fn a_clock_tick_is_not_new_queue_information() {
    // The same running window one second later: only the countdown moved.
    assert_eq!(
        queue_facts(&status(running_window(1_000, 599_000))),
        queue_facts(&status(running_window(2_000, 598_000)))
    );
}

#[test]
fn a_real_change_is_new_queue_information() {
    let before = status(running_window(1_000, 599_000));
    let mut after = before.clone();
    after.queue.completed = 1;
    assert_ne!(queue_facts(&before), queue_facts(&after));
}

#[test]
fn a_retry_countdown_does_not_hide_a_new_job() {
    let owed = |book_id: i64, due_in_ms: i64| AlignOwed {
        book_id,
        chapter_index: 0,
        window: None,
        attempts: 1,
        due_in_ms,
        code: "decode".to_owned(),
        exhausted: false,
    };
    let mut before = queue_state();
    before.owed = vec![owed(7, 4_000)];
    let mut after = queue_state();
    after.owed = vec![owed(7, 3_000)];
    assert_eq!(queue_facts(&status(before)), queue_facts(&status(after)));

    let mut new_book = queue_state();
    new_book.owed = vec![owed(8, 3_000)];
    assert_ne!(
        queue_facts(&status(queue_state())),
        queue_facts(&status(new_book))
    );
}
