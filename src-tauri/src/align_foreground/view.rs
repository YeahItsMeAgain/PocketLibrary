//! The words the alignment notification shows, derived from the queue.
//!
//! Everything here is pure and host-testable: no Tauri, no Kotlin, no clock.
//! The supervisor in the parent module is the only caller, and it passes one
//! snapshot of [`AlignQueue`](crate::align_queue::AlignQueue) and one model
//! status. Keeping the wording out of the service is what stops the shade and
//! the chip drifting apart, and what lets a test pin the sentences.

use pocketlibrary_core::align_queue::AlignQueueState;

use crate::align_assets::AlignModelStatus;

/// The only thing the shade has to draw. `permille` is `None` when the bar
/// cannot honestly be determinate (a chapter has no declared length).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AlignView {
    pub(crate) title: String,
    pub(crate) detail: String,
    pub(crate) permille: Option<u16>,
}

/// What the notification should say, from the queue and nothing else.
///
/// `None` means the service should not be running: the worker is idle, the
/// queue is paused or stopped, or the only work left is background chapters
/// waiting for the player to pause, which must not hold a wake lock.
pub(crate) fn compose(
    state: &AlignQueueState,
    model: &AlignModelStatus,
    title: Option<&str>,
    worker_active: bool,
) -> Option<AlignView> {
    if !worker_active || state.paused || state.stopped || !(state.running || state.pending > 0) {
        return None;
    }
    let book = title.filter(|title| !title.trim().is_empty());
    let title = match book {
        Some(book) => format!("Aligning {book}"),
        None => "Aligning your narration".to_owned(),
    };

    if model.state == "downloading" {
        let permille = if model.total_bytes > 0 {
            Some((model.received_bytes.saturating_mul(1_000) / model.total_bytes).min(1_000) as u16)
        } else {
            None
        };
        let detail = match permille {
            Some(permille) => format!("Downloading the aligner · {}%", permille / 10),
            None => "Downloading the aligner".to_owned(),
        };
        return Some(AlignView {
            title,
            detail,
            permille,
        });
    }

    let index = state.completed + state.failed + u64::from(state.current_book_id.is_some());
    let total = index + state.pending as u64;

    let Some(window) = state
        .window
        .as_ref()
        .filter(|window| window.duration_ms > 0)
    else {
        let detail = if index == 0 {
            "Preparing the narration".to_owned()
        } else {
            format!("Chapter {index} of {total}")
        };
        return Some(AlignView {
            title,
            detail,
            permille: None,
        });
    };

    // The bar is the same conservative time estimate the Flip shows, never a
    // measured percentage: the aligner reports phases, not frames.
    let permille =
        (window.aligned_ms.clamp(0, window.duration_ms) * 1_000 / window.duration_ms) as u16;
    let detail = format!(
        "Window {index} of {total} · about {} left",
        remaining(window.eta_ms)
    );
    Some(AlignView {
        title,
        detail,
        permille: Some(permille),
    })
}

/// The `progress` extra: a permille bar, or -1 for indeterminate.
pub(crate) fn progress(view: &AlignView) -> i32 {
    view.permille.map(i32::from).unwrap_or(-1)
}

/// "42s", "29m 43s", "1h 2m": the same shape the Flip's ETA uses.
fn remaining(ms: i64) -> String {
    let seconds = (ms.max(0) as f64 / 1_000.0).ceil() as i64;
    if seconds < 60 {
        let seconds = seconds.max(1);
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    let rest = seconds % 60;
    if minutes < 60 {
        return if rest == 0 {
            format!("{minutes}m")
        } else {
            format!("{minutes}m {rest}s")
        };
    }
    let hours = minutes / 60;
    let minutes = minutes % 60;
    if minutes == 0 {
        format!("{hours}h")
    } else {
        format!("{hours}h {minutes}m")
    }
}

/// What the supervisor should do next with the Kotlin service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServiceStep {
    /// Nothing wanted and nothing shown.
    Idle,
    /// Work exists and the service is not up yet.
    Start,
    /// The service is up and the text changed.
    Update,
    /// Work is gone; remove the notification and release the lock.
    Stop,
}

