//! The `screen_context_report` frame (the ScreenContext
//! presence feed: the front app's bundle id, a coarse category and the idle
//! seconds) and the Admin row's `screen_context`, appended within protocol 5.

use super::*;
use serde_json::json;

#[test]
fn the_screen_context_report_round_trips_and_an_absent_context_clears() {
    let frame = ClientControl::ScreenContextReport {
        context: Some(ScreenContextFeed {
            bundle_id: Some("com.mitchellh.ghostty".into()),
            category: "terminal".into(),
            idle_s: 4,
        }),
    };
    let wire = serde_json::to_value(&frame).unwrap();
    assert_eq!(
        wire,
        json!({"type": "screen_context_report", "context": {
            "bundle_id": "com.mitchellh.ghostty", "category": "terminal", "idle_s": 4}})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        frame
    );
    // The switch off: the frame carries no context, and the gateway drops what it held.
    let off = ClientControl::ScreenContextReport { context: None };
    assert_eq!(
        serde_json::to_value(&off).unwrap(),
        json!({"type": "screen_context_report"})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(json!({"type": "screen_context_report"})).unwrap(),
        off
    );
    // Nothing frontmost (a login window, a transition): no bundle id, still a category.
    let bare: ClientControl = serde_json::from_value(json!({"type": "screen_context_report",
        "context": {"category": "other", "idle_s": 0}}))
    .unwrap();
    assert!(matches!(
        bare,
        ClientControl::ScreenContextReport {
            context: Some(ScreenContextFeed {
                bundle_id: None,
                ..
            })
        }
    ));
    for partial in [
        json!({"type": "screen_context_report", "context": {"bundle_id": "com.apple.Safari"}}),
        json!({"type": "screen_context_report", "context": {"category": "browser"}}),
        json!({"type": "screen_context_report", "context": {"category": "browser", "idle_s": -1}}),
        // No title, no text: a field the feed never carries is refused, not dropped.
        json!({"type": "screen_context_report", "context": {"category": "browser", "idle_s": 1,
            "title": "Inbox"}}),
    ] {
        assert!(
            serde_json::from_value::<ClientControl>(partial.clone()).is_err(),
            "{partial}"
        );
    }
}

#[test]
fn the_category_words_are_closed_and_a_newer_one_still_reads() {
    for word in ["editor", "browser", "terminal", "chat", "media", "other"] {
        let category = AdminScreenCategory::parse(word).expect(word);
        assert_eq!(category.as_str(), Some(word));
    }
    assert_eq!(AdminScreenCategory::parse("design"), None);
    assert_eq!(AdminScreenCategory::parse("unknown"), None);
    let newer: AdminScreenContext = serde_json::from_value(json!({
        "bundle_id": "com.figma.Desktop", "category": "design", "idle_s": 2,
        "attached_at_ms": 7}))
    .unwrap();
    assert_eq!(newer.category, AdminScreenCategory::Unknown);
    assert_eq!(newer.category.as_str(), None);
}

#[test]
fn the_admin_row_carries_the_last_attached_context_and_an_older_row_reads() {
    let row = AdminScreenContext {
        bundle_id: Some("com.apple.Safari".into()),
        category: AdminScreenCategory::Browser,
        idle_s: 12,
        attached_at_ms: 1_792_300_000_000,
    };
    let wire = serde_json::to_value(&row).unwrap();
    assert_eq!(
        wire,
        json!({"bundle_id": "com.apple.Safari", "category": "browser", "idle_s": 12,
            "attached_at_ms": 1_792_300_000_000_u64})
    );
    let session: AdminPresentationSession = serde_json::from_value(json!({
        "session_id": "s", "connection_id": "c", "observation_generation": "1",
        "phase": "unknown", "speech_owner": "none", "listener_state": "unknown",
        "avatar_actions": [],
        "screen_context": wire,
    }))
    .unwrap();
    assert_eq!(session.screen_context, Some(row));
    let older: AdminPresentationSession = serde_json::from_value(json!({
        "session_id": "s", "connection_id": "c", "observation_generation": "1",
        "phase": "unknown", "speech_owner": "none", "listener_state": "unknown",
        "avatar_actions": [],
    }))
    .unwrap();
    assert_eq!(older.screen_context, None);
    assert!(serde_json::to_value(&older)
        .unwrap()
        .get("screen_context")
        .is_none());
}
