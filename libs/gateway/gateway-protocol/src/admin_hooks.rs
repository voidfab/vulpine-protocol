//! See docs/contracts/hooks.v1.md: the Hook consumers card. One row per `hook_consumer`
//! Catalog entry under the runtime root (the brain's catalog): its kind, the boundaries it declares,
//! its admission (or the closed refusal reason), its switch (`enabled`, the one write: `SetHookConsumer`), whether a
//! session bound it since the gateway started, its deliveries counted by disposition and its newest receipts. Ids,
//! closed words, counts and ms only: never a url, a path, a secret or an event's payload. Wire names never contain
//! "token": the Admin socket's sanitizer rewrites any key or value that does.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::AdminDecimalU64;

/// The most consumer rows one answer carries.
pub const HOOK_CONSUMERS_MAX: usize = 32;
/// The most receipts one row carries (newest first).
pub const HOOK_RECEIPTS_MAX: usize = 8;
/// An id's bound (characters): a Catalog folder name.
pub const HOOK_NAME_MAX: usize = 64;
/// A receipt detail's bound (characters).
pub const HOOK_DETAIL_MAX: usize = 256;
/// `kind`'s closed words in this build.
pub const HOOK_KINDS: [&str; 2] = ["script", "webhook"];
/// The boundaries a consumer may declare in this build.
pub const HOOK_BOUNDARIES: [&str; 2] = ["session.start.after", "session.end.after"];
/// A row's `admission`.
pub const HOOK_ADMISSIONS: [&str; 2] = ["admitted", "refused"];
/// hooks.v1's closed refusal reasons a row may carry.
pub const HOOK_REASONS: [&str; 6] = [
    "unknown_consumer",
    "boundary_not_declared",
    "contract_unsupported",
    "capability_undeclared",
    "manifest_invalid",
    "transport_not_allowed",
];
/// hooks.v1's closed delivery dispositions for a Catalog consumer.
pub const HOOK_DISPOSITIONS: [&str; 6] = [
    "delivered",
    "dropped_busy",
    "dropped_invalid",
    "dropped_unavailable",
    "timed_out",
    "failed",
];

/// One disposition's count since the gateway started.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHookCount {
    /// One of `HOOK_DISPOSITIONS`.
    pub disposition: String,
    pub count: u32,
}

/// One delivery attempt's receipt.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHookReceipt {
    /// The attempt's id (the webhook's `webhook-id`).
    pub delivery_id: String,
    /// The boundary that fired.
    pub boundary: String,
    /// One of `HOOK_DISPOSITIONS`.
    pub disposition: String,
    /// The attempt's wall time.
    pub ms: u32,
    /// When it settled (Unix ms).
    pub at_ms: AdminDecimalU64,
    /// A bounded diagnostic (an exit status, an HTTP status), never the payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub detail: Option<String>,
}

/// One `hook_consumer` Catalog entry.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHookConsumer {
    /// The entry's id; a loadout registers it as `catalog:<id>`.
    pub id: String,
    /// `script` or `webhook`; absent when the manifest could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<String>,
    /// The boundaries it declares.
    pub boundaries: Vec<String>,
    /// `admitted` or `refused`.
    pub admission: String,
    /// The refusal's closed reason (one of `HOOK_REASONS`); absent when admitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
    /// Its deadline per delivery (ms); absent when refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub deadline_ms: Option<u32>,
    /// The Admin's switch: off drops every delivery `dropped_unavailable`, at once.
    pub enabled: bool,
    /// A session bound it since the gateway started.
    pub bound: bool,
    /// Its deliveries by disposition (the dispositions that occurred).
    pub counts: Vec<AdminHookCount>,
    /// Its newest receipts, newest first.
    pub recent: Vec<AdminHookReceipt>,
}

/// `GetHookConsumers` / `SetHookConsumer`'s answer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct AdminHookConsumers {
    pub protocol_version: u32,
    pub observed_at_ms: AdminDecimalU64,
    /// The contract and minor this gateway speaks (`hooks.v1 1.0`).
    pub contract: String,
    /// `[hooks] user_consumers`: off, no Catalog consumer is admitted or fires.
    pub user_consumers: bool,
    pub consumers: Vec<AdminHookConsumer>,
    /// Why the switch file could not be read (every consumer is then on, and the file is never overwritten).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub overlay_error: Option<String>,
}

/// A hook consumer id: 1 to 64 of `[a-z0-9_.-]`, not starting with a dot.
pub fn hook_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= HOOK_NAME_MAX
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'))
}

