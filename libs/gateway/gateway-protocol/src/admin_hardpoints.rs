//! See docs/contracts/hardpoint.v1.md: the Hardpoints card. One row per open hardpoint
//! slot (`stt` and `tts` in hardpoint.v1.0): the slot's contract and version, its built-in, its turn-budget leg, the
//! implementations the runtime root's Catalog offers for it (each admitted or refused with a closed reason), and the
//! slot's last bind: desired, effective, provenance, state, the qualification receipt (outcome and measured ms) and
//! the fallback in use. Read-only. Names, closed words and counts only: never an endpoint, a path or a credential.
//! Wire names never contain "token": the Admin socket's sanitizer rewrites any key or value that does.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most slot rows one answer carries (hardpoint.v1 names eleven slots).
pub const HARDPOINT_SLOTS_MAX: usize = 16;
/// The most Catalog implementations one slot row lists.
pub const HARDPOINT_IMPLEMENTATIONS_MAX: usize = 32;
/// A slot, implementation, loadout or leg name's bound (characters).
pub const HARDPOINT_NAME_MAX: usize = 64;
/// Model-backed hardpoint slots shared across gateway, admin, onboarding, and TS clients.
pub const HARDPOINT_MODEL_SLOTS: [&str; 6] = ["stt", "tts", "brain", "decision", "wake", "vision"];
/// Canonical transition state machine phases shared across admin and TS clients.
pub const HARDPOINT_TRANSITION_PHASES: [&str; 8] = [
    "idle",
    "selecting_model",
    "previewing",
    "confirm_pending",
    "transitioning",
    "committed",
    "rolled_back",
    "failed",
];
/// Canonical pin verification states shared across onboarding, admin, and TS clients.
pub const HARDPOINT_PIN_STATUSES: [&str; 3] = ["pinned", "unpinned", "digest_mismatch"];
/// Canonical transition execution outcomes.
pub const HARDPOINT_TRANSITION_OUTCOMES: [&str; 3] = ["committed", "auto_rolled_back", "failed"];
/// Canonical transition audit ledger outcomes.
pub const HARDPOINT_AUDIT_OUTCOMES: [&str; 4] = [
    "committed",
    "auto_rolled_back",
    "manual_rolled_back",
    "refused",
];
/// Maximum length (bytes) of a hardpoint model identifier.
pub const HARDPOINT_MODEL_ID_MAX: usize = 128;
/// Maximum length (bytes) of a pinned digest string (`sha256:...`).
pub const HARDPOINT_DIGEST_MAX: usize = 128;
/// `provenance`'s closed words.
pub const HARDPOINT_PROVENANCES: [&str; 3] = ["built_in", "first_party", "user"];
/// `transport`'s closed words.
pub const HARDPOINT_TRANSPORTS: [&str; 6] = [
    "in_process",
    "process_stdio",
    "unix_socket",
    "http_loopback",
    "websocket_loopback",
    "wyoming",
];
/// A bind's `state`: hardpoint.v1's states a bind can end in (`live` when the desired implementation is bound,
/// `degraded` when its fallback carries the slot).
pub const HARDPOINT_BIND_STATES: [&str; 3] = ["live", "degraded", "unavailable"];
/// A Catalog implementation's `admission`: `admitted` (its manifest passed admission) or `refused` (with a reason).
pub const HARDPOINT_ADMISSIONS: [&str; 2] = ["admitted", "refused"];
/// hardpoint.v1's closed reasons (a refusal's, or a degraded bind's).
pub const HARDPOINT_REASONS: [&str; 12] = [
    "unknown_slot",
    "slot_not_open",
    "unknown_implementation",
    "manifest_invalid",
    "contract_unsupported",
    "digest_mismatch",
    "capability_undeclared",
    "transport_not_allowed",
    "binding_conflict",
    "qualification_failed",
    "switched_off",
    // a bound implementation spent its restart budget; the fallback carries the slot.
    "implementation_unavailable",
];
/// A qualification's closed `outcome`: `built_in` (a built-in is qualified by its own ready receipt, 0 ms at bind),
/// `passed`, `failed`, `skipped` (the user switch is off).
pub const HARDPOINT_QUALIFICATIONS: [&str; 4] = ["built_in", "passed", "failed", "skipped"];
/// Where a bind's desired name came from: the built-in `default`, the deprecated `adapters` alias, or `hardpoints`.
pub const HARDPOINT_SOURCES: [&str; 3] = ["default", "adapters", "hardpoints"];
/// A tts bind's voice check `verdict`: `own_voice` (the configured voice differs from every reference
/// voice), `fell_back` (the server names its configured voice, and that voice renders the same as a reference voice of
/// another name), `same_as_reference` (it renders the same as a reference voice, and the server does not say which
/// voice it is configured with), `unchecked` (no reference voice was compared; `unchecked` says why).
pub const HARDPOINT_VOICE_VERDICTS: [&str; 4] =
    ["own_voice", "fell_back", "same_as_reference", "unchecked"];
