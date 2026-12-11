//! The pure pack-supervisor state machine: tap-first intent, the metered
//! policy, network-loss pauses, and the words the foreground service shows.
//!
//! Everything here is std-only and host-testable, modelled on the download
//! service's `watch_step` and the alignment service's `view`/`service_step`:
//! the Tauri half in the parent module owns threads, the JNI bridges and the
//! transfers, and this module owns every decision about what those should do
//! next. A test here pins one user-visible rule (nothing moves on a metered
//! connection without a tap, a network pause resumes on Wi-Fi, a pause from
//! the shade does not) without a phone, a WebView or a network.
//!
//! The transfer itself is deliberately not here. The parent module delegates
//! to the existing bundle resolvers (`align_assets::ensure_bundle`,
//! `spine_assets::ensure_models`), which own the Range-resume fetcher in
//! `packs`: cancelling a transfer is setting its cancel atomic, and the
//! fetcher keeps the hash-keyed `.part` for the next attempt. This module
//! decides *whether* a transfer may run, never how its bytes move.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::Serialize;

/// What the platform network callback last reported. `Unknown` is the boot
/// state before the first callback lands: it is treated as blocked, so a
/// download can never start on a connection nobody has classified yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Connectivity {
    #[default]
    Unknown,
    Offline,
    Metered,
    Unmetered,
}

impl Connectivity {
    /// `(online, metered)` for the wire. Unknown reports offline-but-metered:
    /// conservative in both directions (the page shows a waiting state, and
    /// nothing transfers).
    pub fn online_metered(self) -> (bool, bool) {
        match self {
            Self::Unmetered => (true, false),
            Self::Metered => (true, true),
            Self::Offline => (false, false),
            Self::Unknown => (false, true),
        }
    }

    /// The waiting label a blocked, user-started download carries.
    fn waiting_state(self) -> PackState {
        match self {
            Self::Offline => PackState::WaitingForNetwork,
            // Metered and not-yet-classified both read as "Waiting for Wi-Fi"
            // to the person; the callback resolves Unknown within a tick of
            // registration on Android, and desktop boots Unmetered.
            Self::Metered | Self::Unknown => PackState::WaitingForWifi,
            Self::Unmetered => PackState::Queued,
        }
    }
}

/// One pack's state on the wire. Serialized camelCase like every other
/// payload in the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PackState {
    /// Never started (or finished and superseded by `ready` below).
    Missing,
    /// User-started and allowed to transfer, but the one-at-a-time worker
    /// slot is busy with the other pack.
    Queued,
    /// User-started and blocked by a metered (or unclassified) connection.
    WaitingForWifi,
    /// User-started and blocked by having no connection at all.
    WaitingForNetwork,
    /// Bytes are moving.
    Downloading,
    /// Stopped by the person (page or shade) or by Android's time limit.
    /// Never auto-resumes; only a fresh tap does.
    Paused,
    /// The transfer ended in an error. `.part` bytes are retained; a tap
    /// retries.
    Failed,
    /// Verified and installed on disk.
    Ready,
}

/// The status payload behind `pack_status` (and the return of the mutating
/// pack commands). One entry per pinned pack, in catalog order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackStatus {
    pub bundle_id: String,
    /// Plain-language name ("Spine art models"), for the page and the shade.
    pub title: String,
    pub state: PackState,
    /// Bytes the resolver's progress counter has reached, on the same basis
    /// as `total_bytes`. Zero before the first run; retained across a pause.
    pub received_bytes: u64,
    /// The progress denominator: installed-basis bytes for the bundle.
    pub total_bytes: u64,
    /// Exact incoming (wire) bytes, for the page's size copy — the align
    /// pack is a 61 MB download that installs to ~95 MB, and the person
    /// deciding on mobile data is owed the 61.
    pub download_bytes: u64,
    /// User-safe failure reason, present only in `failed` state.
    pub error: Option<String>,
    /// The current connection as classified by the platform callback.
    pub online: bool,
    pub metered: bool,
}

