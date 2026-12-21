use super::*;
use serde_json::{json, Value};

#[test]
fn ui_capabilities_declare_vigil_ui_with_no_audio() {
    let wire = serde_json::to_value(ui_capabilities()).unwrap();
    assert_eq!(wire["kind"], "vigil");
    assert_eq!(wire["role"], "ui");
    assert_eq!(wire["protocol_version"], PROTOCOL_VERSION);
    assert_eq!(wire["audio"], Value::Null, "text-only");
    let pcm = serde_json::to_value(pcm_audio()).unwrap();
    assert_eq!(pcm["sample_rates_hz"], json!([24_000]));
    assert_eq!(pcm["playback_ack"], false);
    assert_eq!(wire["features"], json!(CLIENT_FEATURES));
    assert!(wire.get("render_kinds").is_none(), "absent = none");
    assert!(wire.get("avatar_vocabulary").is_none());
}

#[test]
fn declared_render_kinds_ride_the_hello() {
    let capabilities = FrontendCapabilities {
        render_kinds: Some(vec!["bar.v1".into(), "table.v1".into()]),
        ..ui_capabilities()
    };
    let wire = serde_json::to_value(capabilities).unwrap();
    assert_eq!(wire["render_kinds"], json!(["bar.v1", "table.v1"]));
}

#[test]
fn an_unnamed_workspace_goes_out_empty_so_the_gateways_default_applies() {
    for agent in ["operator", "scout", ""] {
        let wire = serde_json::to_value(SessionRequest::agent(agent).control()).unwrap();
        assert_eq!(wire["type"], "start_session");
        assert_eq!(wire["agent"], agent);
        assert_eq!(
            wire["workspace"], "",
            "agent {agent:?}: the gateway's default_workspace applies"
        );
        assert_eq!(wire["persona"], serde_json::Value::Null);
    }
    for named in ["/srv/agents/scout", "catalog/agents/operator", "~"] {
        let request = SessionRequest {
            workspace: Some(named.to_owned()),
            ..SessionRequest::agent("scout")
        };
        let wire = serde_json::to_value(request.control()).unwrap();
        assert_eq!(
            wire["workspace"], named,
            "a named workspace is sent unchanged"
        );
    }
}

#[test]
fn the_authority_gets_port_80_only_when_absent() {
    assert_eq!(
        gateway_authority("ws://127.0.0.1:8780/ws").unwrap(),
        "127.0.0.1:8780"
    );
    assert_eq!(
        gateway_authority("ws://gateway.local").unwrap(),
        "gateway.local:80"
    );
    assert_eq!(gateway_authority("ws://[::1]:8780").unwrap(), "[::1]:8780");
    assert_eq!(gateway_authority("ws://[::1]/x").unwrap(), "[::1]:80");
}

#[test]
fn urls_the_worker_cannot_dial_are_refused() {
    assert_eq!(check_gateway_url("ws://127.0.0.1:8780"), Ok(()));
    assert_eq!(check_gateway_url("ws://127.0.0.1:8780/ws?x=1"), Ok(()));
    for bad in [
        "http://127.0.0.1:8780",
        "ws://user:secret@127.0.0.1:8780",
        "wss://user:secret@gateway.example",
        "ws:///path",
        "wss:///path",
    ] {
        assert!(
            matches!(check_gateway_url(bad), Err(ClientError::InvalidUrl(_))),
            "{bad}"
        );
    }
    assert_eq!(check_gateway_url("wss://gateway.example").is_ok(), TLS);
}

#[cfg(feature = "rustls-tls")]
#[test]
fn a_wss_authority_defaults_to_port_443() {
    assert_eq!(
        gateway_authority("wss://gateway.example/ws").unwrap(),
        "gateway.example:443"
    );
    assert_eq!(
        gateway_authority("wss://gateway.example:8443").unwrap(),
        "gateway.example:8443"
    );
}

#[test]
fn an_observed_answer_carries_the_observed_owner_as_a_resume() {
    let control = ClientControl::ObservedAnswer {
        session_id: "s1".into(),
        text: "yes".into(),
        owner: ClientOwnerHello::Resume {
            owner_id: "o1".into(),
            resume_token: "tok1".into(),
        },
    };
    let wire = serde_json::to_value(&control).unwrap();
    assert_eq!(wire["type"], "observed_answer");
    assert_eq!(wire["owner"]["mode"], "resume");
    assert!(!format!("{control:?}").contains("tok1"), "redacted");
}
