//! The `motion_plan_switch` frame and the Admin row's
//! `motion_plan_state`, appended within protocol 5.

use super::*;
use serde_json::json;

#[test]
fn the_motion_plan_switch_frame_round_trips_and_needs_its_position() {
    for on in [true, false] {
        let frame = ClientControl::MotionPlanSwitch { on };
        let wire = serde_json::to_value(&frame).unwrap();
        assert_eq!(wire, json!({"type": "motion_plan_switch", "on": on}));
        assert_eq!(
            serde_json::from_value::<ClientControl>(wire).unwrap(),
            frame
        );
    }
    for partial in [
        json!({"type": "motion_plan_switch"}),
        json!({"type": "motion_plan_switch", "on": "off"}),
    ] {
        assert!(serde_json::from_value::<ClientControl>(partial).is_err());
    }
}

#[test]
fn the_admin_row_names_which_switch_turned_the_plan_off() {
    assert_eq!(
        AdminMotionPlanState::of(true, true),
        AdminMotionPlanState::On
    );
    assert_eq!(
        AdminMotionPlanState::of(true, false),
        AdminMotionPlanState::OffBySwitch
    );
    // The station's config is the ceiling: the switch cannot turn it on.
    assert_eq!(
        AdminMotionPlanState::of(false, true),
        AdminMotionPlanState::OffByConfig
    );
    assert_eq!(
        AdminMotionPlanState::of(false, false),
        AdminMotionPlanState::OffByConfig
    );
    let routing = AdminAvatarRouting {
        motion_plan_state: Some(AdminMotionPlanState::OffBySwitch),
        ..AdminAvatarRouting::default()
    };
    let wire = serde_json::to_value(&routing).unwrap();
    assert_eq!(wire["motion_plan_state"], "off_by_switch");
    assert_eq!(
        serde_json::from_value::<AdminAvatarRouting>(wire).unwrap(),
        routing
    );
    // An older gateway's row has no state; a newer word still reads.
    let old: AdminAvatarRouting =
        serde_json::from_value(json!({"routed": 1, "refused": 0})).unwrap();
    assert_eq!(old.motion_plan_state, None);
    let newer: AdminAvatarRouting = serde_json::from_value(
        json!({"routed": 1, "refused": 0, "motion_plan_state": "off_by_schedule"}),
    )
    .unwrap();
    assert_eq!(newer.motion_plan_state, Some(AdminMotionPlanState::Unknown));
    assert_eq!(AdminMotionPlanState::Unknown.as_str(), None);
    for state in [
        AdminMotionPlanState::On,
        AdminMotionPlanState::OffBySwitch,
        AdminMotionPlanState::OffByConfig,
    ] {
        assert_eq!(
            serde_json::to_value(state).unwrap(),
            json!(state.as_str().unwrap())
        );
    }
}
