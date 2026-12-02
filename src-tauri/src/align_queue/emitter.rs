//! What `align://queue` compares before it decides to speak.
//!
//! The native player reports once a second and the snapshot's countdown moves
//! with it. Comparing the whole snapshot would emit every second; this keeps
//! the facts of a queue apart from the clock readings so only a real change is
//! an event, and the countdown gets a slower heartbeat.

use pocketlibrary_core::align_queue::AlignQueueState;

use super::AlignStatus;

/// The parts of a snapshot that are facts rather than clock readings.
///
/// `alignedMs`, `etaMs` and an owed job's `dueInMs` move with the wall clock
/// even when the queue has not changed, so they are compared apart from the
/// rest: only they may justify a heartbeat emit. The model half is flattened
/// here because the asset module's status is not comparable as a whole.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct QueueFacts {
    model_state: String,
    model_received_bytes: u64,
    model_total_bytes: u64,
    model_error: Option<String>,
    queue: AlignQueueState,
}

pub(super) fn queue_facts(status: &AlignStatus) -> QueueFacts {
    let mut queue = status.queue.clone();
    if let Some(window) = queue.window.as_mut() {
        window.aligned_ms = 0;
        window.eta_ms = 0;
    }
    for owed in &mut queue.owed {
        owed.due_in_ms = 0;
    }
    QueueFacts {
        model_state: status.model.state.clone(),
        model_received_bytes: status.model.received_bytes,
        model_total_bytes: status.model.total_bytes,
        model_error: status.model.error.clone(),
        queue,
    }
}
