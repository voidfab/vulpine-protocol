//! The Admin's Paired devices card. The gateway host's reach helper (`vulpine-reach`,
//! a gateway helper) keeps the paired list; the gateway reads it with `vulpine-reach paired --json` and answers this
//! card: whether reach would serve (`state`), and each paired device's fleet label, its role and grants (
//! addendum 2026-11-05: closed words), its custody (`pre-custody` reads "re-pair needed"), an agent-signer's
//! outstanding delegations (a count, never a key or a nonce), when it paired and when it was last seen, and (RGP)
//! its presence from the signed beats the helper kept: online, when the last beat landed, its route word
//! and RTT. Two writes, both owner-local and confirm-gated in the Admin: `Pair` mints a one-use invitation that
//! expires in ten minutes and is answered once (`invitation`), and `Revoke` removes a label's key and closes its live
//! connections (`receipt`). Labels, closed words and times only on the card: never a key, an EndpointId, an address
//! or a relay URL. The one secret-bearing value is `AdminReachInvitation::invitation`, carried only in the answer to
//! the `Pair` that minted it, never logged and never kept. Wire names never contain "token": the Admin socket's
//! sanitizer rewrites any key or value that does.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most paired devices one answer carries.
pub const REACH_DEVICES_MAX: usize = 32;
/// A fleet label's bound (the helper's `MAX_LABEL`).
pub const REACH_LABEL_MAX: usize = 32;
/// A receipt line's bound (characters).
pub const REACH_RECEIPT_MAX: usize = 160;
/// How long an invitation holds (the helper's `INVITE_TTL_SECS`, in ms).
pub const REACH_INVITE_TTL_MS: u64 = 600_000;
/// The invitation's prefix (the helper's `INVITATION_PREFIX`): `vulpine-reach:1:<64 hex>:<endpoint id>:<relay url>`.
pub const REACH_INVITATION_PREFIX: &str = "vulpine-reach:1:";
/// Version 2 adds the gateway's direct LAN addresses, so a client on the same network pairs without
/// the relay: `vulpine-reach:2:<64 hex>:<endpoint id>:<a.b.c.d-port>[,…]:<relay url>` (at most
/// [`REACH_INVITATION_DIRECT_MAX`] addresses).
pub const REACH_INVITATION_PREFIX_V2: &str = "vulpine-reach:2:";
/// The most direct addresses a version 2 invitation carries (the helper's `direct::MAX_DIRECT`).
pub const REACH_INVITATION_DIRECT_MAX: usize = 4;
/// An invitation's bound (characters): the prefix, the token, an EndpointId and a relay URL.
pub const REACH_INVITATION_MAX: usize = 400;
/// `state`'s closed words: `on` (serving is configured), `off` (`[reach] enabled` is not true), `no_relay` (enabled
/// but no `helper_relay_url`: nothing can be paired), `not_installed` (no helper binary on this host), `unreadable`
/// (the helper did not answer, or answered something else).
pub const REACH_STATES: [&str; 5] = ["on", "off", "no_relay", "not_installed", "unreadable"];
/// A paired row's role (the helper's `Role`).
pub const REACH_ROLES: [&str; 3] = ["client", "brain", "agent-signer"];
/// The most grant words one device carries (the helper's `MAX_GRANTS`).
pub const REACH_GRANTS_MAX: usize = 16;
/// A grant word's bound: a protocol word, or `quic:`/`tcp:` and a service name.
pub const REACH_GRANT_MAX: usize = 69;
/// (addendum 2026-11-05): a paired row's custody, the helper's `Paired::custody`. `attested`: a hardware
/// attestation was verified at pairing; `unattested`: paired after custody landed without one (a plain client);
/// `pre-custody`: paired before custody landed, so the card reads "re-pair needed".
pub const REACH_CUSTODY: [&str; 3] = ["attested", "unattested", "pre-custody"];
/// (addendum 2026-11-05): the most delegations one agent-signer row's count may report (each lives at most
/// an hour, so a real count stays far below this; a larger number is a broken helper).
pub const REACH_DELEGATIONS_MAX: u32 = 10_000;
/// RGP: a beat's route word, the helper's `presence::Route` (`via` for the iroh route).
pub const REACH_PRESENCE_ROUTES: [&str; 3] = ["unknown", "iroh-direct", "iroh-relay"];
/// The largest RTT the card shows (ms); a beat claiming more is not passed on.
pub const REACH_PRESENCE_RTT_MAX_MS: u32 = 60_000;
/// The protocol words a grant names (the helper's `roles::WORDS`, less `mcp`, which no row ever carries).
/// ('s phone): `voice`, `avatar` and `blobs` joined, so a voice-only phone row reads `voice` on the card
/// instead of no grants at all.
pub const REACH_GRANT_PROTOCOLS: [&str; 10] = [
    "ws", "relay", "quic", "acp", "tcp", "brain", "delegate", "voice", "avatar", "blobs",
];
/// The grant words a `Pair` may name, narrowing the new client row (`vulpine-reach invite --grant WORD`): the
/// client role's words without `tcp` (ssh needs an attested device and stays a host-side `invite --grant tcp:ssh`),
/// without the other roles' words and without services. None named: the helper's default client row.
pub const REACH_PAIR_GRANTS: [&str; 7] = ["ws", "relay", "quic", "acp", "voice", "avatar", "blobs"];