/// A pinned pack the supervisor may be asked about. Built by the parent
/// module from the bundle modules' own pins, so this file knows no bundle
/// ids of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub bundle_id: String,
    pub title: String,
    /// Progress denominator (installed-basis bytes), matching the resolver
    /// progress atomic the parent module feeds the state machine.
    pub total_bytes: u64,
    /// Exact wire bytes for size copy.
    pub download_bytes: u64,
}

/// What a transition asks the parent module to do. Pure state, effectful
/// world: the parent performs these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Nothing for the transfer worker to do.
    None,
    /// Run the coordinator: start the next eligible pack, if any.
    Coordinate,
}

/// One pack's runtime intent. The atomics are the resolver's cancel and
/// progress, shared by reference into the transfer thread.
#[derive(Debug)]
pub struct PackRuntime {
    /// The person explicitly started this download and has not since
    /// paused or cancelled it. Only packs with intent may ever move bytes,
    /// and only intent survives a network loss (a waiting pack resumes when
    /// the network returns; a pack nobody started never starts).
    pub user_started: bool,
    /// This attempt's tap included the metered override ("Download anyway").
    /// Reset by every explicit pause/cancel, so an override never leaks
    /// into a later attempt.
    pub allow_metered: bool,
    /// An explicit stop (pause, cancel, Android timeout) is in force. While
    /// set, connectivity changes alone never resume the pack.
    pub user_stopped: bool,
    /// A transfer thread is currently running the resolver.
    pub running: bool,
    /// The last transfer's failure, shown in `failed` state.
    pub failed_error: Option<String>,
    /// A transfer finished (installed, or failed) and the watcher has not
    /// yet reported its finish/failure line to the service. Set only by
    /// `transfer_finished`, never by a pack that merely sits installed.
    pub finish_pending: bool,
    /// The resolver's cancel switch for the current run.
    pub cancel: Arc<AtomicBool>,
    /// The resolver's progress counter for the current run.
    pub progress: Arc<AtomicU64>,
}

