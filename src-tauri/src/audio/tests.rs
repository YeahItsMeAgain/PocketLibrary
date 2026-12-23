use super::*;

#[test]
fn a_status_round_trips_through_its_atomic_code() {
    for status in [
        PlaybackStatus::Idle,
        PlaybackStatus::Buffering,
        PlaybackStatus::Playing,
        PlaybackStatus::Paused,
        PlaybackStatus::Ended,
        PlaybackStatus::Error,
    ] {
        assert_eq!(PlaybackStatus::from_code(status.code()), status);
    }
    assert_eq!(PlaybackStatus::from_code(255), PlaybackStatus::Idle);
}

#[test]
fn a_state_report_round_trips_through_the_wire_shape() {
    let report =
        r#"{"bookId":7,"status":"playing","positionMs":1234,"durationMs":90000,"error":null}"#;
    let state: PlaybackState = serde_json::from_str(report).expect("parse report");
    assert_eq!(
        state,
        PlaybackState {
            book_id: Some(7),
            status: PlaybackStatus::Playing,
            position_ms: 1234,
            duration_ms: 90_000,
            error: None,
            speed: 1.0,
            sleep_timer_minutes: None,
            sleep_timer_remaining_ms: None,
        }
    );
    let wire = serde_json::to_value(&state).expect("serialise");
    assert_eq!(wire["bookId"], 7);
    assert_eq!(wire["positionMs"], 1234);
}

#[test]
fn a_partial_report_falls_back_to_idle_defaults() {
    let state: PlaybackState = serde_json::from_str(r#"{"status":"ended"}"#).expect("parse report");
    assert_eq!(state.status, PlaybackStatus::Ended);
    assert_eq!(state.book_id, None);
    assert_eq!(state.position_ms, 0);
    assert_eq!(state.duration_ms, 0);
    assert_eq!(state.speed, 1.0);
    assert_eq!(state.sleep_timer_minutes, None);
}

#[test]
fn a_per_file_report_maps_onto_the_whole_book() {
    let bridge = PlaybackBridge::default();
    bridge.set_timeline(7, Timeline::new([(0, 1_800_000), (1_800_000, 2_400_000)]));
    let report: NativeReport = serde_json::from_str(
        r#"{"bookId":7,"status":"playing","itemIndex":1,"positionMs":5000,"durationMs":2400000,"speed":1.0}"#,
    )
    .expect("parse a per-file report");
    let timeline = report.book_id.and_then(|id| bridge.timeline_for(id));
    let state = report.into_state(timeline.as_ref());
    assert_eq!(state.position_ms, 1_805_000);
    assert_eq!(state.duration_ms, 4_200_000);
    assert_eq!(state.book_id, Some(7));
}

#[test]
fn a_report_without_a_timeline_keeps_the_players_own_numbers() {
    let bridge = PlaybackBridge::default();
    let report: NativeReport =
        serde_json::from_str(r#"{"bookId":9,"itemIndex":2,"positionMs":5000,"durationMs":90000}"#)
            .expect("parse a plain report");
    assert!(bridge.timeline_for(9).is_none());
    let state = report.into_state(None);
    assert_eq!(state.position_ms, 5_000);
    assert_eq!(state.duration_ms, 90_000);
}

#[test]
fn a_timeline_belongs_only_to_the_book_it_was_built_for() {
    let bridge = PlaybackBridge::default();
    bridge.set_timeline(1, Timeline::new([(0, 1_000)]));
    assert!(bridge.timeline_for(1).is_some());
    assert!(bridge.timeline_for(2).is_none());
    bridge.clear_timeline();
    assert!(bridge.timeline_for(1).is_none());
}

#[test]
fn the_bridge_mirrors_the_latest_report() {
    let bridge = PlaybackBridge::default();
    assert_eq!(bridge.snapshot().status, PlaybackStatus::Idle);
    let next = PlaybackState {
        book_id: Some(3),
        status: PlaybackStatus::Paused,
        position_ms: 42,
        duration_ms: 100,
        error: None,
        speed: 1.25,
        sleep_timer_minutes: Some(30),
        sleep_timer_remaining_ms: Some(1_800_000),
    };
    assert_eq!(bridge.apply(next.clone()), next);
    assert_eq!(bridge.snapshot(), next);
}