/// The one transition decision, kept pure so a host test can make it.
pub(crate) fn service_step(
    started: bool,
    wanted: Option<&AlignView>,
    shown: Option<&AlignView>,
) -> ServiceStep {
    match (started, wanted) {
        (false, None) => ServiceStep::Idle,
        (false, Some(_)) => ServiceStep::Start,
        (true, None) => ServiceStep::Stop,
        (true, Some(view)) => {
            if shown == Some(view) {
                ServiceStep::Idle
            } else {
                ServiceStep::Update
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pocketlibrary_core::align::AlignWindow;
    use pocketlibrary_core::align_queue::{AlignStage, AlignWindowProgress};

    fn queue(running: bool, pending: usize) -> AlignQueueState {
        AlignQueueState {
            running,
            paused: false,
            stopped: false,
            pending,
            priority: pending,
            completed: 3,
            failed: 0,
            owed: Vec::new(),
            current_book_id: running.then_some(7),
            current_chapter: running.then_some(0),
            stage: running.then(|| AlignStage::Transcribing.as_str().to_owned()),
            window: None,
            error: None,
        }
    }

    fn model_ready() -> AlignModelStatus {
        AlignModelStatus::ready()
    }

    #[test]
    fn an_idle_queue_wants_no_service() {
        assert_eq!(
            compose(&queue(false, 0), &model_ready(), Some("Dune"), false),
            None
        );
        assert_eq!(
            compose(&queue(false, 0), &model_ready(), Some("Dune"), true),
            None,
            "a worker with nothing to do must not post a notification"
        );
    }

    #[test]
    fn a_paused_or_stopped_queue_wants_no_service() {
        let mut paused = queue(true, 2);
        paused.paused = true;
        assert_eq!(compose(&paused, &model_ready(), Some("Dune"), true), None);

        let mut stopped = queue(true, 2);
        stopped.stopped = true;
        assert_eq!(compose(&stopped, &model_ready(), Some("Dune"), true), None);
    }

    #[test]
    fn the_window_names_the_book_count_and_remaining_time() {
        let mut state = queue(true, 2);
        state.window = Some(AlignWindowProgress {
            start_ms: 0,
            duration_ms: 600_000,
            aligned_ms: 60_000,
            eta_ms: 1_783_000,
        });
        let view = compose(&state, &model_ready(), Some("The Dispossessed"), true).expect("view");
        assert_eq!(view.title, "Aligning The Dispossessed");
        assert_eq!(view.detail, "Window 4 of 6 · about 29m 43s left");
        assert_eq!(view.permille, Some(100));
    }

    #[test]
    fn a_chapter_has_no_declared_length_so_the_bar_is_indeterminate() {
        let view = compose(&queue(true, 9), &model_ready(), Some("Dune"), true).expect("view");
        assert_eq!(view.detail, "Chapter 4 of 13");
        assert_eq!(view.permille, None);
        assert_eq!(progress(&view), -1);
    }

    #[test]
    fn a_book_with_no_title_still_reads_as_a_sentence() {
        let view = compose(&queue(true, 1), &model_ready(), None, true).expect("view");
        assert_eq!(view.title, "Aligning your narration");
    }

    #[test]
    fn the_model_download_is_real_progress_not_a_time_estimate() {
        let mut model = AlignModelStatus::ready();
        model.state = "downloading".to_owned();
        model.received_bytes = 41_000_000;
        model.total_bytes = 95_000_000;
        let view = compose(&queue(true, 0), &model, Some("Dune"), true).expect("view");
        assert_eq!(view.detail, "Downloading the aligner · 43%");
        assert_eq!(view.permille, Some(431));
    }

    #[test]
    fn the_service_starts_once_updates_on_change_and_stops_when_work_goes() {
        let view = AlignView {
            title: "Aligning Dune".to_owned(),
            detail: "Chapter 1 of 2".to_owned(),
            permille: None,
        };
        assert_eq!(service_step(false, None, None), ServiceStep::Idle);
        assert_eq!(service_step(false, Some(&view), None), ServiceStep::Start);
        assert_eq!(service_step(true, Some(&view), None), ServiceStep::Update);
        assert_eq!(
            service_step(true, Some(&view), Some(&view)),
            ServiceStep::Idle,
            "an unchanged view must not redraw the shade every second"
        );
        assert_eq!(service_step(true, None, Some(&view)), ServiceStep::Stop);
    }

    #[test]
    fn a_paused_view_on_a_running_service_stops_it() {
        let mut state = queue(true, 1);
        state.paused = true;
        let wanted = compose(&state, &model_ready(), Some("Dune"), true);
        assert!(wanted.is_none());
        assert_eq!(service_step(true, wanted.as_ref(), None), ServiceStep::Stop);
    }

    #[test]
    fn the_eta_matches_the_flip_within_a_second() {
        assert_eq!(remaining(0), "1s");
        assert_eq!(remaining(42_400), "43s");
        assert_eq!(remaining(60_000), "1m");
        assert_eq!(remaining(1_783_000), "29m 43s");
        assert_eq!(remaining(3_600_000), "1h");
        assert_eq!(remaining(3_720_000), "1h 2m");
    }

    #[test]
    fn a_window_alignment_is_structurally_the_one_core_builds() {
        // The test above hand-builds AlignWindowProgress; this keeps the shape
        // honest if the core adds a field the shade would need.
        let window = AlignWindow {
            start_ms: 0,
            duration_ms: 1_000,
        };
        assert_eq!(window.end_ms(), 1_000);
    }
}
