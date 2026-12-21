//! The push tokens a phone registers with `wake_token`, moved out of `lib.rs`.
//!
//! (follows): a second kind, `alert`, is the app's standard remote-notification
//! token: the gateway sends one Needs-you alert to it per new ask while the owner's link is down. A phone sends that
//! kind only to a gateway whose hello offers [`NEEDS_YOU_ALERT_FEATURE`] (an older gateway refuses an unknown kind).

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The gateway feature that says this gateway takes `wake_token {kind: "alert"}` and sends Needs-you alerts to it.
pub const NEEDS_YOU_ALERT_FEATURE: &str = "needs_you_alert";

/// The feature that says this gateway takes `wake_token {kind: "webpush"}` (a browser's
/// push subscription). To a client that declared it the gateway sends [`crate::ServerEvent::WebPushKey`] once at
/// session start, while its Web Push is on: the key (base64url, an uncompressed P-256 point) the browser subscribes
/// under. No event means Web Push is off at this gateway.
pub const WEB_PUSH_FEATURE: &str = "web_push";

/// Which wake a [`crate::ClientControl::WakeToken`] registers.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WakeTokenKind {
    /// Apple's PushToTalk ephemeral APNs token (lower-case hex).
    Pushtotalk,
    /// The app's remote-notification token (lower-case hex), for the Needs-you alert push. Sent
    /// only to a gateway that offers [`NEEDS_YOU_ALERT_FEATURE`].
    Alert,
    /// A browser's Web Push subscription: `token` is the subscription's endpoint URL, on a push
    /// service the gateway allows. The gateway sends it one push with no body when a reply is held for the owner
    /// after its link is gone. Sent only to a gateway that offers [`WEB_PUSH_FEATURE`].
    Webpush,
}

/// Which APNs environment a [`crate::ClientControl::WakeToken`]'s token was issued for: `sandbox`
/// for a development-signed build, `production` for TestFlight and the App Store.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WakeTokenEnvironment {
    Sandbox,
    Production,
}

/// A device's push token. A credential: never in diagnostics.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[serde(transparent)]
#[ts(export)]
pub struct PushWakeToken(pub String);

impl fmt::Debug for PushWakeToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PushWakeToken([REDACTED])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_alert_kind_is_a_snake_case_word_beside_pushtotalk() {
        assert_eq!(
            serde_json::to_string(&WakeTokenKind::Alert).unwrap(),
            r#""alert""#
        );
        assert_eq!(
            serde_json::from_str::<WakeTokenKind>(r#""pushtotalk""#).unwrap(),
            WakeTokenKind::Pushtotalk
        );
        assert_eq!(
            serde_json::to_string(&WakeTokenKind::Webpush).unwrap(),
            r#""webpush""#
        );
        assert_eq!(
            format!("{:?}", PushWakeToken("ab".repeat(32))),
            "PushWakeToken([REDACTED])"
        );
    }
}
