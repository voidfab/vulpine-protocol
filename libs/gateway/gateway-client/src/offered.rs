//! (NOT DONE; in the Rust client):
//! the additive client controls and the gateway feature (in its hello's
//! `features`, offered only) that says it reads each. A gateway whose hello
//! lacks the feature predates the control and would refuse the frame as an
//! invalid control (`invalid_json`), so to it the control is never sent:
//! [`crate::GatewayClient::send`] refuses it with
//! [`crate::ClientError::NotOffered`].: the tables are
//! `vulpine_protocol`'s, re-exported here; the TypeScript Client Core reads
//! the same rows from libs/gateway/gateway-protocol-ts/src/wire.ts, generated from them.

pub use vulpine_protocol::offered::{OFFERED_CONTROLS, OFFERED_FIELDS};
use vulpine_protocol::ClientControl;

/// Whether a control of `control_type` may go to a gateway that offered
/// `offered`: a core control always may; an additive one only when its
/// feature is offered.
pub fn control_offered(control_type: &str, offered: &[String]) -> bool {
    OFFERED_CONTROLS
        .iter()
        .find(|(control, _)| *control == control_type)
        .is_none_or(|(_, feature)| offered.iter().any(|name| name.as_str() == *feature))
}

/// The wire `type` of a control.
pub(crate) fn control_type(control: &ClientControl) -> Option<String> {
    let wire = serde_json::to_value(control).ok()?;
    wire.get("type")?.as_str().map(str::to_owned)
}

/// The first additive member `control` carries (set, not null) that a
/// gateway which offered `offered` would drop, as `control.member`; `None`
/// when every member it carries is offered.
pub fn unoffered_field(control: &ClientControl, offered: &[String]) -> Option<String> {
    let wire = serde_json::to_value(control).ok()?;
    let control_type = wire.get("type")?.as_str()?;
    OFFERED_FIELDS
        .iter()
        .filter(|(field, _)| {
            field.split_once('.').is_some_and(|(owner, member)| {
                owner == control_type && wire.get(member).is_some_and(|value| !value.is_null())
            })
        })
        .find(|(_, feature)| !offered.iter().any(|name| name.as_str() == *feature))
        .map(|(field, _)| (*field).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_core_control_always_goes_and_an_additive_one_only_when_offered() {
        assert!(control_offered("get_state", &[]));
        assert!(control_offered("text_utterance", &[]));
        for (control, feature) in OFFERED_CONTROLS {
            assert!(!control_offered(control, &[]), "{control}");
            assert!(control_offered(control, &[(*feature).to_owned()]));
        }
        assert_eq!(
            control_type(&ClientControl::ObserveSession { session_id: None }).as_deref(),
            Some("observe_session")
        );
    }

    #[test]
    fn a_member_goes_only_to_a_gateway_that_offers_it() {
        let asked = ClientControl::ListSessions {
            request_id: Some("card-1".into()),
        };
        assert_eq!(
            unoffered_field(&asked, &["list_sessions".to_owned()]).as_deref(),
            Some("list_sessions.request_id")
        );
        assert_eq!(
            unoffered_field(
                &asked,
                &[
                    "list_sessions".to_owned(),
                    "list_sessions_request_id".to_owned()
                ]
            ),
            None
        );
        // The bare frame carries no member, so it goes as before.
        let bare = ClientControl::ListSessions { request_id: None };
        assert_eq!(unoffered_field(&bare, &["list_sessions".to_owned()]), None);
        // A control the table does not name is never refused here.
        assert_eq!(unoffered_field(&ClientControl::GetState, &[]), None);
    }
}
