use super::state::PackState as WirePackState;
use super::*;

#[test]
fn the_catalog_names_the_three_pinned_packs() {
    let entries = catalog();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].bundle_id, crate::spine_service::BUNDLE_ID);
    assert_eq!(entries[1].bundle_id, crate::align_assets::BUNDLE_ID);
    assert_eq!(entries[2].bundle_id, crate::dictionary_assets::BUNDLE_ID);
    assert_eq!(entries[2].title, "Dictionary");
    // Installed-basis totals, from the audit's pinned file sizes.
    assert_eq!(entries[0].total_bytes, 41_229_063);
    assert_eq!(entries[1].total_bytes, 95_286_046);
    assert_eq!(entries[2].total_bytes, 26_046_464);
    // Wire sizes the page quotes.
    assert_eq!(entries[0].download_bytes, crate::spine_assets::PACK_BYTES);
    assert_eq!(entries[1].download_bytes, crate::align_assets::PACK_BYTES);
    // The dictionary pack is the raw DB: wire == installed.
    assert_eq!(
        entries[2].download_bytes,
        crate::dictionary_assets::DB_BYTES
    );
    assert_eq!(entries[2].download_bytes, entries[2].total_bytes);
}

#[test]
fn a_notification_action_round_trips_through_the_wire_shape() {
    let report: ActionReport =
        serde_json::from_str(r#"{"action":"pause","bundleId":"spine-v1"}"#).expect("parse action");
    assert_eq!(report.action, Action::Pause);
    assert_eq!(report.bundle_id.as_deref(), Some("spine-v1"));
    assert!(report.action.stops_the_pack());
}

#[test]
fn only_stop_actions_withdraw_intent() {
    for action in [Action::Pause, Action::Cancel, Action::Timeout] {
        assert!(action.stops_the_pack(), "{action:?}");
    }
    for action in [
        Action::Refused,
        Action::TaskRemoved,
        Action::WakeLockLost,
        Action::ServiceLost,
    ] {
        assert!(!action.stops_the_pack(), "{action:?}");
    }
}

#[test]
fn connectivity_reports_map_to_the_supervisor_states() {
    assert_eq!(
        ConnectivityReport {
            online: true,
            metered: false
        }
        .connectivity(),
        Connectivity::Unmetered
    );
    assert_eq!(
        ConnectivityReport {
            online: true,
            metered: true
        }
        .connectivity(),
        Connectivity::Metered
    );
    assert_eq!(
        ConnectivityReport {
            online: false,
            metered: false
        }
        .connectivity(),
        Connectivity::Offline
    );
    let report: ConnectivityReport =
        serde_json::from_str(r#"{"online":true,"metered":true}"#).expect("parse report");
    assert_eq!(report.connectivity(), Connectivity::Metered);
}

#[test]
fn the_state_wire_words_match_the_page_contract() {
    let words: Vec<String> = [
        WirePackState::Missing,
        WirePackState::Queued,
        WirePackState::WaitingForWifi,
        WirePackState::WaitingForNetwork,
        WirePackState::Downloading,
        WirePackState::Paused,
        WirePackState::Failed,
        WirePackState::Ready,
    ]
    .iter()
    .map(|state| serde_json::to_value(state).expect("state"))
    .map(|value| value.as_str().expect("state word").to_owned())
    .collect();
    assert_eq!(
        words,
        [
            "missing",
            "queued",
            "waitingForWifi",
            "waitingForNetwork",
            "downloading",
            "paused",
            "failed",
            "ready"
        ]
    );
}
