//! (plan): gateway ops in the Admin protocol. The Controls page's new presses: restart the
//! gateway, switch a hardpoint's implementation, reconnect the brain or retire a pooled pi, restart a supervised
//! adapter or reset its backoff; plus the admin relay's `service` frame for Stop and Start (the gateway's launchd label
//! only), which never travels the gateway's own socket.
//!
//! Every op is two requests (plan, confirm, receipt; its addendum of 2026-11-07 names the risk classes): a
//! `plan` that changes nothing and answers the words the confirm card shows with a one-use `plan_id`, then an `apply`
//! naming that id within [`ADMIN_OP_PLAN_TTL_MS`]. The gateway refuses either while a roll holds it, and refuses an R2
//! or R3 op unless its `[admin] controls = "all"`. Every outcome, refusals included, is also a durable `admin_write`
//! row on the gateway's event timeline (words only, never a value of a secret-shaped key).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// How long a plan's id may be applied.
pub const ADMIN_OP_PLAN_TTL_MS: u64 = 60_000;
/// The most plan lines one answer carries, and the longest line.
pub const ADMIN_OP_MAX_LINES: usize = 12;
pub const ADMIN_OP_MAX_LINE_CHARS: usize = 200;
/// The longest name (a slot, an implementation id, an adapter) an op names.
pub const ADMIN_OP_MAX_NAME: usize = 64;

/// Addendum (2026-11-07): what pressing a control can do to the house.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminOpRisk {
    /// Reversible, touches no session.
    R0,
    /// Takes effect on the next turn or session; no session dropped.
    R1,
    /// Drops or rebinds live sessions.
    R2,
    /// Leaves the gateway down.
    R3,
}

impl AdminOpRisk {
    /// R2 and R3 are behind the gateway's `[admin] controls = "all"`.
    pub fn needs_all_controls(self) -> bool {
        matches!(self, Self::R2 | Self::R3)
    }
}