/// How two renders matched: the same bytes, or the same fingerprint (length and loudness envelope).
pub const HARDPOINT_VOICE_MATCHES: [&str; 2] = ["bytes", "fingerprint"];
/// Why a voice check is `unchecked`: the entry names no reference voice, or no render came back to compare.
pub const HARDPOINT_VOICE_UNCHECKED: [&str; 2] = ["no_reference_voices", "render_failed"];
/// The most voice names a voice check carries as the server's own list (`offered`).
pub const HARDPOINT_VOICES_OFFERED_MAX: usize = 64;

fn default_enabled() -> bool {
    true
}

/// One implementation the runtime root's Catalog offers for a slot (the brain's catalog).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHardpointImplementation {
    /// The entry's id (`wyoming-kokoro`).
    pub id: String,
    /// `built_in`, `first_party` or `user`; absent when the manifest could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub provenance: Option<String>,
    /// How the owner reaches it; absent when the manifest could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub transport: Option<String>,
    /// `admitted` or `refused`.
    pub admission: String,
    /// The refusal's closed reason (one of `HARDPOINT_REASONS`); absent when admitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// The built-in it falls back to, or `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fallback: Option<String>,
    /// What it claims at the slot's leg (ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub budget_p90_ms: Option<u32>,
    /// Its projected peak memory (MB), shown beside the host's budget; it never authorizes a load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub memory_peak_mb: Option<u32>,
    /// Per-implementation switch (`false` when turned off in `<state>/hardpoints.json`, applied at the next bind).
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

/// One slot's last bind on this gateway.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHardpointBind {
    /// The loadout that bound it.
    pub loadout: String,
    /// What the loadout named (or the built-in default).
    pub desired: String,
    /// `default`, `adapters` (the deprecated alias) or `hardpoints`.
    pub source: String,
    /// What carries the slot.
    pub effective: String,
    /// The effective implementation's provenance.
    pub provenance: String,
    /// `live`, `degraded` or `unavailable`.
    pub state: String,
    /// Why it is degraded (one of `HARDPOINT_REASONS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// The qualification's outcome: `built_in`, `passed`, `failed` or `skipped`.
    pub qualification: String,
    /// The qualification probe's measured ms (absent for a built-in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub qualification_ms: Option<u32>,
    /// The probe measured over the slot's leg budget (p90): bound anyway, the built-in kept as its fallback.
    pub over_budget: bool,
    /// When it was bound (Unix ms).
    pub bound_at_ms: AdminDecimalU64,
    /// A tts implementation's voice check, run after the bind (off the turn); absent for a built-in, for
    /// another slot, and until the check finishes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub voice_check: Option<AdminHardpointVoiceCheck>,
    /// The voice a tts implementation speaks every reply in (the loadout's `[hardpoints] tts_voice`, sent
    /// as Wyoming's `voice: {name}`); absent for a built-in, a fallback, and the server's own voice. A name, never the
    /// voice file's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub voice: Option<String>,
}

