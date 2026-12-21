//! The brain model a session is pinned to, as its Admin row shows it: the model, who set it,
//! and the one a spoken "switch back" returns to.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The longest model label the row carries (`provider/id`; pi's labels are far shorter).
pub const ADMIN_SESSION_MODEL_MAX_CHARS: usize = 128;

/// The words [`AdminSessionModel::source`] takes. A newer gateway's word keeps the snapshot (the readers show it
/// as given).
pub const ADMIN_SESSION_MODEL_SOURCES: [&str; 6] = [
    "frontend",
    "loadout",
    "pi-default",
    "switch",
    "voice",
    "failover",
];

/// The session's brain model on its Admin row. `current` is the pinned model (absent: pi's own
/// default, no `--model`); `source` says who set it: at bind the frontend's echo, the loadout's `[pi] model` or pi's
/// default; later a frontend `switch_model` (`switch`), the spoken verb (`voice`, its "switch back" included) or a
/// provider failover (`failover`). A switch the gateway commits sends `model_changed`, which the frontend echoes on
/// its next `start_session`, so the pin outlives a reconnect; a failover's is `sticky: false` and is not echoed. `previous` is the model the last switch left (what
/// "switch back" returns to); `changed_at_ms` when that switch committed (Unix ms).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSessionModel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub current: Option<String>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub previous: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub changed_at_ms: Option<u64>,
    /// The loadout's `[pi] failover` chain, in order; absent without one (and from an older
    /// gateway).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub failover: Option<Vec<String>>,
    /// The providers that refused this session for quota or credit, skipped until the return to the primary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub quota_refused: Option<Vec<String>>,
    /// After a failover, the model the session goes back to (the one that failed) and when the next turn
    /// tries it first (Unix ms: the provider's reset hint, else the loadout's cool-off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub returns_to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable, type = "number")]
    pub returns_at_ms: Option<u64>,
}

/// The most entries [`AdminSessionModel::failover`] and [`AdminSessionModel::quota_refused`] carry.
pub const ADMIN_SESSION_MODEL_MAX_LIST: usize = 8;