/// Which half of an op a request is.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "stage", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminOpStage {
    /// Change nothing; answer the confirm card's words and a plan id.
    Plan,
    /// Do it, bound to a plan this gateway answered within the last 60 s for the same op.
    Apply { plan_id: String },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminGatewayOp {
    /// Drain the sessions, answer, and exit for launchd's KeepAlive to start the gateway again (R2).
    Restart,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminBrainOp {
    /// Close the brain link so the next turn opens a fresh one (R1).
    Reconnect,
    /// Retire a pooled pi; its context goes with it (R2).
    RetirePi,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminSupervisionOp {
    /// Stop the adapter's process now and start it again at once (R1).
    Restart,
    /// Forget its failure window, so a `down` adapter is tried on the next call (R1).
    ResetBackoff,
}

/// The admin relay's `service` frame (and the Admin's local launchctl when it runs on the gateway's host).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminServiceOp {
    /// Leave the gateway down (R3): launchd's job is booted out, so KeepAlive does not bring it back.
    Stop,
    /// Bring it up again (R1).
    Start,
    /// Whether launchd has the job loaded and running (read-only).
    Status,
}

impl AdminServiceOp {
    pub fn word(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Start => "start",
            Self::Status => "status",
        }
    }

    pub fn risk(self) -> AdminOpRisk {
        match self {
            Self::Stop => AdminOpRisk::R3,
            Self::Start => AdminOpRisk::R1,
            Self::Status => AdminOpRisk::R0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminOpOutcome {
    /// A plan: nothing changed; `plan_id` and `expires_at_ms` say how to apply it.
    Planned,
    /// The apply ran; `receipt` says what happened.
    Applied,
    /// Nothing changed; `reason` says why in a closed word.
    Refused,
}

/// The answer to every gateway op, plan or apply.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminOpAnswer {
    pub protocol_version: u32,
    /// The op, a closed word: `gateway_restart`, `hardpoint_set`, `brain_reconnect`, `brain_retire_pi`,
    /// `adapter_restart`, `adapter_reset_backoff`.
    pub command: String,
    /// What it acts on, by name: the slot and implementation (`tts → wyoming-kokoro`), the adapter, the owner label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub target: Option<String>,
    pub risk: AdminOpRisk,
    pub outcome: AdminOpOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub plan_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub expires_at_ms: Option<AdminDecimalU64>,
    /// The confirm card's words: what happens, what drops, how to undo it. At most 12 lines of 200 characters.
    pub lines: Vec<String>,
    /// For `refused`, a closed word: `roll_in_progress`, `controls_off`, `unknown_plan`, `plan_expired`,
    /// `plan_mismatch`, `unknown_slot`, `unknown_adapter`, `qualification_failed`, `config_writes_off`,
    /// `supervision_off`, `no_brain`, `not_available`, `owner_local_only`, `bad_request`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// For `applied`, the receipt row's words (`restart · draining`, `homectl restarted`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub receipt: Option<String>,
    /// The op's own wall time (the plan's probe, or the apply).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ms: Option<u32>,
}

/// The closed command words.
pub const ADMIN_OP_COMMANDS: [&str; 11] = [
    "gateway_restart",
    "hardpoint_set",
    "brain_reconnect",
    "brain_retire_pi",
    "adapter_restart",
    "adapter_reset_backoff",
    "satellite_mute",
    "satellite_unmute",
    "satellite_off",
    "satellite_on",
    "satellite_volume",
];

/// The closed refusal words.
pub const ADMIN_OP_REASONS: [&str; 15] = [
    "roll_in_progress",
    "controls_off",
    "unknown_plan",
    "plan_expired",
    "plan_mismatch",
    "unknown_slot",
    "unknown_adapter",
    "qualification_failed",
    "config_writes_off",
    "supervision_off",
    "no_brain",
    "not_available",
    "owner_local_only",
    "bad_request",
    "unknown_satellite",
];

/// A satellite's two switches, pressed
/// from the Admin by the satellite's id (the room it declared at `hello`). Both survive a gateway restart and a radio
/// rotation (the gateway keeps them in `<state>/satellite-switches.json`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AdminSatelliteOp {
    /// Its mic hears nothing: the gateway drops its audio at admission and, under the bridge's `--controls gateway`,
    /// sets the device's own Mute switch (`satellite_state {muted}`). Replies still play on it (R0).
    Mute,
    /// The mic again (R0).
    Unmute,
    /// The gateway ignores it: its `hello` is refused `satellite_off`, a bound session is closed with that word, and
    /// nothing (no wake, no turn, no reply, no notice) is routed to it until On (R1: one device, the one named).
    Off,
    /// Admitted again at its next `hello` (R1).
    On,
    /// The satellite's room volume up one dial click (3 points), held at the room's `max_volume`
    /// (R0). Every satellite in the room (`satellite_state`) and the next room speak there (`--volume`) follow.
    Louder,
    /// The room volume down one dial click, to 0 at the least (R0).
    Softer,
    /// The room volume set to this (roomctl's 0-100 scale), held at the room's `max_volume` (R0).
    Volume(u8),
}

impl AdminSatelliteOp {
    /// The op's command word in [`ADMIN_OP_COMMANDS`].
    pub fn command(self) -> &'static str {
        match self {
            Self::Mute => "satellite_mute",
            Self::Unmute => "satellite_unmute",
            Self::Off => "satellite_off",
            Self::On => "satellite_on",
            Self::Louder | Self::Softer | Self::Volume(_) => "satellite_volume",
        }
    }

    pub fn risk(self) -> AdminOpRisk {
        match self {
            Self::Mute | Self::Unmute | Self::Louder | Self::Softer | Self::Volume(_) => {
                AdminOpRisk::R0
            }
            Self::Off | Self::On => AdminOpRisk::R1,
        }
    }

    /// A volume op (`Louder`, `Softer`, `Volume`), which acts on the satellite's room, not its switches.
    pub fn is_volume(self) -> bool {
        matches!(self, Self::Louder | Self::Softer | Self::Volume(_))
    }
}

/// The most satellites one presentation answer lists.
pub const ADMIN_SATELLITES_MAX: usize = 32;

/// One satellite the gateway knows (bound since it started, or switched and kept), with its two switches.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminSatelliteSwitch {
    /// Its id: the room it declared (`living-room`); what [`AdminSatelliteOp`] names.
    pub satellite: String,
    /// What it is, in a word for a menu (`puck`, `stack-chan`, `satellite`).
    pub label: String,
    pub muted: bool,
    pub off: bool,
    /// Its room's volume now (roomctl's scale), what the dial and the Admin move; absent when the
    /// gateway runs no room speakers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub volume: Option<u8>,
    /// The top of that volume, the room row's `max_volume` in roomctl's rooms file (50 when it names none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_volume: Option<u8>,
}

fn op_text_unsafe(text: &str) -> bool {
    text.chars().any(|ch| {
        ch.is_control()
            || matches!(
                ch,
                '\u{0080}'..='\u{009F}'
                    | '\u{2028}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '\u{FEFF}'
            )
    })
}

/// Whether `name` may be named by an op: 1 to 64 of `[a-z0-9._-]`, no leading `.` or `..`.
pub fn admin_op_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= ADMIN_OP_MAX_NAME
        && !name.starts_with('.')
        && !name.contains("..")
        && name.bytes().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
        })
}