/// Whether a tts implementation renders its configured voice or silently falls back to another one. After
/// the bind the gateway renders the probe sentence in the configured voice and in each reference voice the entry names
/// (`reference_voices`: the voices the server falls back to); the same bytes or the same fingerprint means the
/// configured voice is not the one being heard. Nothing is played.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHardpointVoiceCheck {
    /// One of `HARDPOINT_VOICE_VERDICTS`.
    pub verdict: String,
    /// The voice the server says it is configured with (its Wyoming `describe`), when it names exactly one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub configured: Option<String>,
    /// The reference voice the configured one rendered the same as (`fell_back`, `same_as_reference`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub matched: Option<String>,
    /// How they matched: one of `HARDPOINT_VOICE_MATCHES`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub method: Option<String>,
    /// Why it is `unchecked`: one of `HARDPOINT_VOICE_UNCHECKED`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unchecked: Option<String>,
    /// How many reference voices were rendered and compared.
    pub references: u32,
    /// The whole check's ms (the describe and every render), measured after the bind, off the turn.
    pub ms: u32,
    /// Every voice the server's Wyoming `describe` advertises, in its order, names only (at most
    /// `HARDPOINT_VOICES_OFFERED_MAX`, each a hardpoint name, no repeats): the voice picker's list. Empty when the
    /// server lists none or the describe did not answer; absent from an older gateway.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<String>>")]
    pub offered: Vec<String>,
}

/// One open hardpoint slot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHardpointSlot {
    /// A slot opened by this gateway build.
    pub slot: String,
    /// Current operator selection (including unapplied config), separate from the last bind receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub selected: Option<String>,
    /// The slot's interface contract and its version (`hardpoint.tts 1.0`).
    pub contract: String,
    /// The built-in that carries the slot by default.
    pub built_in: String,
    /// Every built-in this build registers for the slot.
    pub built_ins: Vec<String>,
    /// The turn-budget leg the slot's per-call cost sits in (`first_text_to_first_audio`).
    pub leg: String,
    /// The leg's budget (turn-budget.v1).
    pub budget_p50_ms: u32,
    pub budget_p90_ms: u32,
    /// Observed live p50 latency (ms) from bounded probe/turn-budget samples; absent before any sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub live_p50_ms: Option<u32>,
    /// Observed live p90 latency (ms) from bounded probe/turn-budget samples; absent before any sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub live_p90_ms: Option<u32>,
    /// The Catalog's implementations for the slot, sorted by id.
    pub implementations: Vec<AdminHardpointImplementation>,
    /// The slot's last bind since the gateway started; absent before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_bind: Option<AdminHardpointBind>,
}

/// The Hardpoints card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHardpoints {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The meta contract this gateway speaks (`hardpoint.v1 1.0`).
    pub contract: String,
    /// The open slots, in hardpoint.v1's order.
    pub slots: Vec<AdminHardpointSlot>,
}

fn is_control_or_bidi(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{0080}'..='\u{009F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

/// Whether `slot` is one of the 6 canonical model-backed hardpoint slots.
pub fn hardpoint_model_slot_ok(slot: &str) -> bool {
    HARDPOINT_MODEL_SLOTS.contains(&slot)
}

/// A hardpoint Catalog id: 1 to 64 of `[a-z0-9_.-]`, not starting with `.` and containing no `..`.
pub fn hardpoint_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= HARDPOINT_NAME_MAX
        && !id.starts_with('.')
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'))
}

/// A slot, implementation, loadout or leg name: 1 to 64 of `[A-Za-z0-9_.-]`, no leading `.` or `..`.
pub fn hardpoint_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= HARDPOINT_NAME_MAX
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// A hardpoint model id: 1 to 128 bytes, no control/bidi/whitespace, no path traversal or unsafe syntax.
pub fn hardpoint_model_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= HARDPOINT_MODEL_ID_MAX
        && id.trim() == id
        && !id.starts_with('.')
        && !id.contains("..")
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("://")
        && !id.chars().any(|c| {
            is_control_or_bidi(c) || c.is_whitespace() || matches!(c, '<' | '>' | '?' | '#')
        })
}