impl Default for PackRuntime {
    fn default() -> Self {
        Self {
            user_started: false,
            allow_metered: false,
            user_stopped: false,
            running: false,
            failed_error: None,
            finish_pending: false,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl PackRuntime {
    /// May bytes move for this pack on a connection classified `conn`?
    /// Metered and unknown connections need the tap's explicit override;
    /// offline never transfers, override or not — attempting it would only
    /// burn the attempt into a failure instead of a resumable wait.
    pub fn may_transfer(&self, conn: Connectivity) -> bool {
        self.user_started
            && conn != Connectivity::Offline
            && (self.allow_metered || conn == Connectivity::Unmetered)
    }

    /// The state to show, given whether the pack is installed and the
    /// current connection. `installed` wins over everything: a verified
    /// bundle on disk is ready even if a stale intent lingers.
    pub fn derive_state(&self, installed: bool, conn: Connectivity) -> PackState {
        if installed {
            return PackState::Ready;
        }
        if self.running {
            return PackState::Downloading;
        }
        if let Some(_) = &self.failed_error {
            return PackState::Failed;
        }
        if self.user_started && !self.may_transfer(conn) {
            return conn.waiting_state();
        }
        if self.user_started {
            // Allowed to transfer but not running: the worker slot is busy
            // (or the coordinator is about to start this pack this tick).
            return PackState::Queued;
        }
        if self.user_stopped {
            return PackState::Paused;
        }
        PackState::Missing
    }
}

/// The whole supervisor's pure state: the catalog, one runtime per pack,
/// and the last reported connectivity.
#[derive(Debug)]
pub struct SupervisorState {
    entries: Vec<CatalogEntry>,
    packs: BTreeMap<String, PackRuntime>,
    connectivity: Connectivity,
}

impl SupervisorState {
    pub fn new(entries: Vec<CatalogEntry>, connectivity: Connectivity) -> Self {
        let packs = entries
            .iter()
            .map(|entry| (entry.bundle_id.clone(), PackRuntime::default()))
            .collect();
        Self {
            entries,
            packs,
            connectivity,
        }
    }

    pub fn catalog(&self) -> &[CatalogEntry] {
        &self.entries
    }

    pub fn connectivity(&self) -> Connectivity {
        self.connectivity
    }

    pub fn runtime(&self, bundle_id: &str) -> Option<&PackRuntime> {
        self.packs.get(bundle_id)
    }

    /// A visible user tap on Download (with the metered override when the
    /// person chose "Download anyway"). This is the only way intent is ever
    /// created: the service, the watcher and the connectivity callback can
    /// preserve or spend intent, never mint it. A tap on a failed pack
    /// clears the failure and retries; a tap while a transfer runs is a
    /// no-op beyond refreshing the override.
    pub fn start(&mut self, bundle_id: &str, allow_metered: bool) -> Result<Effect, String> {
        let runtime = self
            .packs
            .get_mut(bundle_id)
            .ok_or_else(|| format!("unknown pack {bundle_id}"))?;
        runtime.user_started = true;
        runtime.user_stopped = false;
        runtime.allow_metered = allow_metered;
        runtime.failed_error = None;
        runtime.finish_pending = false;
        Ok(Effect::Coordinate)
    }

    /// An explicit stop: the page's Pause/Cancel, the shade's buttons, or
    /// Android's dataSync timeout. Intent is withdrawn, so no later network
    /// change resumes this pack — only a fresh tap does. The `.part` bytes
    /// are retained by the fetcher for that tap.
    pub fn stop(&mut self, bundle_id: &str) -> Result<Effect, String> {
        let runtime = self
            .packs
            .get_mut(bundle_id)
            .ok_or_else(|| format!("unknown pack {bundle_id}"))?;
        if runtime.user_started {
            runtime.user_started = false;
            runtime.user_stopped = true;
            runtime.allow_metered = false;
            runtime.cancel.store(true, Ordering::SeqCst);
        }
        Ok(Effect::None)
    }

    /// Record a connectivity change from the platform callback. A pack
    /// whose transfer is running but now blocked gets its cancel switch
    /// thrown at once (the fetcher keeps its `.part`); regained unmetered
    /// connectivity asks the coordinator to resume every pack whose intent
    /// survived. Packs nobody started are untouched, always.
    pub fn set_connectivity(&mut self, conn: Connectivity) -> Effect {
        if conn == self.connectivity {
            return Effect::None;
        }
        self.connectivity = conn;
        for runtime in self.packs.values_mut() {
            if runtime.running && !runtime.may_transfer(conn) {
                runtime.cancel.store(true, Ordering::SeqCst);
            }
        }
        Effect::Coordinate
    }

    /// The next pack the single worker slot should start: the first in
    /// catalog order that the person started, that is not stopped, failed
    /// or already running, and that the current connection allows.
    pub fn next_to_start(&self) -> Option<String> {
        if self.packs.values().any(|runtime| runtime.running) {
            return None;
        }
        self.entries.iter().find_map(|entry| {
            let runtime = &self.packs[&entry.bundle_id];
            (runtime.user_started
                && !runtime.user_stopped
                && runtime.failed_error.is_none()
                && runtime.may_transfer(self.connectivity))
            .then(|| entry.bundle_id.clone())
        })
    }

    /// Mark a pack's transfer thread as running, with a fresh cancel switch
    /// (a previous run's network pause must not cancel this one) and the
    /// retained progress counter (the fetcher re-derives it from `.part`
    /// bytes on its first chunk).
    pub fn mark_running(&mut self, bundle_id: &str) {
        if let Some(runtime) = self.packs.get_mut(bundle_id) {
            runtime.running = true;
            runtime.finish_pending = false;
            runtime.cancel = Arc::new(AtomicBool::new(false));
        }
    }

    /// The transfer thread's verdict. A cancelled transfer keeps whatever
    /// state its cause already recorded (paused by the person, waiting on
    /// the network) — overwriting it here is how a network pause used to
    /// become a spurious failure. Any other error becomes the failed state;
    /// intent is kept but a failed pack never auto-restarts, so only a tap
    /// retries it.
    pub fn transfer_finished(
        &mut self,
        bundle_id: &str,
        result: Result<(), String>,
        installed_after: bool,
    ) {
        let Some(runtime) = self.packs.get_mut(bundle_id) else {
            return;
        };
        runtime.running = false;
        match result {
            Ok(()) if installed_after => {
                runtime.failed_error = None;
                runtime.user_started = false;
                runtime.user_stopped = false;
                runtime.allow_metered = false;
                runtime.finish_pending = true;
            }
            Ok(()) => {
                runtime.failed_error =
                    Some("The download finished but the models are not installed.".to_owned());
                runtime.finish_pending = true;
            }
            Err(error) if error == "cancelled" => {}
            Err(error) => {
                runtime.failed_error = Some(error);
                runtime.finish_pending = true;
            }
        }
    }

    /// Whether the watcher still owes this pack a finish/failure line.
    /// Only a transfer that just ended can owe one: a pack that was already
    /// installed at launch never announces itself.
    pub fn finish_pending(&self, bundle_id: &str, installed: bool) -> bool {
        let Some(runtime) = self.packs.get(bundle_id) else {
            return false;
        };
        !runtime.running && runtime.finish_pending && (installed || runtime.failed_error.is_some())
    }

    pub fn mark_finish_reported(&mut self, bundle_id: &str) {
        if let Some(runtime) = self.packs.get_mut(bundle_id) {
            runtime.finish_pending = false;
        }
    }

    /// The status payload for one pack. `installed` comes from the caller's
    /// filesystem check (this module never touches disk).
    pub fn status(&self, entry: &CatalogEntry, installed: bool) -> PackStatus {
        let runtime = &self.packs[&entry.bundle_id];
        let state = runtime.derive_state(installed, self.connectivity);
        let received = if state == PackState::Ready {
            entry.total_bytes
        } else {
            runtime
                .progress
                .load(Ordering::SeqCst)
                .min(entry.total_bytes)
        };
        let (online, metered) = self.connectivity.online_metered();
        PackStatus {
            bundle_id: entry.bundle_id.clone(),
            title: entry.title.clone(),
            state,
            received_bytes: received,
            total_bytes: entry.total_bytes,
            download_bytes: entry.download_bytes,
            error: if state == PackState::Failed {
                runtime.failed_error.clone()
            } else {
                None
            },
            online,
            metered,
        }
    }

    /// Every pack's status, in catalog order.
    pub fn statuses<F: Fn(&CatalogEntry) -> bool>(&self, installed: F) -> Vec<PackStatus> {
        self.entries
            .iter()
            .map(|entry| self.status(entry, installed(entry)))
            .collect()
    }
}

/// The one pack the shade should describe right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceView {
    pub bundle_id: String,
    pub title: String,
    /// Bytes on the progress basis, for the determinate bar.
    pub bytes: u64,
    pub total_bytes: u64,
    /// Waiting packs draw their detail line instead of a bar and hold no
    /// wake lock; downloading packs draw the bar.
    pub waiting: bool,
    pub detail: Option<String>,
}

/// Compose the service view from the whole supervisor: the running pack if
/// one is transferring, else the first waiting pack in catalog order, else
/// nothing (the service should not be up at all). Installed packs never
/// appear, however much intent lingers.
pub fn compose<F: Fn(&CatalogEntry) -> bool>(
    state: &SupervisorState,
    installed: F,
) -> Option<ServiceView> {
    let mut waiting: Option<ServiceView> = None;
    for entry in state.catalog() {
        if installed(entry) {
            continue;
        }
        let runtime = state.runtime(&entry.bundle_id)?;
        let derived = runtime.derive_state(false, state.connectivity());
        let view = ServiceView {
            bundle_id: entry.bundle_id.clone(),
            title: entry.title.clone(),
            bytes: runtime
                .progress
                .load(Ordering::SeqCst)
                .min(entry.total_bytes),
            total_bytes: entry.total_bytes,
            waiting: false,
            detail: None,
        };
        match derived {
            PackState::Downloading => return Some(view),
            PackState::WaitingForWifi => {
                return Some(ServiceView {
                    waiting: true,
                    detail: Some("Waiting for Wi-Fi".to_owned()),
                    ..view
                });
            }
            PackState::WaitingForNetwork => {
                if waiting.is_none() {
                    waiting = Some(ServiceView {
                        waiting: true,
                        detail: Some("Waiting for connection".to_owned()),
                        ..view
                    });
                }
            }
            _ => {}
        }
    }
    waiting
}

/// What the notification should do next, given what it currently shows.
/// The download and alignment supervisors decide this the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceStep {
    Idle,
    Start,
    Update,
    Stop,
}

pub fn service_step(
    started: bool,
    wanted: Option<&ServiceView>,
    shown: Option<&ServiceView>,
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

    fn entry(bundle_id: &str, total: u64) -> CatalogEntry {
        CatalogEntry {
            bundle_id: bundle_id.to_owned(),
            title: format!("Pack {bundle_id}"),
            total_bytes: total,
            download_bytes: total / 2,
        }
    }

    fn two_packs(conn: Connectivity) -> SupervisorState {
        SupervisorState::new(
            vec![entry("spine-v1", 41_229_063), entry("align-v1", 95_286_046)],
            conn,
        )
    }

    #[test]
    fn nothing_auto_starts_without_a_tap_even_on_unmetered() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.set_connectivity(Connectivity::Metered);
        state.set_connectivity(Connectivity::Unmetered);
        assert_eq!(state.next_to_start(), None);
        let status = state.status(&entry("spine-v1", 41_229_063), false);
        assert_eq!(status.state, PackState::Missing);
        assert_eq!(compose(&state, |_| false), None);
    }

