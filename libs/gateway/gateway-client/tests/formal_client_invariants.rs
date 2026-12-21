use std::time::Duration;

use serde_json::json;
use vulpine_client::hardpoint_transition::{
    parse_hardpoint_slot_snapshot, reduce_hardpoint_transition, HardpointSlotKind,
    HardpointSlotSnapshot, HardpointTransitionAction, HardpointTransitionState,
};
use vulpine_client::{
    check_gateway_url, route_kind, Backoff, BackoffPolicy, ClientEvent, ObserveFollow, OwnerStore,
    RouteKind,
};
use vulpine_protocol::{ClientOwnerReceipt, ServerEvent};

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

#[test]
fn fv110_url_and_route_kind_reject_port_zero_bad_ipv6_and_backslash() {
    for bad in [
        "ws://127.0.0.1:0",
        "wss://example.org:0/ws",
        "ws://127.0.0.1:notaport",
        "ws://[not-ipv6]:8780",
        "ws://good.example\\evil.example:8780",
        "ws://-bad.example:8780",
        "ws://bad..example:8780",
        "ws://user:pass@127.0.0.1:8780",
    ] {
        assert_eq!(route_kind(bad), RouteKind::Invalid, "route_kind: {bad}");
        assert!(
            check_gateway_url(bad).is_err(),
            "check_gateway_url must reject {bad}"
        );
    }
    assert_eq!(route_kind("ws://[::1]:8780"), RouteKind::Loopback);
    assert_eq!(
        route_kind("wss://gateway.example:443/ws"),
        RouteKind::Remote
    );
}

#[test]
fn fv110_backoff_never_overflows_with_extreme_durations() {
    let mut rng = SplitMix64::new(0xf110_bacc_0003);
    for _ in 0..100 {
        let initial = Duration::from_millis(rng.next_u64() % 10_000 + 1);
        let max = Duration::from_secs(rng.next_u64() % 3_600 + 1);
        let mut b = Backoff::new(BackoffPolicy {
            initial,
            factor: 1.5,
            max,
            jitter_percent: 20,
        });
        for _ in 0..32 {
            let d = b.next_delay();
            assert!(d <= max.max(initial));
        }
    }
    let mut extreme = Backoff::new(BackoffPolicy {
        initial: Duration::from_secs(1),
        factor: f64::INFINITY,
        max: Duration::MAX,
        jitter_percent: 100,
    });
    let _ = extreme.next_delay();
}

#[test]
fn fv110_observe_follow_caps_tracked_replies_and_bytes() {
    let mut follow = ObserveFollow::new(None);
    follow.on_event(&ClientEvent::Server(Box::new(
        ServerEvent::ObserveStarted {
            session_id: "s1".into(),
        },
    )));
    for i in 0..200 {
        follow.on_event(&ClientEvent::Server(Box::new(ServerEvent::Observed {
            session_id: "s1".into(),
            event: Box::new(ServerEvent::AssistantDelta {
                turn_id: format!("t-{i}"),
                delta: "x".repeat(4_096),
            }),
        })));
    }
    let step = follow.on_event(&ClientEvent::Server(Box::new(ServerEvent::Observed {
        session_id: "s1".into(),
        event: Box::new(ServerEvent::TurnCompleted {
            turn_id: "t-199".into(),
        }),
    })));
    assert!(step.lines.is_empty());

    for _ in 0..100 {
        follow.on_event(&ClientEvent::Server(Box::new(ServerEvent::Observed {
            session_id: "s1".into(),
            event: Box::new(ServerEvent::AssistantDelta {
                turn_id: "t-0".into(),
                delta: "a".repeat(8_192),
            }),
        })));
    }
    let step0 = follow.on_event(&ClientEvent::Server(Box::new(ServerEvent::Observed {
        session_id: "s1".into(),
        event: Box::new(ServerEvent::TurnCompleted {
            turn_id: "t-0".into(),
        }),
    })));
    assert_eq!(step0.lines.len(), 1);
    assert!(step0.lines[0].len() <= 256 * 1024 + 32);
}

#[test]
fn fv110_hardpoint_parse_caps_options_and_reducer_validates_prior_model() {
    let mut options = Vec::new();
    for i in 0..300 {
        options.push(json!({
            "model_id": format!("model-{i}"),
            "provider": "built-in",
            "runtime": "in_process",
            "pin_status": "pinned",
            "compatible": true,
            "is_attached": i == 0
        }));
    }
    let too_many = json!({
        "slot": "stt",
        "options": options
    });
    assert!(parse_hardpoint_slot_snapshot(&too_many).is_err());

    let state = HardpointTransitionState::default();
    let bad_snap = HardpointSlotSnapshot {
        slot: HardpointSlotKind::Stt,
        attached_model_id: Some("whisper-v3".into()),
        prior_working_model_id: Some("../evil/model".into()),
        options: vec![],
    };
    let next = reduce_hardpoint_transition(
        &state,
        HardpointTransitionAction::OpenSlot { snapshot: bad_snap },
    );
    assert!(next.last_error.is_some());
    assert_ne!(
        next.prior_working_model_id.as_deref(),
        Some("../evil/model")
    );
}

#[cfg(unix)]
#[test]
fn fv110_owner_store_rejects_hardlink_and_symlink_dir() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = std::env::temp_dir().join(format!("fv110-owner-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let store = OwnerStore::in_state_root(&root, "client-a").unwrap();
    let receipt = ClientOwnerReceipt {
        owner_id: "owner-1".into(),
        resume_token: "resume-1".into(),
        lease_generation: 1,
    };
    store.save("ws://127.0.0.1:8780", &receipt).unwrap();
    let alias = root.join("alias.json");
    std::fs::hard_link(store.path(), &alias).unwrap();
    assert!(store.load("ws://127.0.0.1:8780").is_err());
    std::fs::remove_file(&alias).unwrap();
    assert_eq!(
        store.load("ws://127.0.0.1:8780").unwrap(),
        Some(receipt.clone())
    );

    let real_dir = root.join("real-dir");
    std::fs::create_dir_all(&real_dir).unwrap();
    std::fs::set_permissions(&real_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let sym_dir = root.join("sym-dir");
    std::os::unix::fs::symlink(&real_dir, &sym_dir).unwrap();
    let sym_store = OwnerStore::at(sym_dir.join("owner.json"));
    assert!(sym_store.save("ws://127.0.0.1:8780", &receipt).is_err());

    let _ = std::fs::remove_dir_all(&root);
}
