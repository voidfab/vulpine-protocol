//! Reach: which reach route carries a frontend's connection, as its hello
//! names it and the Admin's Live sessions row shows it ("a client Mac, iroh direct, 41 ms"). Closed words and a fleet
//! label only: an address, a key, a ticket or a mail never passes [`ClientReach::bounded`]. The Client Core applies
//! the same rule (libs/gateway/gateway-client-ts/src/reach.ts).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The route words a hello may name (route words; `tcp` since). A relay route listed by a
/// row's own name is sent under one of these: the row's name when it is one, else the row's kind.
pub const REACH_ROUTES: &[&str] = &[
    "lan",
    "iroh",
    "headscale",
    "wireguard",
    "cloudflare",
    "ssh",
    "command",
    "tcp",
];
/// The path words: `direct` and `relay` are iroh's; `lan` and `ssh` name the carrier itself.
pub const REACH_VIAS: &[&str] = &["direct", "relay", "lan", "ssh"];
/// A round trip past this is no measurement (ten minutes).
pub const REACH_RTT_MAX_MS: u32 = 600_000;
const LABEL_MAX_CHARS: usize = 32;

/// Reach: the reach route a frontend's connection rides, as
/// the frontend's shell knows it from its relay: the route kind (`iroh`,
/// `ssh`, ...), the path it took (`direct`, `relay`, `lan`, `ssh`), the
/// path's round trip when the route measures one, and the fleet label of the
/// machine it came from. Absent from a hello that predates it and from a
/// frontend whose shell does not know its route.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[cfg_attr(feature = "json-schema", derive(schemars::JsonSchema))]
#[ts(export)]
pub struct ClientReach {
    pub route: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub via: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub rtt_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub from: Option<String>,
}

/// A fleet label (`a client Mac`, `pc1`): letters, digits, spaces, `.`, `_` and
/// `-`, at most 32 characters, starting with a letter (so never an IPv4
/// address, and a `:` or `@` never passes).
pub fn reach_label(value: &str) -> Option<String> {
    let label = value.trim();
    let shaped = label.chars().count() <= LABEL_MAX_CHARS
        && label.starts_with(|c: char| c.is_ascii_alphabetic())
        && label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'));
    shaped.then(|| label.to_string())
}

impl ClientReach {
    /// What the gateway keeps of a sent reach: a known route kind (else
    /// nothing), a known path word, a sane round trip and a fleet label.
    pub fn bounded(&self) -> Option<ClientReach> {
        let route = REACH_ROUTES.iter().find(|known| **known == self.route)?;
        let via = self
            .via
            .as_deref()
            .and_then(|via| REACH_VIAS.iter().find(|known| **known == via));
        Some(ClientReach {
            route: (*route).to_string(),
            via: via.map(|via| (*via).to_string()),
            rtt_ms: self.rtt_ms.filter(|ms| *ms <= REACH_RTT_MAX_MS),
            from: self.from.as_deref().and_then(reach_label),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClientControl, FrontendCapabilities};
    use serde_json::json;

    fn reach(
        route: &str,
        via: Option<&str>,
        rtt_ms: Option<u32>,
        from: Option<&str>,
    ) -> ClientReach {
        ClientReach {
            route: route.into(),
            via: via.map(Into::into),
            rtt_ms,
            from: from.map(Into::into),
        }
    }

    #[test]
    fn a_hello_without_reach_still_decodes_and_keeps_its_shape() {
        let old = json!({"type": "hello", "client": "classic-glyph", "owner": {"mode": "fresh"},
            "capabilities": {"protocol_version": 5, "audio": null, "tools": [], "avatar_actions": []}});
        let ClientControl::Hello { capabilities, .. } =
            serde_json::from_value::<ClientControl>(old).expect("an old hello decodes")
        else {
            panic!("a hello");
        };
        assert_eq!(capabilities.reach, None);
        let written = serde_json::to_value(&capabilities).expect("written");
        assert!(written.get("reach").is_none(), "{written}");
    }

    #[test]
    fn a_hello_with_reach_round_trips() {
        let sent = json!({"protocol_version": 5, "audio": null, "tools": [], "avatar_actions": [],
            "reach": {"route": "iroh", "via": "direct", "rtt_ms": 41, "from": "the laptop"}});
        let capabilities: FrontendCapabilities = serde_json::from_value(sent).expect("decodes");
        assert_eq!(
            capabilities.reach,
            Some(reach("iroh", Some("direct"), Some(41), Some("the laptop")))
        );
        let again = serde_json::to_value(&capabilities).expect("written");
        assert_eq!(
            again["reach"],
            json!({"route": "iroh", "via": "direct", "rtt_ms": 41, "from": "the laptop"})
        );
    }

    #[test]
    fn bounded_keeps_closed_words_and_a_fleet_label_never_an_address() {
        let full = reach("iroh", Some("relay"), Some(118), Some("pc1"));
        assert_eq!(full.bounded(), Some(full.clone()));
        assert_eq!(
            reach("lan", Some("teleport"), Some(REACH_RTT_MAX_MS + 1), None).bounded(),
            Some(reach("lan", None, None, None))
        );
        for from in [
            "10.20.0.64",
            "someone@laptop",
            "fe80::1",
            "ws://mini:8780",
            &"a".repeat(33),
        ] {
            assert_eq!(
                reach("iroh", None, None, Some(from)).bounded(),
                Some(reach("iroh", None, None, None)),
                "{from}"
            );
        }
        assert_eq!(
            reach("tcp", None, Some(38), None).bounded(),
            Some(reach("tcp", None, Some(38), None)),
            " R4's tcp route"
        );
        for route in ["203.0.113.9", "IROH", "iroh ", "", "my-row"] {
            assert_eq!(
                reach(route, Some("direct"), None, None).bounded(),
                None,
                "{route}"
            );
        }
    }
}