    #[test]
    fn a_tap_on_metered_waits_for_wifi_and_never_transfers() {
        let mut state = two_packs(Connectivity::Metered);
        state.start("align-v1", false).expect("tap");
        assert_eq!(state.next_to_start(), None, "metered needs the override");
        let runtime = state.runtime("align-v1").expect("runtime");
        assert!(!runtime.may_transfer(Connectivity::Metered));
        let status = state.status(&entry("align-v1", 95_286_046), false);
        assert_eq!(status.state, PackState::WaitingForWifi);
        assert!(status.metered && status.online);
        let view = compose(&state, |_| false).expect("waiting view");
        assert!(view.waiting);
        assert_eq!(view.detail.as_deref(), Some("Waiting for Wi-Fi"));
    }

    #[test]
    fn the_metered_override_tap_transfers_on_metered() {
        let mut state = two_packs(Connectivity::Metered);
        state.start("align-v1", true).expect("tap anyway");
        assert_eq!(state.next_to_start().as_deref(), Some("align-v1"));
    }

    #[test]
    fn an_unclassified_connection_blocks_until_the_callback_classifies_it() {
        let mut state = two_packs(Connectivity::Unknown);
        state.start("spine-v1", false).expect("tap");
        assert_eq!(state.next_to_start(), None);
        assert_eq!(
            state.status(&entry("spine-v1", 41_229_063), false).state,
            PackState::WaitingForWifi
        );
        // The callback lands: unmetered regained resumes the tapped pack.
        state.set_connectivity(Connectivity::Unmetered);
        assert_eq!(state.next_to_start().as_deref(), Some("spine-v1"));
    }

