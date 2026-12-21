//! The gateway's follow-up window, told to the client. After the reply to a request has played out the
//! gateway opens a window in which the operator's next words commit without the wake (`[invocation]
//! follow_up_window_ms`, the longer `QUESTION_FOLLOW_UP_WINDOW` when the reply asked a question). A client that keeps
//! its microphone open for that window (the phone's hands-free follow-up) used to guess its length and wait out a
//! timer for words the gateway had already refused. `follow_up` says both: `opened` with the window's length, one
//! number from one place, and `refused` with the closed reason when the window heard words and did not take them.
//! `taken` says the window's words were taken, at the take: the reply's own first text (`turn_started`)
//! comes only once the brain answers, seconds later, and a client waiting for it gave up first.
//!
//! Additive within protocol 5: a client that does not know the type ignores it. No transcript rides it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// What happened to the follow-up window. Closed.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FollowUpVerdict {
    /// The window opened for `open_ms`.
    Opened,
    /// The window heard words and did not take them (`reason`).
    Refused,
    /// The window's words were taken (sent at the take, before the reply's first text).
    Taken,
}

/// The `follow_up` server event's body (`ServerEvent::FollowUp`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct FollowUpEvent {
    pub verdict: FollowUpVerdict,
    /// On `opened`: how long the window stays open, in ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub open_ms: Option<u64>,
    /// On `refused`: the gateway's closed reason word (`decision_gate`, `self_heard`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ServerEvent;

    #[test]
    fn the_follow_up_event_is_one_flat_frame_both_ways() {
        let opened = ServerEvent::FollowUp(FollowUpEvent {
            verdict: FollowUpVerdict::Opened,
            open_ms: Some(8_000),
            reason: None,
        });
        let wire = serde_json::to_value(&opened).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({"type": "follow_up", "verdict": "opened", "open_ms": 8000})
        );
        assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), opened);
        let refused: ServerEvent = serde_json::from_str(
            r#"{"type":"follow_up","verdict":"refused","reason":"decision_gate"}"#,
        )
        .unwrap();
        assert_eq!(
            refused,
            ServerEvent::FollowUp(FollowUpEvent {
                verdict: FollowUpVerdict::Refused,
                open_ms: None,
                reason: Some("decision_gate".to_string()),
            })
        );
        // the window's words were taken, said at the take (the reply's own first text comes
        // only after the brain answers: 3.7-12 s later on the device, and the phone gave up before it).
        let taken = ServerEvent::FollowUp(FollowUpEvent {
            verdict: FollowUpVerdict::Taken,
            open_ms: None,
            reason: None,
        });
        let wire = serde_json::to_value(&taken).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({"type": "follow_up", "verdict": "taken"})
        );
        assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), taken);
        assert!(
            serde_json::from_str::<ServerEvent>(r#"{"type":"follow_up","verdict":"lapsed"}"#)
                .is_err()
        );
    }
}