/// Why a row's model is out of bounds, or `None`: a label is 1 to [`ADMIN_SESSION_MODEL_MAX_CHARS`] printable
/// characters, and the source a lowercase word (`a-z`, `-`, `_`, at most 32).
pub fn session_model_reason(model: &AdminSessionModel) -> Option<&'static str> {
    let bad_label = |label: &str| {
        label.trim().is_empty()
            || label.chars().count() > ADMIN_SESSION_MODEL_MAX_CHARS
            || label.chars().any(char::is_control)
    };
    let bad_list = |list: &Option<Vec<String>>| {
        list.as_ref().is_some_and(|list| {
            list.len() > ADMIN_SESSION_MODEL_MAX_LIST || list.iter().any(|label| bad_label(label))
        })
    };
    if model.current.as_deref().is_some_and(bad_label)
        || model.previous.as_deref().is_some_and(bad_label)
        || model.returns_to.as_deref().is_some_and(bad_label)
        || bad_list(&model.failover)
        || bad_list(&model.quota_refused)
    {
        Some("bad_label")
    } else if model.source.is_empty()
        || model.source.len() > 32
        || !model
            .source
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || matches!(byte, b'-' | b'_'))
    {
        Some("bad_source")
    } else if model.changed_at_ms == Some(0) || model.returns_at_ms == Some(0) {
        Some("bad_time")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(current: Option<&str>, source: &str) -> AdminSessionModel {
        AdminSessionModel {
            current: current.map(str::to_string),
            source: source.to_string(),
            ..Default::default()
        }
    }

    /// The failover chain, the quota-refused providers and the return ride the same row, bounded like its
    /// labels, and stay off the wire when absent.
    #[test]
    fn the_failover_chain_and_quota_refusals_ride_the_row() {
        let mut model = row(Some("anthropic/claude-sonnet-5-5"), "failover");
        model.previous = Some("openai-codex/gpt-6-luna".into());
        model.failover = Some(vec!["anthropic/claude-sonnet-5-5".into()]);
        model.quota_refused = Some(vec!["openai-codex".into()]);
        model.returns_to = Some("openai-codex/gpt-6-luna".into());
        model.returns_at_ms = Some(1_765_700_000_000);
        assert_eq!(session_model_reason(&model), None);
        let wire = serde_json::to_value(&model).unwrap();
        assert_eq!(
            wire["failover"],
            serde_json::json!(["anthropic/claude-sonnet-5-5"])
        );
        assert_eq!(wire["quota_refused"], serde_json::json!(["openai-codex"]));
        assert_eq!(
            wire["returns_at_ms"],
            serde_json::json!(1_765_700_000_000_u64)
        );
        let back: AdminSessionModel = serde_json::from_value(wire).unwrap();
        assert_eq!(back, model);
        // An older gateway's row reads as no chain.
        let old: AdminSessionModel =
            serde_json::from_value(serde_json::json!({"source": "loadout"})).unwrap();
        assert_eq!(old.failover, None);
        let mut long = model.clone();
        long.failover = Some(vec!["a/b".into(); ADMIN_SESSION_MODEL_MAX_LIST + 1]);
        assert_eq!(session_model_reason(&long), Some("bad_label"));
        let mut blank = model.clone();
        blank.quota_refused = Some(vec![" ".into()]);
        assert_eq!(session_model_reason(&blank), Some("bad_label"));
        let mut zero = model;
        zero.returns_at_ms = Some(0);
        assert_eq!(session_model_reason(&zero), Some("bad_time"));
    }

    /// A failover's `model_changed` says `sticky: false`; every other one is as before on the wire, and an
    /// older gateway's frame (no field) reads as sticky.
    #[test]
    fn a_failovers_model_changed_is_not_sticky() {
        let moved = crate::ServerEvent::ModelChanged {
            model: "anthropic/claude-sonnet-5-5".into(),
            sticky: Some(false),
        };
        assert_eq!(
            serde_json::to_value(&moved).unwrap(),
            serde_json::json!({"type": "model_changed", "model": "anthropic/claude-sonnet-5-5", "sticky": false})
        );
        let chosen = crate::ServerEvent::ModelChanged {
            model: "openai-codex/gpt-6-luna".into(),
            sticky: None,
        };
        assert_eq!(
            serde_json::to_value(&chosen).unwrap(),
            serde_json::json!({"type": "model_changed", "model": "openai-codex/gpt-6-luna"})
        );
        let old: crate::ServerEvent = serde_json::from_value(
            serde_json::json!({"type": "model_changed", "model": "openai-codex/gpt-6-luna"}),
        )
        .unwrap();
        assert_eq!(old, chosen);
    }

    #[test]
    fn the_row_is_bounded_and_absent_fields_stay_off_the_wire() {
        assert_eq!(
            session_model_reason(&row(Some("openai-codex/gpt-5.6-luna"), "voice")),
            None
        );
        assert_eq!(session_model_reason(&row(None, "pi-default")), None);
        for source in ADMIN_SESSION_MODEL_SOURCES {
            assert_eq!(session_model_reason(&row(None, source)), None, "{source}");
        }
        assert_eq!(
            session_model_reason(&row(Some(" "), "voice")),
            Some("bad_label")
        );
        assert_eq!(
            session_model_reason(&row(Some(&"m".repeat(129)), "voice")),
            Some("bad_label")
        );
        assert_eq!(
            session_model_reason(&row(Some("a\nb"), "voice")),
            Some("bad_label")
        );
        assert_eq!(
            session_model_reason(&row(None, "Voice!")),
            Some("bad_source")
        );
        let mut zero = row(None, "voice");
        zero.changed_at_ms = Some(0);
        assert_eq!(session_model_reason(&zero), Some("bad_time"));
        let wire = serde_json::to_value(row(None, "loadout")).unwrap();
        assert_eq!(wire, serde_json::json!({"source": "loadout"}));
        assert!(!wire.to_string().contains("token"));
    }
}
