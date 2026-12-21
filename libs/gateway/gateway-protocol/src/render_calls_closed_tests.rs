//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

/// The Render card's count of `pi_show_render`
/// calls closed with no result rides at the end of the Admin row; an
/// older row (no count) parses and a row without one omits it.
#[test]
fn the_render_row_appends_the_calls_closed() {
    let routing = AdminRenderRouting {
        calls_closed: Some(AdminRenderCallsClosed {
            turn_end: 2,
            turn_cut: 1,
            last_at_ms: 1_760_000_000_000,
        }),
        ..AdminRenderRouting::default()
    };
    let wire = serde_json::to_value(&routing).unwrap();
    assert_eq!(
        wire["calls_closed"],
        json!({"turn_end": 2, "turn_cut": 1, "last_at_ms": 1_760_000_000_000_u64})
    );
    assert_eq!(
        serde_json::from_value::<AdminRenderRouting>(wire).unwrap(),
        routing
    );
    let older: AdminRenderRouting =
        serde_json::from_value(json!({"kinds": [], "sent": 0, "dropped": 0})).unwrap();
    assert_eq!(older.calls_closed, None);
    assert!(serde_json::to_value(&older)
        .unwrap()
        .get("calls_closed")
        .is_none());
}