/// The most nearby pairing requests one answer carries (the gateway's door holds at most four).
pub const REACH_REQUESTS_MAX: usize = 4;
/// A pairing request's kind, as the asking device named it (the grants follow it: a phone may only talk).
pub const REACH_REQUEST_KINDS: [&str; 2] = ["computer", "phone"];
/// A pairing request's id: twelve base32 letters and digits, minted by the gateway's door.
pub const REACH_REQUEST_ID_LEN: usize = 12;
/// How long the nearby pairing door stays open once the
/// owner opens it (`Door {open: true}`), ten minutes. It closes sooner when a request is approved or declined, when
/// Reach turns off, or when the owner closes it.
pub const REACH_DOOR_WINDOW_MS: u64 = 600_000;

/// What the card asks of the gateway.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(export)]
pub enum AdminReachOp {
    /// The card (read-only).
    List,
    /// Mint a one-use invitation for a new device named `label` (only while `state` is `on`).: `grants` narrows
    /// the new row to those words (each one of [`REACH_PAIR_GRANTS`], none twice; `["voice"]` is a phone that may
    /// only talk); none (absent on the wire, as every Admin before sends it) mints the helper's default client
    /// row. A gateway before ignores the field and mints the default row: the answer's
    /// [`AdminReachInvitation::grants`] says which was minted, and the Admin refuses to show a narrower ask's
    /// invitation that came back without it.
    Pair {
        label: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[ts(as = "Option<Vec<String>>", optional)]
        grants: Vec<String>,
    },
    /// Remove `label`'s key and close its live connections at once.
    Revoke { label: String },
    /// Approve a nearby device's pairing request. `code` is the six digits the Admin showed on
    /// that request's row; a code that is not the request's refuses (and drops the request), so an approval never
    /// lands on a request the owner did not compare. On approval the gateway mints the one-use invitation for the
    /// request's label and kind and seals it to the asking device; the Admin never sees it.
    Approve { request: String, code: String },
    /// Decline a nearby device's pairing request.
    Decline { request: String },
    /// Open the nearby pairing door for [`REACH_DOOR_WINDOW_MS`] (`open: true`, only
    /// while `state` is `on`), or close it (`open: false`). The door is shut at rest: nothing listens for nearby
    /// devices and the gateway's record says pairing is off until the owner opens it. Opening an open door leaves its
    /// closing time as it is.
    Door { open: bool },
}

/// A device on the network that found this gateway nearby and asks to pair. Labels, a closed
/// kind word and the comparison code only: never a key or an address.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPairRequest {
    /// The door's id for it ([`REACH_REQUEST_ID_LEN`] base32 characters).
    pub request: String,
    /// The fleet label it asks to pair under.
    pub label: String,
    /// One of [`REACH_REQUEST_KINDS`].
    pub kind: String,
    /// The six digits the asking device shows too; the owner approves only when both match.
    pub code: String,
    /// When the door stops waiting for an answer (Unix ms).
    pub expires_at_ms: AdminDecimalU64,
}