/// A pinned digest: `sha256:` followed by non-empty safe token within `HARDPOINT_DIGEST_MAX`.
pub fn hardpoint_pinned_digest_ok(digest: &str) -> bool {
    let Some(rest) = digest.strip_prefix("sha256:") else {
        return false;
    };
    !rest.is_empty()
        && digest.len() <= HARDPOINT_DIGEST_MAX
        && !rest.starts_with('.')
        && !rest.contains("..")
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Strict canonical SHA-256 receipt digest (`sha256:` + 64 lowercase hex digits).
pub fn hardpoint_sha256_digest_ok(digest: &str) -> bool {
    let Some(hex) = digest.strip_prefix("sha256:") else {
        return false;
    };
    hex.len() == 64
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A contract label: a name, a space and `major.minor` (`hardpoint.tts 1.0`).
fn contract_ok(contract: &str) -> bool {
    let Some((name, version)) = contract.split_once(' ') else {
        return false;
    };
    let Some((major, minor)) = version.split_once('.') else {
        return false;
    };
    hardpoint_name_ok(name)
        && !major.is_empty()
        && !minor.is_empty()
        && major.bytes().all(|b| b.is_ascii_digit())
        && minor.bytes().all(|b| b.is_ascii_digit())
        && major.parse::<u16>().is_ok()
        && minor.parse::<u16>().is_ok()
}

fn word_in(word: Option<&str>, words: &[&str]) -> bool {
    word.is_none_or(|word| words.contains(&word))
}

fn implementation_ok(entry: &AdminHardpointImplementation) -> bool {
    hardpoint_name_ok(&entry.id)
        && word_in(entry.provenance.as_deref(), &HARDPOINT_PROVENANCES)
        && word_in(entry.transport.as_deref(), &HARDPOINT_TRANSPORTS)
        && HARDPOINT_ADMISSIONS.contains(&entry.admission.as_str())
        && word_in(entry.reason.as_deref(), &HARDPOINT_REASONS)
        // A refusal always names its reason; an admission never carries one.
        && (entry.admission == "refused") == entry.reason.is_some()
        && entry.fallback.as_deref().is_none_or(hardpoint_name_ok)
}

fn bind_ok(bind: &AdminHardpointBind) -> bool {
    hardpoint_name_ok(&bind.loadout)
        && hardpoint_name_ok(&bind.desired)
        && HARDPOINT_SOURCES.contains(&bind.source.as_str())
        && hardpoint_name_ok(&bind.effective)
        && HARDPOINT_PROVENANCES.contains(&bind.provenance.as_str())
        && HARDPOINT_BIND_STATES.contains(&bind.state.as_str())
        && word_in(bind.reason.as_deref(), &HARDPOINT_REASONS)
        && HARDPOINT_QUALIFICATIONS.contains(&bind.qualification.as_str())
        // A degraded bind always says why.
        && (bind.state == "live" || bind.reason.is_some())
        && bind.bound_at_ms.get() > 0
        && bind.voice_check.as_ref().is_none_or(voice_check_ok)
        && bind.voice.as_deref().is_none_or(hardpoint_name_ok)
}

fn voice_check_ok(check: &AdminHardpointVoiceCheck) -> bool {
    let matched = matches!(check.verdict.as_str(), "fell_back" | "same_as_reference");
    HARDPOINT_VOICE_VERDICTS.contains(&check.verdict.as_str())
        && check.configured.as_deref().is_none_or(hardpoint_name_ok)
        && check.matched.as_deref().is_none_or(hardpoint_name_ok)
        && word_in(check.method.as_deref(), &HARDPOINT_VOICE_MATCHES)
        && word_in(check.unchecked.as_deref(), &HARDPOINT_VOICE_UNCHECKED)
        // A match names the reference and how; only a match does.
        && matched == check.matched.is_some()
        && matched == check.method.is_some()
        // `fell_back` is the verdict that knows the configured voice; `same_as_reference` is the one that does not.
        && (check.verdict != "fell_back" || check.configured.is_some())
        && (check.verdict != "same_as_reference" || check.configured.is_none())
        && (check.verdict == "unchecked") == check.unchecked.is_some()
        && offered_ok(&check.offered)
}

/// The server's voice list is names only, bounded, without repeats.
fn offered_ok(offered: &[String]) -> bool {
    offered.len() <= HARDPOINT_VOICES_OFFERED_MAX
        && offered.iter().all(|name| hardpoint_name_ok(name))
        && offered
            .iter()
            .enumerate()
            .all(|(i, name)| !offered[..i].contains(name))
}

/// The card's bounds. `Err` names the first field out of bounds.
pub fn validate_hardpoints(card: &AdminHardpoints) -> Result<(), String> {
    if !contract_ok(&card.contract) {
        return Err("contract".to_string());
    }
    if card.slots.len() > HARDPOINT_SLOTS_MAX {
        return Err("slots".to_string());
    }
    let mut seen_slots = BTreeSet::new();
    for (index, slot) in card.slots.iter().enumerate() {
        let at = |field: &str| format!("slots.{index}.{field}");
        if !hardpoint_name_ok(&slot.slot) || !seen_slots.insert(slot.slot.as_str()) {
            return Err(at("slot"));
        }
        if slot
            .selected
            .as_deref()
            .is_some_and(|id| !hardpoint_name_ok(id))
        {
            return Err("slot.selected".into());
        }
        if !contract_ok(&slot.contract) {
            return Err(at("contract"));
        }
        if !hardpoint_name_ok(&slot.built_in) || !slot.built_ins.contains(&slot.built_in) {
            return Err(at("built_in"));
        }
        if slot.built_ins.len() > HARDPOINT_IMPLEMENTATIONS_MAX
            || !slot.built_ins.iter().all(|name| hardpoint_name_ok(name))
        {
            return Err(at("built_ins"));
        }
        if !hardpoint_name_ok(&slot.leg) || slot.budget_p50_ms > slot.budget_p90_ms {
            return Err(at("leg"));
        }
        if matches!(
            (slot.live_p50_ms, slot.live_p90_ms),
            (Some(_), None) | (None, Some(_))
        ) || matches!(
            (slot.live_p50_ms, slot.live_p90_ms),
            (Some(p50), Some(p90)) if p50 > p90
        ) {
            return Err(at("live_latency"));
        }
        if slot.implementations.len() > HARDPOINT_IMPLEMENTATIONS_MAX {
            return Err(at("implementations"));
        }
        let mut seen_impls = BTreeSet::new();
        for (entry_index, entry) in slot.implementations.iter().enumerate() {
            if !implementation_ok(entry) || !seen_impls.insert(entry.id.as_str()) {
                return Err(at(&format!("implementations.{entry_index}")));
            }
        }
        if slot.last_bind.as_ref().is_some_and(|bind| !bind_ok(bind)) {
            return Err(at("last_bind"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> AdminHardpoints {
        AdminHardpoints {
            protocol_version: 6,
            observed_at_ms: 9_u64.into(),
            contract: "hardpoint.v1 1.0".to_string(),
            slots: vec![AdminHardpointSlot {
                selected: None,
                slot: "tts".to_string(),
                contract: "hardpoint.tts 1.0".to_string(),
                built_in: "qwen3-worker".to_string(),
                built_ins: vec!["qwen3-worker".to_string()],
                leg: "first_text_to_first_audio".to_string(),
                budget_p50_ms: 400,
                budget_p90_ms: 850,
                live_p50_ms: None,
                live_p90_ms: None,
                implementations: vec![AdminHardpointImplementation {
                    id: "wyoming-kokoro".to_string(),
                    provenance: Some("first_party".to_string()),
                    transport: Some("wyoming".to_string()),
                    admission: "admitted".to_string(),
                    reason: None,
                    fallback: Some("qwen3-worker".to_string()),
                    budget_p90_ms: Some(850),
                    memory_peak_mb: Some(600),
                    enabled: true,
                }],
                last_bind: Some(AdminHardpointBind {
                    loadout: "default".to_string(),
                    desired: "wyoming-kokoro".to_string(),
                    source: "hardpoints".to_string(),
                    effective: "qwen3-worker".to_string(),
                    provenance: "built_in".to_string(),
                    state: "degraded".to_string(),
                    reason: Some("qualification_failed".to_string()),
                    qualification: "failed".to_string(),
                    qualification_ms: Some(12),
                    over_budget: false,
                    bound_at_ms: 8_u64.into(),
                    voice_check: None,
                    voice: None,
                }),
            }],
        }
    }

    #[test]
    fn a_card_within_bounds_validates() {
        assert_eq!(validate_hardpoints(&card()), Ok(()));
    }

    /// An implementation that died mid-session reads `unavailable` with its reason.
    #[test]
    fn an_unavailable_bind_names_why() {
        let mut gone = card();
        let bind = gone.slots[0].last_bind.as_mut().unwrap();
        bind.state = "unavailable".to_string();
        bind.reason = Some("implementation_unavailable".to_string());
        bind.qualification = "passed".to_string();
        assert_eq!(validate_hardpoints(&gone), Ok(()));
        gone.slots[0].last_bind.as_mut().unwrap().reason = None;
        assert_eq!(
            validate_hardpoints(&gone),
            Err("slots.0.last_bind".to_string())
        );
    }

    #[test]
    fn closed_words_and_the_joins_are_enforced() {
        let mut bad = card();
        bad.slots[0].implementations[0].admission = "refused".to_string();
        assert_eq!(
            validate_hardpoints(&bad),
            Err("slots.0.implementations.0".to_string()),
            "a refusal names its reason"
        );
        let mut bad = card();
        bad.slots[0].last_bind.as_mut().unwrap().reason = None;
        assert_eq!(
            validate_hardpoints(&bad),
            Err("slots.0.last_bind".to_string()),
            "a degraded bind says why"
        );
        let mut bad = card();
        bad.slots[0].built_in = "kokoro".to_string();
        assert_eq!(
            validate_hardpoints(&bad),
            Err("slots.0.built_in".to_string())
        );
        let mut bad = card();
        bad.contract = "hardpoint.v1".to_string();
        assert_eq!(validate_hardpoints(&bad), Err("contract".to_string()));
        let mut bad = card();
        bad.slots[0].implementations[0].id = "tcp://127.0.0.1:10210".to_string();
        assert_eq!(
            validate_hardpoints(&bad),
            Err("slots.0.implementations.0".to_string()),
            "an endpoint is never a name"
        );
    }

    /// A bind names the voice it speaks in by name; a path or an endpoint is refused.
    #[test]
    fn a_bind_voice_is_a_name() {
        let with = |voice: &str| {
            let mut card = card();
            card.slots[0].last_bind.as_mut().unwrap().voice = Some(voice.to_string());
            validate_hardpoints(&card)
        };
        assert_eq!(with("operator"), Ok(()));
        for bad in ["voices/operator.safetensors", "tcp://127.0.0.1:10220", ""] {
            assert_eq!(
                with(bad),
                Err("slots.0.last_bind".to_string()),
                "{bad:?} is not a voice name"
            );
        }
    }

    /// A voice check's words are closed and its joins hold; an endpoint is never a voice name.
    #[test]
    fn a_voice_check_is_bounded() {
        let check = |verdict: &str| AdminHardpointVoiceCheck {
            verdict: verdict.to_string(),
            configured: Some("nova".to_string()),
            matched: Some("alloy".to_string()),
            method: Some("bytes".to_string()),
            unchecked: None,
            references: 1,
            ms: 640,
            offered: Vec::new(),
        };
        let with = |voice_check: AdminHardpointVoiceCheck| {
            let mut card = card();
            card.slots[0].last_bind.as_mut().unwrap().voice_check = Some(voice_check);
            validate_hardpoints(&card)
        };
        assert_eq!(with(check("fell_back")), Ok(()));
        let own = AdminHardpointVoiceCheck {
            matched: None,
            method: None,
            ..check("own_voice")
        };
        assert_eq!(with(own.clone()), Ok(()));
        let unchecked = AdminHardpointVoiceCheck {
            verdict: "unchecked".to_string(),
            configured: None,
            unchecked: Some("no_reference_voices".to_string()),
            references: 0,
            ..own.clone()
        };
        assert_eq!(with(unchecked.clone()), Ok(()));
        let same = AdminHardpointVoiceCheck {
            configured: None,
            ..check("same_as_reference")
        };
        assert_eq!(with(same), Ok(()));
        let last_bind = Err("slots.0.last_bind".to_string());
        for (bad, why) in [
            (check("sounds_fine"), "a closed verdict"),
            (
                check("same_as_reference"),
                "same_as_reference never knows the configured voice",
            ),
            (
                AdminHardpointVoiceCheck {
                    configured: None,
                    ..check("fell_back")
                },
                "fell_back names the configured voice",
            ),
            (
                AdminHardpointVoiceCheck {
                    method: Some("ears".to_string()),
                    ..check("fell_back")
                },
                "a closed method",
            ),
            (
                AdminHardpointVoiceCheck {
                    matched: Some("alloy".to_string()),
                    ..own.clone()
                },
                "own_voice matched nothing",
            ),
            (
                AdminHardpointVoiceCheck {
                    unchecked: None,
                    ..unchecked.clone()
                },
                "unchecked says why",
            ),
            (
                AdminHardpointVoiceCheck {
                    matched: Some("tcp://127.0.0.1:10240".to_string()),
                    ..check("fell_back")
                },
                "an endpoint is never a voice name",
            ),
        ] {
            assert_eq!(with(bad), last_bind, "{why}");
        }
    }

    /// The server's voice list rides the check as names only: bounded, no repeats, never a path;
    /// an older gateway's check without it still reads.
    #[test]
    fn a_voice_checks_offered_list_is_names_bounded_and_unrepeated() {
        let own = |offered: Vec<String>| AdminHardpointVoiceCheck {
            verdict: "own_voice".to_string(),
            configured: Some("af_heart".to_string()),
            matched: None,
            method: None,
            unchecked: None,
            references: 1,
            ms: 640,
            offered,
        };
        let with = |voice_check: AdminHardpointVoiceCheck| {
            let mut card = card();
            card.slots[0].last_bind.as_mut().unwrap().voice_check = Some(voice_check);
            validate_hardpoints(&card)
        };
        let names = |list: &[&str]| list.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
        assert_eq!(
            with(own(names(&["af_heart", "am_echo", "bf_emma"]))),
            Ok(())
        );
        assert_eq!(with(own(Vec::new())), Ok(()));
        let full: Vec<String> = (0..HARDPOINT_VOICES_OFFERED_MAX)
            .map(|i| format!("v{i}"))
            .collect();
        assert_eq!(with(own(full.clone())), Ok(()));
        let last_bind = Err("slots.0.last_bind".to_string());
        let mut over = full;
        over.push("one-more".to_string());
        assert_eq!(with(own(over)), last_bind, "at most the bound");
        assert_eq!(
            with(own(names(&["af_heart", "af_heart"]))),
            last_bind,
            "no repeats"
        );
        assert_eq!(
            with(own(names(&["voices/fox.safetensors"]))),
            last_bind,
            "a name, never a path"
        );
        // The wire: absent when empty, and an older gateway's check (no `offered`) reads as an empty list.
        let wire = serde_json::to_value(own(Vec::new())).unwrap();
        assert!(wire.get("offered").is_none(), "{wire}");
        let back: AdminHardpointVoiceCheck = serde_json::from_value(wire).unwrap();
        assert!(back.offered.is_empty());
        let listed = serde_json::to_value(own(names(&["af_heart"]))).unwrap();
        assert_eq!(listed["offered"], serde_json::json!(["af_heart"]));
    }

    #[test]
    fn live_latencies_must_be_paired_and_ordered_and_enabled_defaults_true() {
        let mut ok = card();
        ok.slots[0].live_p50_ms = Some(120);
        ok.slots[0].live_p90_ms = Some(240);
        assert_eq!(validate_hardpoints(&ok), Ok(()));

        let mut unpaired = card();
        unpaired.slots[0].live_p50_ms = Some(120);
        assert_eq!(
            validate_hardpoints(&unpaired),
            Err("slots.0.live_latency".to_string())
        );

        let mut inverted = card();
        inverted.slots[0].live_p50_ms = Some(300);
        inverted.slots[0].live_p90_ms = Some(200);
        assert_eq!(
            validate_hardpoints(&inverted),
            Err("slots.0.live_latency".to_string())
        );

        let mut wire = serde_json::to_value(card()).unwrap();
        wire["slots"][0]["implementations"][0]
            .as_object_mut()
            .unwrap()
            .remove("enabled");
        let decoded: AdminHardpoints = serde_json::from_value(wire).unwrap();
        assert!(decoded.slots[0].implementations[0].enabled);
        assert!(hardpoint_id_ok("wyoming-kokoro"));
        assert!(!hardpoint_id_ok("../escape"));
        assert!(!hardpoint_id_ok("a..b"));
        assert!(!hardpoint_name_ok("."));
        assert!(!hardpoint_name_ok(".."));
        assert!(!hardpoint_name_ok(".hidden"));
        assert!(!hardpoint_name_ok("a..b"));
        assert!(!contract_ok("hardpoint.tts +1.+0"));
        for slot in HARDPOINT_MODEL_SLOTS {
            assert!(hardpoint_model_slot_ok(slot));
        }
        assert!(!hardpoint_model_slot_ok("unknown"));
        assert!(hardpoint_model_id_ok("qwen3-worker"));
        assert!(!hardpoint_model_id_ok("bad\u{202E}id"));
        assert!(!hardpoint_model_id_ok("bad id"));
        assert!(!hardpoint_model_id_ok(
            &"a".repeat(HARDPOINT_MODEL_ID_MAX + 1)
        ));
        assert!(hardpoint_pinned_digest_ok("sha256:pin-qwen3"));
        assert!(!hardpoint_pinned_digest_ok("sha256:bad\u{202E}hex"));
        assert!(!hardpoint_pinned_digest_ok("sha256:../escape"));
        assert!(hardpoint_sha256_digest_ok(&format!(
            "sha256:{}",
            "a".repeat(64)
        )));
        assert!(!hardpoint_sha256_digest_ok(&format!(
            "sha256:{}",
            "A".repeat(64)
        )));
        assert!(!hardpoint_sha256_digest_ok("sha256:short"));

        let mut dup_slot = card();
        let clone_slot = dup_slot.slots[0].clone();
        dup_slot.slots.push(clone_slot);
        assert_eq!(validate_hardpoints(&dup_slot), Err("slots.1.slot".into()));

        let mut dup_impl = card();
        let clone_impl = dup_impl.slots[0].implementations[0].clone();
        dup_impl.slots[0].implementations.push(clone_impl);
        assert_eq!(
            validate_hardpoints(&dup_impl),
            Err("slots.0.implementations.1".into())
        );
    }
}