    #[test]
    fn network_loss_pauses_a_running_transfer_and_regain_resumes_it() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.start("align-v1", false).expect("tap");
        state.mark_running("align-v1");
        let cancel = state.runtime("align-v1").expect("runtime").cancel.clone();

        state.set_connectivity(Connectivity::Offline);
        assert!(
            cancel.load(Ordering::SeqCst),
            "the fetcher is cancelled at once"
        );
        // The transfer reports its cancellation; the waiting state the
        // network loss recorded must survive it (no spurious failure, and
        // the .part is the fetcher's to keep).
        state.transfer_finished("align-v1", Err("cancelled".to_owned()), false);
        let status = state.status(&entry("align-v1", 95_286_046), false);
        assert_eq!(status.state, PackState::WaitingForNetwork);
        assert_eq!(status.error, None);
        assert_eq!(state.next_to_start(), None, "offline cannot resume");

        state.set_connectivity(Connectivity::Unmetered);
        assert_eq!(
            state.next_to_start().as_deref(),
            Some("align-v1"),
            "user-started intent survives network loss"
        );
    }

    #[test]
    fn a_switch_to_metered_mid_download_waits_for_wifi_not_failure() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.start("align-v1", false).expect("tap");
        state.mark_running("align-v1");
        state.set_connectivity(Connectivity::Metered);
        state.transfer_finished("align-v1", Err("cancelled".to_owned()), false);
        assert_eq!(
            state.status(&entry("align-v1", 95_286_046), false).state,
            PackState::WaitingForWifi
        );
        // Back on Wi-Fi the same intent resumes without another tap.
        state.set_connectivity(Connectivity::Unmetered);
        assert_eq!(state.next_to_start().as_deref(), Some("align-v1"));
    }

    #[test]
    fn a_pause_from_the_shade_never_auto_resumes() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.start("align-v1", false).expect("tap");
        state.mark_running("align-v1");
        state.stop("align-v1").expect("pause");
        state.transfer_finished("align-v1", Err("cancelled".to_owned()), false);
        assert_eq!(
            state.status(&entry("align-v1", 95_286_046), false).state,
            PackState::Paused
        );
        // Losing and regaining the network must not resurrect it.
        state.set_connectivity(Connectivity::Offline);
        state.set_connectivity(Connectivity::Unmetered);
        assert_eq!(state.next_to_start(), None);
        assert_eq!(
            state.status(&entry("align-v1", 95_286_046), false).state,
            PackState::Paused
        );
        // Only a fresh tap does.
        state.start("align-v1", false).expect("tap again");
        assert_eq!(state.next_to_start().as_deref(), Some("align-v1"));
    }

    #[test]
    fn pausing_a_pack_nobody_started_stays_missing() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.stop("spine-v1").expect("pause");
        assert_eq!(
            state.status(&entry("spine-v1", 41_229_063), false).state,
            PackState::Missing
        );
    }

    #[test]
    fn the_worker_slot_runs_one_pack_at_a_time_in_catalog_order() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.start("align-v1", false).expect("tap align");
        state.start("spine-v1", false).expect("tap spine");
        // Catalog order, not tap order, decides who goes first.
        assert_eq!(state.next_to_start().as_deref(), Some("spine-v1"));
        state.mark_running("spine-v1");
        assert_eq!(state.next_to_start(), None, "one download at a time");
        assert_eq!(
            state.status(&entry("align-v1", 95_286_046), false).state,
            PackState::Queued
        );
        state.transfer_finished("spine-v1", Ok(()), true);
        assert_eq!(state.next_to_start().as_deref(), Some("align-v1"));
    }

    #[test]
    fn a_finished_transfer_reports_ready_and_clears_intent() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.start("spine-v1", false).expect("tap");
        state.mark_running("spine-v1");
        state.transfer_finished("spine-v1", Ok(()), true);
        let status = state.status(&entry("spine-v1", 41_229_063), true);
        assert_eq!(status.state, PackState::Ready);
        assert_eq!(status.received_bytes, status.total_bytes);
        assert_eq!(state.next_to_start(), None);
        assert!(state.finish_pending("spine-v1", true));
        state.mark_finish_reported("spine-v1");
        assert!(!state.finish_pending("spine-v1", true));
    }

    #[test]
    fn a_pack_installed_before_the_session_owes_no_finish_line() {
        let state = two_packs(Connectivity::Unmetered);
        assert!(!state.finish_pending("spine-v1", true));
        assert!(!state.finish_pending("align-v1", true));
    }

    #[test]
    fn a_transfer_error_is_failed_and_only_a_tap_retries_it() {
        let mut state = two_packs(Connectivity::Unmetered);
        state.start("align-v1", false).expect("tap");
        state.mark_running("align-v1");
        state.transfer_finished(
            "align-v1",
            Err("download model answered 503".to_owned()),
            false,
        );
        let status = state.status(&entry("align-v1", 95_286_046), false);
        assert_eq!(status.state, PackState::Failed);
        assert_eq!(status.error.as_deref(), Some("download model answered 503"));
        // Even a network regain does not retry a failure silently...
        state.set_connectivity(Connectivity::Offline);
        state.set_connectivity(Connectivity::Unmetered);
        assert_eq!(state.next_to_start(), None);
        // ...but the tap does.
        state.start("align-v1", false).expect("retry tap");
        assert_eq!(state.next_to_start().as_deref(), Some("align-v1"));
        assert_eq!(
            state.status(&entry("align-v1", 95_286_046), false).error,
            None
        );
    }

    #[test]
    fn an_override_does_not_leak_past_a_pause() {
        let mut state = two_packs(Connectivity::Metered);
        state.start("align-v1", true).expect("download anyway");
        state.mark_running("align-v1");
        state.stop("align-v1").expect("pause");
        state.transfer_finished("align-v1", Err("cancelled".to_owned()), false);
        // A later plain tap on the same metered connection waits again.
        state.start("align-v1", false).expect("plain tap");
        assert_eq!(state.next_to_start(), None);
        assert_eq!(
            state.status(&entry("align-v1", 95_286_046), false).state,
            PackState::WaitingForWifi
        );
    }

    #[test]
    fn installed_wins_over_every_other_state() {
        let mut state = two_packs(Connectivity::Offline);
        state.start("spine-v1", false).expect("tap");
        assert_eq!(
            state.status(&entry("spine-v1", 41_229_063), true).state,
            PackState::Ready
        );
        assert_eq!(compose(&state, |e| e.bundle_id == "spine-v1"), None);
    }

    #[test]
    fn the_service_follows_the_running_pack_then_stops() {
        let view = ServiceView {
            bundle_id: "align-v1".to_owned(),
            title: "Pack align-v1".to_owned(),
            bytes: 10,
            total_bytes: 20,
            waiting: false,
            detail: None,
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
    fn the_status_wire_shape_is_camelcase_with_exact_sizes() {
        let mut state = two_packs(Connectivity::Metered);
        state.start("align-v1", false).expect("tap");
        let status = state.status(&entry("align-v1", 95_286_046), false);
        let json = serde_json::to_value(&status).expect("serialize");
        assert_eq!(json["bundleId"], "align-v1");
        assert_eq!(json["state"], "waitingForWifi");
        assert_eq!(json["downloadBytes"], 47_643_023);
        assert_eq!(json["totalBytes"], 95_286_046);
        assert_eq!(json["metered"], true);
        assert_eq!(json["error"], serde_json::Value::Null);
    }

    #[test]
    fn an_unknown_pack_is_an_error_not_a_silent_noop() {
        let mut state = two_packs(Connectivity::Unmetered);
        assert!(state.start("nope-v9", false).is_err());
        assert!(state.stop("nope-v9").is_err());
        assert!(state.runtime("nope-v9").is_none());
    }
}
