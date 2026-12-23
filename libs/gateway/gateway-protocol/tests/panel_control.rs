//! See docs/contracts/frontend.v5.md "panel_control": the brain shows, hides or closes the
//! conversation panel on the frontend that asked, appended within protocol 5. Two closed words and nothing else.

use serde_json::json;
use vulpine_protocol::{PanelControlOp, PanelControlPanel, ServerEvent};

#[test]
fn director_reply_guide_has_no_arguments_and_a_separate_capability() {
    let event = ServerEvent::PanelControl {
        panel: PanelControlPanel::ReplyGuide,
        op: PanelControlOp::Show,
    };
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(
        wire,
        json!({"type":"panel_control","panel":"reply_guide","op":"show"})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
    assert_eq!(vulpine_protocol::REPLY_GUIDE_FEATURE, "reply_guide");
    assert_ne!(
        vulpine_protocol::REPLY_GUIDE_FEATURE,
        vulpine_protocol::PANEL_CONTROL_FEATURE
    );
}

#[test]
fn the_panel_control_event_round_trips_with_closed_words() {
    for (op, word) in [
        (PanelControlOp::Show, "show"),
        (PanelControlOp::Hide, "hide"),
        (PanelControlOp::Close, "close"),
    ] {
        let event = ServerEvent::PanelControl {
            panel: PanelControlPanel::Conversation,
            op,
        };
        let wire = serde_json::to_value(&event).unwrap();
        assert_eq!(
            wire,
            json!({ "type": "panel_control", "panel": "conversation", "op": word })
        );
        assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);
    }
}

#[test]
fn an_open_or_partial_panel_control_is_refused() {
    for bad in [
        json!({"type": "panel_control"}),
        json!({"type": "panel_control", "panel": "conversation"}),
        json!({"type": "panel_control", "panel": "conversation", "op": "toggle"}),
        json!({"type": "panel_control", "panel": "settings", "op": "show"}),
    ] {
        assert!(serde_json::from_value::<ServerEvent>(bad).is_err());
    }
}