fn text_ok(text: &str, max: usize) -> bool {
    text.chars().count() <= max && !text.chars().any(char::is_control)
}

fn receipt_ok(receipt: &AdminHookReceipt) -> bool {
    receipt.delivery_id.len() == 36
        && HOOK_BOUNDARIES.contains(&receipt.boundary.as_str())
        && HOOK_DISPOSITIONS.contains(&receipt.disposition.as_str())
        && receipt.at_ms.get() > 0
        && receipt
            .detail
            .as_deref()
            .is_none_or(|detail| text_ok(detail, HOOK_DETAIL_MAX))
}

fn consumer_ok(row: &AdminHookConsumer) -> Result<(), &'static str> {
    if !hook_name_ok(&row.id) {
        return Err("id");
    }
    if row
        .kind
        .as_deref()
        .is_some_and(|kind| !HOOK_KINDS.contains(&kind))
    {
        return Err("kind");
    }
    if row.boundaries.len() > HOOK_BOUNDARIES.len()
        || !row
            .boundaries
            .iter()
            .all(|boundary| HOOK_BOUNDARIES.contains(&boundary.as_str()))
    {
        return Err("boundaries");
    }
    let refused = row.admission == "refused";
    if !HOOK_ADMISSIONS.contains(&row.admission.as_str())
        || refused != row.reason.is_some()
        || row
            .reason
            .as_deref()
            .is_some_and(|reason| !HOOK_REASONS.contains(&reason))
    {
        return Err("admission");
    }
    if row.counts.len() > HOOK_DISPOSITIONS.len()
        || !row
            .counts
            .iter()
            .all(|count| HOOK_DISPOSITIONS.contains(&count.disposition.as_str()))
    {
        return Err("counts");
    }
    if row.recent.len() > HOOK_RECEIPTS_MAX || !row.recent.iter().all(receipt_ok) {
        return Err("recent");
    }
    Ok(())
}

/// The card's bounds and closed words; `Err` names the first field out of bounds.
pub fn validate_hook_consumers(card: &AdminHookConsumers) -> Result<(), String> {
    if card.contract != "hooks.v1 1.0" {
        return Err("contract".to_string());
    }
    if card.consumers.len() > HOOK_CONSUMERS_MAX {
        return Err("consumers".to_string());
    }
    if card
        .overlay_error
        .as_deref()
        .is_some_and(|error| !text_ok(error, HOOK_DETAIL_MAX))
    {
        return Err("overlay_error".to_string());
    }
    for (index, row) in card.consumers.iter().enumerate() {
        consumer_ok(row).map_err(|field| format!("consumers.{index}.{field}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> AdminHookConsumers {
        AdminHookConsumers {
            protocol_version: 6,
            observed_at_ms: 9_u64.into(),
            contract: "hooks.v1 1.0".to_string(),
            user_consumers: true,
            consumers: vec![AdminHookConsumer {
                id: "session-log".to_string(),
                kind: Some("script".to_string()),
                boundaries: vec!["session.start.after".to_string()],
                admission: "admitted".to_string(),
                reason: None,
                deadline_ms: Some(2000),
                enabled: true,
                bound: true,
                counts: vec![AdminHookCount {
                    disposition: "delivered".to_string(),
                    count: 2,
                }],
                recent: vec![AdminHookReceipt {
                    delivery_id: "6f1c0a52-4a43-4f0e-9d0b-0d8a2b1e5c11".to_string(),
                    boundary: "session.start.after".to_string(),
                    disposition: "delivered".to_string(),
                    ms: 12,
                    at_ms: 8_u64.into(),
                    detail: None,
                }],
            }],
            overlay_error: None,
        }
    }

    #[test]
    fn the_card_holds_ids_closed_words_and_counts_only() {
        assert_eq!(validate_hook_consumers(&card()), Ok(()));
        let mut path = card();
        path.consumers[0].id = "../etc".to_string();
        assert_eq!(
            validate_hook_consumers(&path),
            Err("consumers.0.id".to_string())
        );
        let mut word = card();
        word.consumers[0].recent[0].disposition = "retried".to_string();
        assert_eq!(
            validate_hook_consumers(&word),
            Err("consumers.0.recent".to_string())
        );
        let mut unexplained = card();
        unexplained.consumers[0].admission = "refused".to_string();
        assert_eq!(
            validate_hook_consumers(&unexplained),
            Err("consumers.0.admission".to_string())
        );
        let mut control = card();
        control.consumers[0].recent[0].detail = Some("line\nbreak".to_string());
        assert!(validate_hook_consumers(&control).is_err());
    }
}
