//! What the last reply of each read left out. Every gateway read goes through
//! `request_authenticated_admin`, which reads a reply row by row when it does not decode whole
//! (`crate::tolerant`); the rows it could not read are noted here per request kind,
//! replaced by the next reply of that kind (a whole reply clears them). `get_admin_unreadable`
//! hands them to the Admin, whose tab says "this card could not read <path>" over the rest.

use std::collections::BTreeMap;
use std::sync::Mutex;

pub use crate::tolerant::AdminUnreadable;
use vulpine_protocol::AdminRequest;

static LAST: Mutex<BTreeMap<String, Vec<AdminUnreadable>>> = Mutex::new(BTreeMap::new());

/// The request's own kind (`get_fleet`, ...): one slot per read, whatever the reply was.
pub fn request_kind(request: &AdminRequest) -> String {
    serde_json::to_value(request)
        .ok()
        .and_then(|value| {
            value
                .get("type")
                .and_then(|kind| kind.as_str().map(str::to_owned))
        })
        .unwrap_or_default()
}

/// Keeps `notes` as the request kind's last reply (empty clears it).
pub fn record(request_kind: &str, notes: Vec<AdminUnreadable>) {
    let Ok(mut last) = LAST.lock() else {
        return;
    };
    if notes.is_empty() {
        last.remove(request_kind);
    } else {
        last.insert(request_kind.to_string(), notes);
    }
}

/// Every row the last reply of each read left out, by request kind.
pub fn get_admin_unreadable() -> Vec<AdminUnreadable> {
    LAST.lock()
        .map(|last| last.values().flatten().cloned().collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(kind: &str, path: &str) -> AdminUnreadable {
        AdminUnreadable {
            kind: kind.into(),
            path: path.into(),
            problem: "missing field `x`".into(),
            dropped: "row".into(),
        }
    }

    #[test]
    fn the_next_whole_reply_of_a_kind_clears_its_notes() {
        record("test_pane_a", vec![note("fleet", "recent[1].what")]);
        record("test_pane_b", vec![note("pi_spend", "recent[0].output")]);
        let paths: Vec<String> = get_admin_unreadable()
            .into_iter()
            .map(|note| note.path)
            .collect();
        assert!(paths.contains(&"recent[1].what".to_string()));
        assert!(paths.contains(&"recent[0].output".to_string()));
        record("test_pane_a", Vec::new());
        let paths: Vec<String> = get_admin_unreadable()
            .into_iter()
            .map(|note| note.path)
            .collect();
        assert!(!paths.contains(&"recent[1].what".to_string()));
        record("test_pane_b", Vec::new());
    }

    #[test]
    fn a_request_kind_is_its_wire_type() {
        assert_eq!(request_kind(&AdminRequest::GetFleet), "get_fleet");
        assert_eq!(request_kind(&AdminRequest::GetPiSpend), "get_pi_spend");
    }
}