/// One paired device.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminPairedDevice {
    /// Its fleet label (`laptop`, `phone`).
    pub label: String,
    /// When it paired (Unix ms).
    pub paired_at_ms: AdminDecimalU64,
    /// When the helper last accepted a connection from it (Unix ms); absent: never since pairing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_seen_ms: Option<AdminDecimalU64>,
    /// Its role, one of [`REACH_ROLES`]; absent from a helper that predates roles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub role: Option<String>,
    /// What its key may open, as words (`ws`, `relay`, `quic`, `quic:echo`, `acp`, `tcp`, `tcp:ssh`, `brain`,
    /// `delegate`; `quic` or `tcp` alone is every service the helper lists); absent from a helper that predates roles.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub grants: Vec<String>,
    /// One of [`REACH_CUSTODY`]; `pre-custody` reads "re-pair needed". Absent from a helper before custody.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub custody: Option<String>,
    /// An `agent-signer` row's outstanding delegations (unspent and unexpired, or live), at most
    /// [`REACH_DELEGATIONS_MAX`]; absent for other roles, or when the helper is not running to count them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub delegations: Option<u32>,
    /// RGP: what its last kept beat says; absent while presence is off (or from a helper before presence).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub presence: Option<AdminReachPresence>,
}

/// RGP: one paired device's presence, from the signed beats the helper kept (labels, words and numbers
/// only).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminReachPresence {
    /// Its last beat landed within two beat intervals (30 s).
    pub online: bool,
    /// When the helper kept its last beat (Unix ms); absent: no beat since it paired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub seen_at_ms: Option<AdminDecimalU64>,
    /// Its route to the gateway, one of [`REACH_PRESENCE_ROUTES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub route: Option<String>,
    /// Its round trip to the gateway on that route (ms), at most [`REACH_PRESENCE_RTT_MAX_MS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rtt_ms: Option<u32>,
}

/// A freshly minted invitation: shown once, for the operator to hand to the new device (`vulpine-reach pair -`).
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminReachInvitation {
    /// The label the device will pair under.
    pub label: String,
    /// When it stops working (Unix ms).
    pub expires_at_ms: AdminDecimalU64,
    /// The invitation itself (`vulpine-reach:1:…`). One use; never logged, never kept by the Admin.
    pub invitation: String,
    /// The grant words the `Pair` asked the helper for, echoed; absent: the helper's default client row (and
    /// from every gateway before, whatever was asked).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub grants: Vec<String>,
}

impl std::fmt::Debug for AdminReachInvitation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AdminReachInvitation")
            .field("label", &self.label)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("invitation", &"..")
            .field("grants", &self.grants)
            .finish()
    }
}

/// The Paired devices card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminReach {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// One of [`REACH_STATES`].
    pub state: String,
    /// The paired devices, oldest pairing first.
    pub devices: Vec<AdminPairedDevice>,
    /// Only in the answer to the `Pair` that minted it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub invitation: Option<AdminReachInvitation>,
    /// Only in the answer to a `Revoke`: what happened, in words ("revoked laptop; closed 1 live connection").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub receipt: Option<String>,
    /// Nearby devices asking to pair, oldest first, at most [`REACH_REQUESTS_MAX`]; absent: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<AdminPairRequest>>", optional)]
    pub requests: Vec<AdminPairRequest>,
    /// When the open nearby pairing door closes by itself (Unix ms); absent: the door is shut (at rest,
    /// and from every gateway before the pairing window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub door_closes_at_ms: Option<AdminDecimalU64>,
}

/// A fleet label the helper accepts: 1 to 32 letters, digits, spaces, `-`, `_` or `.`, no space at either end.
pub fn reach_label_ok(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= REACH_LABEL_MAX
        && label.trim() == label
        && label != "."
        && label != ".."
        && !label.contains("..")
        && label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
}

/// A grant word the card shows: a protocol word, or `quic:`/`tcp:` and a service name (ASCII letters, digits, `-`,
/// `_`). Never an address or a port.
pub fn reach_grant_ok(word: &str) -> bool {
    if word.len() > REACH_GRANT_MAX {
        return false;
    }
    match word.split_once(':') {
        None => REACH_GRANT_PROTOCOLS.contains(&word),
        Some((proto, name)) => {
            matches!(proto, "quic" | "tcp")
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        }
    }
}