/// A plan id: 1 to 64 of `[A-Za-z0-9-]`.
pub fn admin_op_plan_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// The answer's bounds, as the Admin and the response validator hold them. `Err` names the field.
pub fn validate_admin_op_answer(answer: &AdminOpAnswer) -> Result<(), &'static str> {
    if !ADMIN_OP_COMMANDS.contains(&answer.command.as_str()) {
        return Err("command");
    }
    if let Some(target) = answer.target.as_deref() {
        if target.is_empty() || target.chars().count() > 160 || op_text_unsafe(target) {
            return Err("target");
        }
        if answer.command == "hardpoint_set" {
            if target.contains("..") || target.contains('/') || target.contains('\\') {
                return Err("target");
            }
            if let Some((slot, implementation)) = target
                .split_once(" \u{2192} ")
                .or_else(|| target.split_once(" -> "))
            {
                if !crate::hardpoint_name_ok(slot) || !crate::hardpoint_name_ok(implementation) {
                    return Err("target");
                }
            }
        }
    }
    if answer
        .plan_id
        .as_deref()
        .is_some_and(|id| !admin_op_plan_id_ok(id))
    {
        return Err("plan_id");
    }
    if answer.lines.len() > ADMIN_OP_MAX_LINES
        || answer
            .lines
            .iter()
            .any(|line| line.chars().count() > ADMIN_OP_MAX_LINE_CHARS || op_text_unsafe(line))
    {
        return Err("lines");
    }
    if answer.receipt.as_deref().is_some_and(|receipt| {
        receipt.is_empty()
            || receipt.chars().count() > ADMIN_OP_MAX_LINE_CHARS
            || op_text_unsafe(receipt)
    }) {
        return Err("receipt");
    }
    match answer.outcome {
        AdminOpOutcome::Planned => {
            if !answer.plan_id.as_deref().is_some_and(admin_op_plan_id_ok)
                || answer.expires_at_ms.is_none_or(|ms| ms.get() == 0)
                || answer.reason.is_some()
            {
                return Err("planned");
            }
        }
        AdminOpOutcome::Applied => {
            if answer.reason.is_some() || answer.receipt.is_none() {
                return Err("applied");
            }
        }
        AdminOpOutcome::Refused => {
            if !answer
                .reason
                .as_deref()
                .is_some_and(|reason| ADMIN_OP_REASONS.contains(&reason))
            {
                return Err("reason");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned() -> AdminOpAnswer {
        AdminOpAnswer {
            protocol_version: crate::ADMIN_PROTOCOL_VERSION,
            command: "gateway_restart".into(),
            target: None,
            risk: AdminOpRisk::R2,
            outcome: AdminOpOutcome::Planned,
            plan_id: Some("op-1".into()),
            expires_at_ms: Some(60_000.into()),
            lines: vec!["1 live session drops and rebinds".into()],
            reason: None,
            receipt: None,
            ms: Some(0),
        }
    }

    #[test]
    fn the_wire_shapes_are_tagged_snake_case() {
        let request = crate::AdminRequest::GatewayOp {
            op: AdminGatewayOp::Restart,
            stage: AdminOpStage::Apply {
                plan_id: "op-7".into(),
            },
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            serde_json::json!({"type": "gateway_op", "op": "restart", "stage": {"stage": "apply", "plan_id": "op-7"}})
        );
        let plan: crate::AdminRequest = serde_json::from_value(serde_json::json!({
            "type": "supervision_op", "adapter": "homectl", "op": "reset_backoff", "stage": {"stage": "plan"}
        }))
        .unwrap();
        assert_eq!(
            plan,
            crate::AdminRequest::SupervisionOp {
                adapter: "homectl".into(),
                op: AdminSupervisionOp::ResetBackoff,
                stage: AdminOpStage::Plan,
            }
        );
        assert_eq!(
            serde_json::to_value(AdminOpRisk::R3).unwrap(),
            serde_json::json!("r3")
        );
    }

    #[test]
    fn an_answer_is_held_to_its_outcome() {
        assert_eq!(validate_admin_op_answer(&planned()), Ok(()));
        let mut answer = planned();
        answer.plan_id = None;
        assert_eq!(validate_admin_op_answer(&answer), Err("planned"));
        let mut answer = planned();
        answer.outcome = AdminOpOutcome::Refused;
        answer.reason = Some("because".into());
        assert_eq!(validate_admin_op_answer(&answer), Err("reason"));
        answer.reason = Some("roll_in_progress".into());
        assert_eq!(validate_admin_op_answer(&answer), Ok(()));
        let mut answer = planned();
        answer.outcome = AdminOpOutcome::Applied;
        assert_eq!(validate_admin_op_answer(&answer), Err("applied"));
        answer.receipt = Some("restart · draining".into());
        assert_eq!(validate_admin_op_answer(&answer), Ok(()));
        answer.lines = vec!["x".into(); 13];
        assert_eq!(validate_admin_op_answer(&answer), Err("lines"));
        let mut answer = planned();
        answer.command = "rm_rf".into();
        assert_eq!(validate_admin_op_answer(&answer), Err("command"));
    }

    #[test]
    fn names_and_plan_ids_are_closed_shapes() {
        assert!(admin_op_name_ok("wyoming-kokoro"));
        assert!(admin_op_name_ok("tts"));
        assert!(!admin_op_name_ok(""));
        assert!(!admin_op_name_ok("../etc"));
        assert!(!admin_op_name_ok(".."));
        assert!(!admin_op_name_ok("."));
        assert!(!admin_op_name_ok(".hidden"));
        assert!(!admin_op_name_ok("a..b"));
        assert!(!admin_op_name_ok("Homectl"));
        assert!(!admin_op_name_ok(&"a".repeat(65)));
        assert!(admin_op_plan_id_ok("op-0f3a"));
        assert!(!admin_op_plan_id_ok("op 1"));
        assert!(AdminOpRisk::R2.needs_all_controls() && AdminOpRisk::R3.needs_all_controls());
        assert!(!AdminOpRisk::R1.needs_all_controls());
        assert_eq!(AdminServiceOp::Stop.risk(), AdminOpRisk::R3);

        let mut bad_bidi = planned();
        bad_bidi.lines = vec!["safe\u{202E}evil".into()];
        assert_eq!(validate_admin_op_answer(&bad_bidi), Err("lines"));
        let mut bad_target = planned();
        bad_target.command = "hardpoint_set".into();
        bad_target.target = Some("tts \u{2192} ../escape".into());
        assert_eq!(validate_admin_op_answer(&bad_target), Err("target"));
        let mut bad_plan = planned();
        bad_plan.outcome = AdminOpOutcome::Refused;
        bad_plan.reason = Some("bad_request".into());
        bad_plan.plan_id = Some("bad plan!".into());
        assert_eq!(validate_admin_op_answer(&bad_plan), Err("plan_id"));
        let mut zero_exp = planned();
        zero_exp.expires_at_ms = Some(0_u64.into());
        assert_eq!(validate_admin_op_answer(&zero_exp), Err("planned"));
    }

    #[test]
    fn a_satellite_op_is_named_by_its_room_and_its_words_are_closed() {
        let request: crate::AdminRequest = serde_json::from_value(serde_json::json!({
            "type": "satellite_op", "satellite": "living-room", "op": "off", "stage": {"stage": "plan"}
        }))
        .unwrap();
        assert_eq!(
            request,
            crate::AdminRequest::SatelliteOp {
                satellite: "living-room".into(),
                op: AdminSatelliteOp::Off,
                stage: AdminOpStage::Plan,
            }
        );
        for op in [
            AdminSatelliteOp::Mute,
            AdminSatelliteOp::Unmute,
            AdminSatelliteOp::Off,
            AdminSatelliteOp::On,
            AdminSatelliteOp::Louder,
            AdminSatelliteOp::Softer,
            AdminSatelliteOp::Volume(30),
        ] {
            assert!(ADMIN_OP_COMMANDS.contains(&op.command()));
            assert!(
                !op.risk().needs_all_controls(),
                "{op:?} works without controls = all"
            );
        }
        assert!(ADMIN_OP_REASONS.contains(&"unknown_satellite"));
        let switch = AdminSatelliteSwitch {
            satellite: "living-room".into(),
            label: "puck".into(),
            muted: true,
            off: false,
            volume: None,
            max_volume: None,
        };
        assert_eq!(
            serde_json::to_value(&switch).unwrap(),
            serde_json::json!({"satellite": "living-room", "label": "puck", "muted": true, "off": false})
        );
        // the volume ops' words, and the room volume beside the switches (absent from an older gateway).
        assert_eq!(
            serde_json::to_value(AdminSatelliteOp::Volume(30)).unwrap(),
            serde_json::json!({"volume": 30})
        );
        assert_eq!(
            serde_json::to_value(AdminSatelliteOp::Louder).unwrap(),
            serde_json::json!("louder")
        );
        let request: crate::AdminRequest = serde_json::from_value(serde_json::json!({
            "type": "satellite_op", "satellite": "kitchen", "op": {"volume": 40}, "stage": {"stage": "plan"}
        }))
        .unwrap();
        assert!(matches!(
            request,
            crate::AdminRequest::SatelliteOp {
                op: AdminSatelliteOp::Volume(40),
                ..
            }
        ));
        assert!(AdminSatelliteOp::Softer.is_volume() && !AdminSatelliteOp::Mute.is_volume());
        assert_eq!(AdminSatelliteOp::Louder.risk(), AdminOpRisk::R0);
        let with_volume = AdminSatelliteSwitch {
            volume: Some(28),
            max_volume: Some(40),
            ..switch
        };
        assert_eq!(
            serde_json::to_value(&with_volume).unwrap(),
            serde_json::json!({"satellite": "living-room", "label": "puck", "muted": true, "off": false,
                "volume": 28, "max_volume": 40})
        );
    }
}
