//! A phone's registration with the hosted wake relay, carried by its gateway.
//!
//! The phone tells the relay which gateways may wake it (`docs/contracts/reach-wake-relay.v1.md`, "Registration").
//! It has no HTTP client and does not know where the relay is, so it hands each message it signed to a gateway it is
//! linked to with `wake_relay`, and the gateway posts it to its configured relay and answers `wake_relay_answer`.
//! The gateway cannot change the message (the phone's reach key signed it) and forwards nothing that is not one.
//!
//! Additive within protocol 5 behind the hello feature [`WAKE_RELAY_FEATURE`].

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The feature that says this gateway takes `wake_relay` and answers `wake_relay_answer`.
pub const WAKE_RELAY_FEATURE: &str = "wake_relay";

/// Which of the relay's two registration requests a message is.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WakeRelayStep {
    /// Ask for a one-time code at the app's notification token (`POST /v1/prove`).
    Prove,
    /// Return the code and list the gateways that may wake the phone (`POST /v1/bind`).
    Bind,
}

/// A signed registration message: the relay request's JSON, as the phone made it. It names push tokens, so it is
/// never in diagnostics.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
#[ts(export)]
pub struct WakeRelayBody(pub String);

impl fmt::Debug for WakeRelayBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WakeRelayBody([REDACTED])")
    }
}

/// The `wake_relay` client control's body (`ClientControl::WakeRelay`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct WakeRelayForward {
    /// The client's id for this message, echoed in the answer (at most 64 characters are kept).
    pub id: String,
    pub step: WakeRelayStep,
    /// At most 4,096 bytes.
    pub body: WakeRelayBody,
}

/// The `wake_relay_answer` server event's body (`ServerEvent::WakeRelayAnswer`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct WakeRelayAnswer {
    pub id: String,
    pub step: WakeRelayStep,
    /// The relay's HTTP status (200: taken). 0: the gateway did not ask the relay, or the relay did not answer.
    pub status: u16,
    /// The relay's closed word (`bad_proof`, `not_proven`, `token_held`, ...), or with status 0 the gateway's
    /// (`relay_off`, `bad_request`, `too_large`, `busy`, `connect_failed`, `timed_out`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{ClientControl, ServerEvent};

    #[test]
    fn the_control_and_its_answer_round_trip_and_the_body_is_never_printed() {
        let control = ClientControl::WakeRelay(WakeRelayForward {
            id: "r1".into(),
            step: WakeRelayStep::Bind,
            body: WakeRelayBody(r#"{"v":1,"token":"abab"}"#.into()),
        });
        let wire = serde_json::to_value(&control).unwrap();
        assert_eq!(
            wire,
            json!({"type": "wake_relay", "id": "r1", "step": "bind", "body": "{\"v\":1,\"token\":\"abab\"}"})
        );
        assert_eq!(
            serde_json::from_value::<ClientControl>(wire).unwrap(),
            control
        );
        assert!(!format!("{control:?}").contains("abab"));

        let answer = ServerEvent::WakeRelayAnswer(WakeRelayAnswer {
            id: "r1".into(),
            step: WakeRelayStep::Prove,
            status: 403,
            reason: Some("not_proven".into()),
        });
        let wire = serde_json::to_value(&answer).unwrap();
        assert_eq!(
            wire,
            json!({"type": "wake_relay_answer", "id": "r1", "step": "prove", "status": 403, "reason": "not_proven"})
        );
        assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), answer);
        let taken = json!({"type": "wake_relay_answer", "id": "r2", "step": "bind", "status": 200});
        assert!(serde_json::from_value::<ServerEvent>(taken).is_ok());
        assert!(serde_json::from_value::<ClientControl>(
            json!({"type": "wake_relay", "id": "x", "step": "wake", "body": ""})
        )
        .is_err());
    }
}