/// The invitation's exact shape: the prefix, 64 lowercase hex, an EndpointId (lowercase hex or base32 letters and
/// digits), and an `https://` (or `http://`) relay URL of plain URL characters. Nothing else passes.
pub fn reach_invitation_ok(text: &str) -> bool {
    if text.len() > REACH_INVITATION_MAX {
        return false;
    }
    let (rest, direct) = match text.strip_prefix(REACH_INVITATION_PREFIX) {
        Some(rest) => (rest, false),
        None => match text.strip_prefix(REACH_INVITATION_PREFIX_V2) {
            Some(rest) => (rest, true),
            None => return false,
        },
    };
    let mut parts = rest.splitn(if direct { 4 } else { 3 }, ':');
    let (Some(token), Some(id)) = (parts.next(), parts.next()) else {
        return false;
    };
    if direct && !parts.next().is_some_and(reach_direct_ok) {
        return false;
    }
    let Some(relay) = parts.next() else {
        return false;
    };
    let token_ok = token.len() == 64
        && token
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    let id_ok = (32..=64).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase());
    let relay_rest = relay
        .strip_prefix("https://")
        .or_else(|| relay.strip_prefix("http://"));
    let relay_ok = relay_rest.is_some_and(|rest| {
        let authority = rest.split('/').next().unwrap_or_default();
        let (host, port) = match authority.split_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (authority, None),
        };
        !host.is_empty()
            && !host.starts_with(['.', '-'])
            && !host.ends_with(['.', '-'])
            && !rest.contains("..")
            && port.is_none_or(|p| {
                !p.is_empty()
                    && p.bytes().all(|b| b.is_ascii_digit())
                    && !matches!(p.parse::<u16>().ok(), None | Some(0))
            })
            && relay
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '.' | '-' | '_'))
    });
    token_ok && id_ok && relay_ok
}

/// A version 2 invitation's address field: 1 to [`REACH_INVITATION_DIRECT_MAX`] `a.b.c.d-port` joined by `,` (dotted
/// IPv4, a port from 1 to 65535).
fn reach_direct_ok(field: &str) -> bool {
    let parts: Vec<&str> = field.split(',').collect();
    !parts.is_empty()
        && parts.len() <= REACH_INVITATION_DIRECT_MAX
        && parts.iter().all(|part| {
            part.split_once('-').is_some_and(|(ip, port)| {
                ip.parse::<std::net::Ipv4Addr>().is_ok()
                    && port.bytes().all(|b| b.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|p| p != 0)
            })
        })
}

/// A `Pair`'s grant words: each one of [`REACH_PAIR_GRANTS`], none twice (so at most seven).
pub fn reach_pair_grants_ok(grants: &[String]) -> bool {
    grants
        .iter()
        .enumerate()
        .all(|(i, word)| REACH_PAIR_GRANTS.contains(&word.as_str()) && !grants[..i].contains(word))
}

/// A pairing request's id.
pub fn reach_request_id_ok(id: &str) -> bool {
    id.len() == REACH_REQUEST_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

/// A comparison code: six ASCII digits.
pub fn reach_request_code_ok(code: &str) -> bool {
    code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())
}

/// An op within its bounds; `Err` names the first field that is not (`label`, `grants`, `request` or `code`).
pub fn validate_reach_op(op: &AdminReachOp) -> Result<(), String> {
    match op {
        AdminReachOp::List | AdminReachOp::Door { .. } => Ok(()),
        AdminReachOp::Approve { request, .. } | AdminReachOp::Decline { request }
            if !reach_request_id_ok(request) =>
        {
            Err("request".to_string())
        }
        AdminReachOp::Approve { code, .. } if !reach_request_code_ok(code) => {
            Err("code".to_string())
        }
        AdminReachOp::Approve { .. } | AdminReachOp::Decline { .. } => Ok(()),
        AdminReachOp::Pair { label, .. } | AdminReachOp::Revoke { label }
            if !reach_label_ok(label) =>
        {
            Err("label".to_string())
        }
        AdminReachOp::Pair { grants, .. } if !reach_pair_grants_ok(grants) => {
            Err("grants".to_string())
        }
        AdminReachOp::Pair { .. } | AdminReachOp::Revoke { .. } => Ok(()),
    }
}

