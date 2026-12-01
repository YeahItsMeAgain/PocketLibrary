//! The bounded retry policy for alignment work that failed.
//!
//! A window that fails on a decode error or a match that found nothing may
//! succeed on another attempt. A window that fails the same way twice has not
//! been unlucky: the same bytes and the same text produced the same answer, so
//! a third try only costs the phone battery. The policy here is what tells the
//! two apart, and it lives beside the queue so the decision is testable without
//! a player, a model or a file.

use serde::{Deserialize, Serialize};

/// Attempts one job gets in total, including the one that failed.
///
/// Three, not ten: a ten-minute window costs minutes of inference, and a job
/// that has failed twice with different errors is already unlikely to be a
/// blip. Past this the window is a hole the reader is told about, not a job
/// the worker keeps paying for.
pub const ALIGN_RETRY_LIMIT: u32 = 3;

/// Wait before the next attempt, indexed by the attempts already paid for.
///
/// The first wait is short because a decode error is often a file the system
/// was still writing; the second is minutes because by then the listener has
/// moved on and there is no point waking the phone for it. Retries only run
/// while the queue is being nudged (the player tick), so this is a floor, not
/// a timer.
pub const ALIGN_RETRY_BACKOFF_MS: [i64; (ALIGN_RETRY_LIMIT - 1) as usize] = [30_000, 5 * 60_000];

/// What a job's next attempt owes, stored with the job across restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlignRetry {
    /// Attempts already paid for, including the one that failed last.
    pub attempts: u32,
    /// Earliest epoch millisecond the next attempt may start.
    pub due_at_ms: i64,
    /// The failure that put the job back. A second identical one is not a
    /// transient, so this is what [`next_attempt`] compares against.
    pub code: String,
}

impl AlignRetry {
    pub fn is_due(&self, now_ms: i64) -> bool {
        self.due_at_ms <= now_ms
    }
}

/// The policy's answer to one failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextAttempt {
    /// Keep the job and try again no earlier than `due_at_ms`.
    Retry(AlignRetry),
    /// Stop paying for it; the work is now a reported hole.
    GiveUp,
}

/// Decide what the failure of a job should do, given its previous attempt.
///
/// `previous` is absent on the first failure, and an empty `code` marks a job
/// the listener reopened after the policy had stopped: that is a fresh policy,
/// not a repeat of the old answer. An identical code is structural: the second
/// attempt was not a transient, whatever its timing.
pub fn next_attempt(previous: Option<&AlignRetry>, code: &str, now_ms: i64) -> NextAttempt {
    let attempts = previous.map_or(1, |retry| retry.attempts.saturating_add(1));
    let repeated = previous.is_some_and(|retry| !retry.code.is_empty() && retry.code == code);
    if repeated || attempts >= ALIGN_RETRY_LIMIT {
        return NextAttempt::GiveUp;
    }
    let backoff = ALIGN_RETRY_BACKOFF_MS
        .get((attempts - 1) as usize)
        .copied()
        .unwrap_or(0);
    NextAttempt::Retry(AlignRetry {
        attempts,
        due_at_ms: now_ms.saturating_add(backoff),
        code: code.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_failure_waits_thirty_seconds_and_keeps_the_code() {
        let NextAttempt::Retry(retry) = next_attempt(None, "decode failed", 1_000) else {
            panic!("a first failure is a transient");
        };
        assert_eq!(retry.attempts, 1);
        assert_eq!(retry.due_at_ms, 1_000 + 30_000);
        assert_eq!(retry.code, "decode failed");
        assert!(!retry.is_due(30_999));
        assert!(retry.is_due(31_000));
    }

    #[test]
    fn a_different_second_failure_gets_one_more_try_after_five_minutes() {
        let first = AlignRetry {
            attempts: 1,
            due_at_ms: 31_000,
            code: "decode failed".to_owned(),
        };
        let NextAttempt::Retry(second) = next_attempt(Some(&first), "no run matched", 31_000)
        else {
            panic!("a different failure is still a transient");
        };
        assert_eq!(second.attempts, 2);
        assert_eq!(second.due_at_ms, 31_000 + 5 * 60_000);
        assert_eq!(second.code, "no run matched");
    }

    #[test]
    fn the_same_failure_twice_is_structural() {
        let first = AlignRetry {
            attempts: 1,
            due_at_ms: 31_000,
            code: "alignment window is too large (9 cells)".to_owned(),
        };
        assert_eq!(
            next_attempt(
                Some(&first),
                "alignment window is too large (9 cells)",
                31_000
            ),
            NextAttempt::GiveUp,
            "the same input and text cannot answer differently without a change"
        );
    }

    #[test]
    fn the_attempt_cap_ends_the_policy() {
        let second = AlignRetry {
            attempts: ALIGN_RETRY_LIMIT - 1,
            due_at_ms: 0,
            code: "no run matched".to_owned(),
        };
        assert_eq!(
            next_attempt(Some(&second), "memory ran out", 1),
            NextAttempt::GiveUp
        );
    }
}