/// Every field of the card within its bound; `Err` names the first field that is not.
pub fn validate_reach(card: &AdminReach) -> Result<(), String> {
    if !REACH_STATES.contains(&card.state.as_str()) {
        return Err("state".to_string());
    }
    if card.devices.len() > REACH_DEVICES_MAX {
        return Err("devices".to_string());
    }
    for (index, device) in card.devices.iter().enumerate() {
        if !reach_label_ok(&device.label) {
            return Err(format!("devices.{index}.label"));
        }
        if device
            .role
            .as_deref()
            .is_some_and(|role| !REACH_ROLES.contains(&role))
        {
            return Err(format!("devices.{index}.role"));
        }
        if device.grants.len() > REACH_GRANTS_MAX
            || !device.grants.iter().all(|g| reach_grant_ok(g))
        {
            return Err(format!("devices.{index}.grants"));
        }
        if device
            .custody
            .as_deref()
            .is_some_and(|word| !REACH_CUSTODY.contains(&word))
        {
            return Err(format!("devices.{index}.custody"));
        }
        if device
            .delegations
            .is_some_and(|n| n > REACH_DELEGATIONS_MAX)
            || (device.delegations.is_some() && device.role.as_deref() != Some("agent-signer"))
        {
            return Err(format!("devices.{index}.delegations"));
        }
        if let Some(presence) = &device.presence {
            if presence
                .route
                .as_deref()
                .is_some_and(|word| !REACH_PRESENCE_ROUTES.contains(&word))
            {
                return Err(format!("devices.{index}.presence.route"));
            }
            if presence
                .rtt_ms
                .is_some_and(|ms| ms > REACH_PRESENCE_RTT_MAX_MS)
            {
                return Err(format!("devices.{index}.presence.rtt_ms"));
            }
        }
    }
    if let Some(invitation) = &card.invitation {
        if !reach_label_ok(&invitation.label) {
            return Err("invitation.label".to_string());
        }
        if !reach_invitation_ok(&invitation.invitation) {
            return Err("invitation.invitation".to_string());
        }
        if !reach_pair_grants_ok(&invitation.grants) {
            return Err("invitation.grants".to_string());
        }
    }
    if card.requests.len() > REACH_REQUESTS_MAX {
        return Err("requests".to_string());
    }
    for (index, request) in card.requests.iter().enumerate() {
        if !reach_request_id_ok(&request.request) {
            return Err(format!("requests.{index}.request"));
        }
        if !reach_label_ok(&request.label) {
            return Err(format!("requests.{index}.label"));
        }
        if !REACH_REQUEST_KINDS.contains(&request.kind.as_str()) {
            return Err(format!("requests.{index}.kind"));
        }
        if !reach_request_code_ok(&request.code) {
            return Err(format!("requests.{index}.code"));
        }
    }
    if card.receipt.as_deref().is_some_and(|receipt| {
        receipt.is_empty()
            || receipt.chars().count() > REACH_RECEIPT_MAX
            || receipt
                .chars()
                .any(|c| c.is_control() || crate::panel_card::is_bidi_control(c))
    }) {
        return Err("receipt".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INVITATION: &str = "vulpine-reach:1:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef:\
                              ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6:https://relay.example/";

    fn card() -> AdminReach {
        AdminReach {
            protocol_version: 6,
            observed_at_ms: 1_u64.into(),
            state: "on".into(),
            devices: vec![AdminPairedDevice {
                label: "laptop".into(),
                paired_at_ms: 1_u64.into(),
                last_seen_ms: None,
                role: Some("client".into()),
                grants: vec!["ws".into(), "quic".into(), "tcp:ssh".into()],
                custody: Some("attested".into()),
                delegations: None,
                presence: None,
            }],
            invitation: None,
            receipt: None,
            requests: Vec::new(),
            door_closes_at_ms: None,
        }
    }

    /// Approve names a request id and its six-digit code, Decline the id; a request on the card
    /// is a label, a closed kind word and a code, and a card without requests reads as before on the wire.
    #[test]
    fn pairing_requests_are_bounded_and_absent_when_none() {
        let approve = AdminReachOp::Approve {
            request: "abcdefgh2345".into(),
            code: "042137".into(),
        };
        assert!(validate_reach_op(&approve).is_ok());
        assert_eq!(
            serde_json::to_value(&approve).unwrap(),
            serde_json::json!({"op": "approve", "request": "abcdefgh2345", "code": "042137"})
        );
        for (request, code, field) in [
            ("abcdefgh234", "042137", "request"),
            ("ABCDEFGH2345", "042137", "request"),
            ("abcdefgh2345", "04213", "code"),
            ("abcdefgh2345", "04213a", "code"),
        ] {
            let op = AdminReachOp::Approve {
                request: request.into(),
                code: code.into(),
            };
            assert_eq!(
                validate_reach_op(&op),
                Err(field.into()),
                "{request} {code}"
            );
        }
        assert_eq!(
            validate_reach_op(&AdminReachOp::Decline {
                request: "x".into()
            }),
            Err("request".into())
        );
        let mut c = card();
        assert!(serde_json::to_value(&c).unwrap().get("requests").is_none());
        c.requests = vec![AdminPairRequest {
            request: "abcdefgh2345".into(),
            label: "MacBook".into(),
            kind: "computer".into(),
            code: "042137".into(),
            expires_at_ms: 9_u64.into(),
        }];
        assert!(validate_reach(&c).is_ok());
        let mut bad = c.clone();
        bad.requests[0].kind = "server".into();
        assert_eq!(validate_reach(&bad), Err("requests.0.kind".into()));
        let mut bad = c.clone();
        bad.requests[0].code = "1234567".into();
        assert_eq!(validate_reach(&bad), Err("requests.0.code".into()));
        let mut bad = c.clone();
        bad.requests = vec![c.requests[0].clone(); REACH_REQUESTS_MAX + 1];
        assert_eq!(validate_reach(&bad), Err("requests".into()));
    }

    /// The owner opens and closes the nearby pairing door with one op; the card names
    /// when an open door closes by itself, and a shut door's card reads on the wire as before.
    #[test]
    fn the_door_op_and_its_closing_time_on_the_card() {
        for open in [true, false] {
            let op = AdminReachOp::Door { open };
            assert!(validate_reach_op(&op).is_ok());
            let wire = serde_json::to_value(&op).unwrap();
            assert_eq!(wire, serde_json::json!({"op": "door", "open": open}));
            assert_eq!(serde_json::from_value::<AdminReachOp>(wire).unwrap(), op);
        }
        assert_eq!(REACH_DOOR_WINDOW_MS, 10 * 60 * 1000);
        let mut c = card();
        assert!(serde_json::to_value(&c)
            .unwrap()
            .get("door_closes_at_ms")
            .is_none());
        c.door_closes_at_ms = Some(600_001_u64.into());
        assert!(validate_reach(&c).is_ok());
        let wire = serde_json::to_value(&c).unwrap();
        assert_eq!(wire["door_closes_at_ms"], serde_json::json!("600001"));
        assert_eq!(serde_json::from_value::<AdminReach>(wire).unwrap(), c);
    }

    #[test]
    fn ops_take_only_fleet_labels() {
        assert!(validate_reach_op(&AdminReachOp::List).is_ok());
        assert!(validate_reach_op(&AdminReachOp::Pair {
            label: "the laptop".into(),
            grants: Vec::new(),
        })
        .is_ok());
        for bad in ["", " laptop", "a/b", "x@y", &"a".repeat(33)] {
            assert!(validate_reach_op(&AdminReachOp::Revoke { label: bad.into() }).is_err());
        }
        let wire = serde_json::to_value(AdminReachOp::Pair {
            label: "phone".into(),
            grants: Vec::new(),
        })
        .unwrap();
        assert_eq!(wire, serde_json::json!({"op": "pair", "label": "phone"}));
    }

    /// A Pair may narrow the new row to client words (a phone: `voice` only); an old Admin's Pair (no grants)
    /// reads back unchanged, and nothing outside the closed set, nor a word twice, passes.
    #[test]
    fn a_pair_may_narrow_the_row_to_client_words() {
        let phone = AdminReachOp::Pair {
            label: "phone".into(),
            grants: vec!["voice".into()],
        };
        assert!(validate_reach_op(&phone).is_ok());
        let wire = serde_json::to_value(&phone).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({"op": "pair", "label": "phone", "grants": ["voice"]})
        );
        assert_eq!(serde_json::from_value::<AdminReachOp>(wire).unwrap(), phone);
        let old: AdminReachOp =
            serde_json::from_value(serde_json::json!({"op": "pair", "label": "laptop"})).unwrap();
        assert_eq!(
            old,
            AdminReachOp::Pair {
                label: "laptop".into(),
                grants: Vec::new()
            }
        );
        let every: Vec<String> = REACH_PAIR_GRANTS.iter().map(|w| w.to_string()).collect();
        assert!(reach_pair_grants_ok(&every));
        for bad in [
            vec!["tcp:ssh"],
            vec!["tcp"],
            vec!["brain"],
            vec!["delegate"],
            vec!["mcp"],
            vec!["quic:echo"],
            vec!["voice", "voice"],
            vec![""],
        ] {
            let op = AdminReachOp::Pair {
                label: "phone".into(),
                grants: bad.iter().map(|w| w.to_string()).collect(),
            };
            assert_eq!(validate_reach_op(&op), Err("grants".into()), "{bad:?}");
        }
        // The label is checked first.
        let both = AdminReachOp::Pair {
            label: "a/b".into(),
            grants: vec!["tcp".into()],
        };
        assert_eq!(validate_reach_op(&both), Err("label".into()));
    }

    #[test]
    fn the_card_is_bounded_and_the_invitation_has_one_shape() {
        let mut ok = card();
        assert!(validate_reach(&ok).is_ok());
        ok.invitation = Some(AdminReachInvitation {
            label: "phone".into(),
            expires_at_ms: 2_u64.into(),
            invitation: INVITATION.into(),
            grants: Vec::new(),
        });
        assert!(validate_reach(&ok).is_ok());
        // the echoed grants are Pair words; absent on the wire when none were asked.
        assert!(serde_json::to_value(&ok).unwrap()["invitation"]
            .get("grants")
            .is_none());
        let mut narrow = ok.clone();
        narrow.invitation.as_mut().unwrap().grants = vec!["voice".into()];
        assert!(validate_reach(&narrow).is_ok());
        narrow.invitation.as_mut().unwrap().grants = vec!["tcp:ssh".into()];
        assert_eq!(validate_reach(&narrow), Err("invitation.grants".into()));
        assert!(!format!("{ok:?}").contains("0123456789abcdef"));
        let mut bad = ok.clone();
        bad.invitation.as_mut().unwrap().invitation = INVITATION.replace("https://", "ftp://");
        assert_eq!(validate_reach(&bad), Err("invitation.invitation".into()));
        bad.invitation.as_mut().unwrap().invitation = "vulpine-reach:1:short:id:https://r/".into();
        assert!(validate_reach(&bad).is_err());
        // version 2 carries direct LAN addresses in their own field; junk there is refused.
        let v2 = INVITATION
            .replace("vulpine-reach:1:", "vulpine-reach:2:")
            .replace(":https://", ":192.168.1.20-7842,10.20.0.5-7842:https://");
        assert!(reach_invitation_ok(&v2), "{v2}");
        for odd in [
            INVITATION.replace("vulpine-reach:1:", "vulpine-reach:2:"),
            v2.replace("192.168.1.20-7842", "192.168.1.20-0"),
            v2.replace("192.168.1.20-7842", "192.168.1-7842"),
            v2.replace("192.168.1.20-7842", "192.168.1.20-+42"),
            v2.replace(
                "192.168.1.20-7842,",
                "1.1.1.1-1,1.1.1.2-1,1.1.1.3-1,1.1.1.4-1,",
            ),
            v2.replace("192.168.1.20-7842,10.20.0.5-7842", ""),
            v2.replace(":https://", ":ftp://"),
        ] {
            assert!(!reach_invitation_ok(&odd), "{odd}");
        }
        let mut bad = card();
        bad.state = "maybe".into();
        assert_eq!(validate_reach(&bad), Err("state".into()));
        let mut bad = card();
        bad.devices[0].label = "10.20.0.5:22@x".into();
        assert_eq!(validate_reach(&bad), Err("devices.0.label".into()));
        let mut bad = card();
        bad.receipt = Some("line\nbreak".into());
        assert_eq!(validate_reach(&bad), Err("receipt".into()));
    }

    #[test]
    fn role_and_grants_are_closed_words_and_optional_on_the_wire() {
        let mut bad = card();
        bad.devices[0].role = Some("admin".into());
        assert_eq!(validate_reach(&bad), Err("devices.0.role".into()));
        // a phone's voice-only row, and the other client words, read as themselves.
        let mut phone = card();
        phone.devices[0].grants = vec!["voice".into(), "avatar".into(), "blobs".into()];
        assert!(validate_reach(&phone).is_ok());
        for word in [
            "mcp",
            "tcp:10.20.0.5",
            "tcp:",
            "ssh",
            "quic:a b",
            "vulpine/ws/1",
            "http:x",
        ] {
            let mut bad = card();
            bad.devices[0].grants = vec![word.into()];
            assert_eq!(
                validate_reach(&bad),
                Err("devices.0.grants".into()),
                "{word}"
            );
        }
        let mut bad = card();
        bad.devices[0].grants = vec!["ws".into(); REACH_GRANTS_MAX + 1];
        assert_eq!(validate_reach(&bad), Err("devices.0.grants".into()));
        // A helper before sends neither: both stay off the wire and read back as absent.
        let mut old = card();
        old.devices[0].role = None;
        old.devices[0].grants.clear();
        let wire = serde_json::to_value(&old).unwrap();
        assert!(wire["devices"][0].get("role").is_none());
        assert!(wire["devices"][0].get("grants").is_none());
        assert_eq!(serde_json::from_value::<AdminReach>(wire).unwrap(), old);
    }

    #[test]
    fn delegations_are_an_agent_signers_bounded_count_and_optional_on_the_wire() {
        let mut ok = card();
        ok.devices[0].role = Some("agent-signer".into());
        ok.devices[0].delegations = Some(3);
        assert!(validate_reach(&ok).is_ok());
        let wire = serde_json::to_value(&ok).unwrap();
        assert_eq!(wire["devices"][0]["delegations"], 3);
        let mut big = ok.clone();
        big.devices[0].delegations = Some(REACH_DELEGATIONS_MAX + 1);
        assert_eq!(validate_reach(&big), Err("devices.0.delegations".into()));
        let mut client = card();
        client.devices[0].delegations = Some(0);
        assert_eq!(validate_reach(&client), Err("devices.0.delegations".into()));
        let old = card();
        let wire = serde_json::to_value(&old).unwrap();
        assert!(wire["devices"][0].get("delegations").is_none());
        assert_eq!(serde_json::from_value::<AdminReach>(wire).unwrap(), old);
    }

    #[test]
    fn custody_is_a_closed_word_and_optional_on_the_wire() {
        for word in REACH_CUSTODY {
            let mut ok = card();
            ok.devices[0].custody = Some(word.into());
            assert!(validate_reach(&ok).is_ok(), "{word}");
        }
        let mut bad = card();
        bad.devices[0].custody = Some("sealed".into());
        assert_eq!(validate_reach(&bad), Err("devices.0.custody".into()));
        let mut old = card();
        old.devices[0].custody = None;
        let wire = serde_json::to_value(&old).unwrap();
        assert!(wire["devices"][0].get("custody").is_none());
        assert_eq!(serde_json::from_value::<AdminReach>(wire).unwrap(), old);
    }

    #[test]
    fn presence_is_bounded_closed_words_and_optional_on_the_wire() {
        let mut ok = card();
        ok.devices[0].presence = Some(AdminReachPresence {
            online: true,
            seen_at_ms: Some(2_u64.into()),
            route: Some("iroh-direct".into()),
            rtt_ms: Some(41),
        });
        assert!(validate_reach(&ok).is_ok());
        let mut bad = ok.clone();
        bad.devices[0].presence.as_mut().unwrap().route = Some("10.20.0.5".into());
        assert_eq!(validate_reach(&bad), Err("devices.0.presence.route".into()));
        let mut bad = ok.clone();
        bad.devices[0].presence.as_mut().unwrap().rtt_ms = Some(REACH_PRESENCE_RTT_MAX_MS + 1);
        assert_eq!(
            validate_reach(&bad),
            Err("devices.0.presence.rtt_ms".into())
        );
        // Off (or a helper before presence): nothing on the wire, and it reads back as absent.
        let wire = serde_json::to_value(card()).unwrap();
        assert!(wire["devices"][0].get("presence").is_none());
        assert_eq!(serde_json::from_value::<AdminReach>(wire).unwrap(), card());
        let offline = AdminReachPresence {
            online: false,
            seen_at_ms: None,
            route: None,
            rtt_ms: None,
        };
        assert_eq!(
            serde_json::to_value(&offline).unwrap(),
            serde_json::json!({"online": false})
        );
    }
}
