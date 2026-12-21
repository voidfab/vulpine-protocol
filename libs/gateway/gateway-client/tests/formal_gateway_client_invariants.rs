use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::time::Instant;
use vulpine_client::hardpoint_transition::{
    decode_rpc_response, encode_apply_request, encode_preview_request,
    hardpoint_slot_health_summary_with_options, is_valid_model_id, is_valid_sha256_digest,
    parse_hardpoint_slot_snapshot_str, parse_hardpoint_transition_receipt_str,
    reduce_hardpoint_transition, HardpointModelOption, HardpointPinStatus,
    HardpointSlotHealthOptions, HardpointSlotKind, HardpointSlotSnapshot,
    HardpointTransitionAction, HardpointTransitionPhase, HardpointTransitionReceipt,
    HardpointTransitionState, MAX_TRANSITION_RPC_BYTES,
};
use vulpine_client::protocol::{ClientControl, ClientOwnerReceipt};
use vulpine_client::{
    check_gateway_url, control_offered, decode_text, gateway_authority, request_id_of, route_kind,
    unoffered_field, valid_client_name, Backoff, BackoffPolicy, Liveness, LivenessAction,
    LivenessPolicy, OwnerStore, OwnerStoreError, RouteKind, OFFERED_CONTROLS,
};

static SCRATCH_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next_u64() as usize) % items.len()]
    }

    fn weird_f64(&mut self) -> f64 {
        let edge = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -0.0,
            -2.0,
            0.5,
            1.0,
            1.5,
            1e308,
            f64::MIN_POSITIVE,
        ];
        if self.next_u64().is_multiple_of(2) {
            self.pick(&edge)
        } else {
            f64::from_bits(self.next_u64())
        }
    }

    fn rand_str(&mut self, max_len: usize) -> String {
        const POOL: &[char] = &[
            'a', 'z', '0', '9', '.', '-', '_', '/', '\\', ':', '@', '[', ']', '\0', '\r', '\n',
            ' ', '\u{202e}', '\u{2066}', 'é', '🦊',
        ];
        let n = (self.next_u64() as usize) % (max_len + 1);
        (0..n).map(|_| self.pick(POOL)).collect()
    }
}

fn scratch_dir(label: &str) -> PathBuf {
    let seq = SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "vulpine-gwclient-fv51-{label}-{}-{seq}",
        std::process::id()
    ));
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

#[test]
fn formal_backoff_and_liveness_float_duration_torture_320() {
    let mut rng = SplitMix64(0x5120_BAC4_0000_0001);
    let durs = [
        Duration::ZERO,
        Duration::from_nanos(1),
        Duration::from_millis(250),
        Duration::from_secs(30),
        Duration::from_secs(u64::MAX / 2),
        Duration::MAX,
    ];
    for _ in 0..320 {
        let initial = rng.pick(&durs);
        let max = rng.pick(&durs);
        let factor = rng.weird_f64();
        let jitter_percent = (rng.next_u64() & 0xff) as u8;
        let policy = BackoffPolicy {
            initial,
            factor,
            max,
            jitter_percent,
        };
        let seed = rng.next_u64();
        let mut b1 = Backoff::with_seed(policy, seed);
        let mut b2 = Backoff::with_seed(policy, seed);
        for _ in 0..8 {
            let d1 = b1.next_delay();
            let d2 = b2.next_delay();
            assert_eq!(d1, d2, "same seed must be deterministic");
            assert!(d1 <= max, "delay {d1:?} exceeded max {max:?}");
        }
        b1.reset();
        assert!(b1.next_delay() <= max);

        let start = Instant::now();
        let lp = LivenessPolicy {
            probe_idle: rng.pick(&durs),
            timeout: rng.pick(&durs),
        };
        let mut live = Liveness::new(lp, start);
        let _dl = live.deadline();
        let act = live.tick(start);
        if !lp.enabled() {
            assert_eq!(act, LivenessAction::Wait);
            assert_eq!(live.deadline(), None);
        }
        live.probe_sent(start);
        let _dl2 = live.deadline();
        let _act2 = live.tick(start);
        live.note_frame(start);
        assert_eq!(live.may_probe_now(), lp.enabled());
    }
}

#[test]
fn formal_url_validation_and_ssrf_host_confusion_320() {
    let mut rng = SplitMix64(0x5121_0000_55AF_0002);
    // Host-confusion & SSRF regressions
    assert_eq!(route_kind("ws://127.evil.test:8780"), RouteKind::Remote);
    assert_eq!(route_kind("ws://10.evil.test:8780"), RouteKind::Remote);
    assert_eq!(route_kind("ws://192.168.evil.test:8780"), RouteKind::Remote);
    assert_eq!(route_kind("ws://172.16.evil.test:8780"), RouteKind::Remote);
    assert_eq!(route_kind("ws://169.254.evil.test:8780"), RouteKind::Remote);
    assert_eq!(
        route_kind("ws://127.0.0.1@evil.test:8780"),
        RouteKind::Invalid
    );
    assert_eq!(route_kind("ws://[::1"), RouteKind::Invalid);
    assert_eq!(
        route_kind("ws://[::ffff:127.0.0.1]:8780"),
        RouteKind::Loopback
    );
    assert_eq!(
        route_kind("ws://127.0.0.1:8780\r\nX: 1"),
        RouteKind::Invalid
    );

    for bad in [
        "",
        "http://127.0.0.1:8780",
        "ws://",
        "ws://:8780",
        "ws://[]:8780",
        "ws://[::1",
        "ws://[::1]junk",
        "ws://user:pass@127.0.0.1:8780",
        "ws://127.0.0.1:99999",
        "ws://127.0.0.1:abc",
        "ws://127.0.0.1:",
        "ws://127.0.0.1:8780\r\nInject: 1",
        "ws://127.0.0.1:8780\0",
        "ws://127.0.0.1 8780",
    ] {
        assert!(check_gateway_url(bad).is_err(), "must reject {bad:?}");
        assert!(
            gateway_authority(bad).is_err(),
            "authority must reject {bad:?}"
        );
    }

    for _ in 0..320 {
        let candidate = match rng.next_u64() % 4 {
            0 => format!("ws://{}", rng.rand_str(24)),
            1 => format!("wss://{}", rng.rand_str(24)),
            2 => format!("ws://127.0.0.1:{}", rng.next_u64() % 70_000),
            _ => rng.rand_str(30),
        };
        let kind = route_kind(&candidate);
        if let Ok(auth) = gateway_authority(&candidate) {
            assert!(!auth.is_empty());
            assert!(!auth.contains('@'));
            assert!(!auth.chars().any(|c| c.is_control() || c.is_whitespace()));
            assert_ne!(
                kind,
                RouteKind::Invalid,
                "accepted url {candidate:?} had Invalid kind"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn formal_owner_store_security_and_isolation_320() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let mut rng = SplitMix64(0x5122_0000_0000_0003);
    for _ in 0..320 {
        let name = rng.rand_str(72);
        let ok = valid_client_name(&name);
        if ok {
            assert!((1..=64).contains(&name.len()));
            assert!(name != "." && name != "..");
            assert!(!name.contains('/') && !name.contains('\\') && !name.contains('\0'));
        }
        assert_eq!(
            OwnerStore::in_state_root(Path::new("/state"), &name).is_ok(),
            ok
        );
    }

    let root = scratch_dir("owner");
    let store = OwnerStore::in_state_root(&root, "client-1").expect("valid client");
    let receipt = ClientOwnerReceipt {
        owner_id: "owner-a".into(),
        resume_token: "secret-tok-1".into(),
        lease_generation: 7,
    };
    store.save("ws://127.0.0.1:8780/", &receipt).expect("save");
    assert_eq!(
        store.load("ws://127.0.0.1:8780").expect("load"),
        Some(receipt.clone())
    );
    assert_eq!(store.load("ws://127.0.0.1:8781").expect("other"), None);
    assert_eq!(store.load("ws://127.0.0.1:8780\r\n").expect("crlf"), None);

    // Loose permissions must be rejected
    for mode in [0o644u32, 0o640, 0o604, 0o660, 0o666] {
        fs::set_permissions(store.path(), fs::Permissions::from_mode(mode)).expect("chmod");
        assert_eq!(
            store.load("ws://127.0.0.1:8780"),
            Err(OwnerStoreError::NotPrivate { mode })
        );
    }

    // Oversized file (>4096 bytes) must be rejected
    fs::set_permissions(store.path(), fs::Permissions::from_mode(0o600)).expect("chmod 600");
    fs::write(store.path(), vec![b' '; 5000]).expect("write big");
    assert_eq!(
        store.load("ws://127.0.0.1:8780"),
        Err(OwnerStoreError::Malformed)
    );

    // Symlink must be rejected
    fs::remove_file(store.path()).expect("rm");
    let decoy = root.join("decoy.json");
    OwnerStore::at(&decoy)
        .save("ws://127.0.0.1:8780", &receipt)
        .expect("save decoy");
    symlink(&decoy, store.path()).expect("symlink");
    assert!(matches!(
        store.load("ws://127.0.0.1:8780"),
        Err(OwnerStoreError::Io(_))
    ));

    // Directory at path must be rejected without panic
    fs::remove_file(store.path()).expect("rm link");
    fs::create_dir(store.path()).expect("mkdir at path");
    assert_eq!(
        store.load("ws://127.0.0.1:8780"),
        Err(OwnerStoreError::Malformed)
    );
    fs::remove_dir(store.path()).expect("rmdir");

    // Concurrent saves on same store never collide
    let handles: Vec<_> = (0..8)
        .map(|i| {
            let st = store.clone();
            std::thread::spawn(move || {
                for g in 0..8 {
                    let r = ClientOwnerReceipt {
                        owner_id: format!("o-{i}"),
                        resume_token: format!("t-{i}-{g}"),
                        lease_generation: g,
                    };
                    st.save("ws://127.0.0.1:8780", &r).expect("concurrent save");
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("join");
    }
    assert!(store
        .load("ws://127.0.0.1:8780")
        .expect("post-concurrent")
        .is_some());
    drop(fs::remove_dir_all(&root));
}

#[test]
fn formal_frames_and_offered_controls_320() {
    let mut rng = SplitMix64(0x5123_FA4E_0000_0004);
    for _ in 0..320 {
        let raw = match rng.next_u64() % 4 {
            0 => rng.rand_str(48),
            1 => json!({ "type": rng.rand_str(12), "request_id": rng.rand_str(10) }).to_string(),
            2 => json!({ "not_type": 1 }).to_string(),
            _ => format!(
                "{{\"type\":\"{}\",\"n\":{}}}",
                "future_event",
                rng.next_u64()
            ),
        };
        if let Ok(frame) = decode_text(&raw) {
            assert_eq!(
                frame.raw.get("type").and_then(Value::as_str),
                Some(frame.event_type.as_str())
            );
            let _rid = request_id_of(&frame.raw);
        }
    }
    for (ctrl, feat) in OFFERED_CONTROLS {
        assert!(!control_offered(ctrl, &[]));
        assert!(control_offered(ctrl, &[(*feat).to_string()]));
    }
    assert_eq!(unoffered_field(&ClientControl::GetState, &[]), None);
}

#[test]
fn formal_hardpoint_transition_security_and_state_machine_320() {
    let mut rng = SplitMix64(0x5124_7AA5_0000_0005);
    // Bidi & traversal model IDs must be rejected
    for bad_id in [
        "",
        ".",
        "..",
        "a/../b",
        "a/b",
        "a\\b",
        "m\0id",
        "m\nid",
        "m id",
        "safe\u{202e}evil",
        "safe\u{2066}evil",
        &"x".repeat(129),
    ] {
        assert!(
            !is_valid_model_id(bad_id),
            "must reject model_id {bad_id:?}"
        );
        assert!(encode_preview_request(HardpointSlotKind::Stt, bad_id, None, None).is_err());
        assert!(
            encode_apply_request(HardpointSlotKind::Stt, bad_id, None, None, true, None).is_err()
        );
    }

    // Oversized RPC response must be rejected
    let huge = " ".repeat(MAX_TRANSITION_RPC_BYTES + 1);
    assert!(decode_rpc_response(&huge).is_err());

    let valid_digest = format!("sha256:{}", "a".repeat(64));
    assert!(is_valid_sha256_digest(&valid_digest));
    assert!(!is_valid_sha256_digest(&format!(
        "sha256:{}",
        "A".repeat(64)
    )));

    let snapshot = HardpointSlotSnapshot {
        slot: HardpointSlotKind::Stt,
        attached_model_id: Some("model-cur".into()),
        prior_working_model_id: None,
        options: vec![
            HardpointModelOption {
                model_id: "model-cur".into(),
                provider: "built-in".into(),
                runtime: "in_process".into(),
                pinned_digest: Some(valid_digest.clone()),
                pin_status: HardpointPinStatus::Pinned,
                compatible: true,
                incompatibility_reason: None,
                footprint_summary: "100 MB".into(),
                latency_p90_ms: Some(120),
                memory_peak_mb: Some(100),
                is_attached: true,
            },
            HardpointModelOption {
                model_id: "model-bad-digest".into(),
                provider: "ext".into(),
                runtime: "ext".into(),
                pinned_digest: Some(valid_digest.clone()),
                pin_status: HardpointPinStatus::DigestMismatch,
                compatible: true,
                incompatibility_reason: None,
                footprint_summary: "100 MB".into(),
                latency_p90_ms: None,
                memory_peak_mb: None,
                is_attached: false,
            },
            HardpointModelOption {
                model_id: "model-incompat".into(),
                provider: "ext".into(),
                runtime: "ext".into(),
                pinned_digest: None,
                pin_status: HardpointPinStatus::Unpinned,
                compatible: false,
                incompatibility_reason: Some("cpu only".into()),
                footprint_summary: "100 MB".into(),
                latency_p90_ms: None,
                memory_peak_mb: None,
                is_attached: false,
            },
            HardpointModelOption {
                model_id: "model-next".into(),
                provider: "ext".into(),
                runtime: "ext".into(),
                pinned_digest: Some(valid_digest),
                pin_status: HardpointPinStatus::Pinned,
                compatible: true,
                incompatibility_reason: None,
                footprint_summary: "120 MB".into(),
                latency_p90_ms: Some(90),
                memory_peak_mb: Some(120),
                is_attached: false,
            },
        ],
    };

    let mut state = reduce_hardpoint_transition(
        &HardpointTransitionState::new(),
        HardpointTransitionAction::OpenSlot {
            snapshot: snapshot.clone(),
        },
    );
    let ids = [
        "model-cur",
        "model-bad-digest",
        "model-incompat",
        "model-next",
        "unknown",
    ];
    for _ in 0..320 {
        let raw_fuzz = rng.rand_str(64);
        let _p1 = parse_hardpoint_slot_snapshot_str(&raw_fuzz);
        let _p2 = parse_hardpoint_transition_receipt_str(&raw_fuzz);
        let _p3 = decode_rpc_response(&raw_fuzz);

        let action = match rng.next_u64() % 10 {
            0 => HardpointTransitionAction::OpenSlot {
                snapshot: snapshot.clone(),
            },
            1 => HardpointTransitionAction::SelectCandidate {
                model_id: rng.pick(&ids).to_string(),
            },
            2 => HardpointTransitionAction::Preview,
            3 => HardpointTransitionAction::RequestConfirm,
            4 => HardpointTransitionAction::Confirm {
                confirm_phrase: rng.rand_str(24),
                in_flight_slot: None,
            },
            5 => HardpointTransitionAction::Confirm {
                confirm_phrase: state
                    .preview
                    .as_ref()
                    .map(|p| p.confirm_phrase.clone())
                    .unwrap_or_default(),
                in_flight_slot: None,
            },
            6 => HardpointTransitionAction::ApplyCommitted {
                applied_model_id: rng.pick(&ids).to_string(),
                probe_ms: Some(42),
                note: None,
                slot: Some(HardpointSlotKind::Stt),
            },
            7 => HardpointTransitionAction::ApplyAutoRolledBack {
                reason: "probe failed".into(),
                restored_model_id: "model-cur".into(),
                slot: Some(HardpointSlotKind::Stt),
            },
            8 => HardpointTransitionAction::ApplyFailed {
                reason: "timeout".into(),
                slot: Some(HardpointSlotKind::Stt),
            },
            _ => HardpointTransitionAction::Cancel,
        };
        let next = reduce_hardpoint_transition(&state, action);
        // Never allow DigestMismatch or incompatible models to be selected or transitioned to
        assert_ne!(next.selected_model_id.as_deref(), Some("model-bad-digest"));
        assert_ne!(next.selected_model_id.as_deref(), Some("model-incompat"));
        if next.phase == HardpointTransitionPhase::Transitioning {
            assert!(next.preview.is_some());
            assert_eq!(next.active_transition_slot, next.slot);
        }
        let summary = hardpoint_slot_health_summary_with_options(
            &next,
            &[HardpointTransitionReceipt::Failed {
                slot: Some(HardpointSlotKind::Stt),
                reason: "err".into(),
            }],
            HardpointSlotHealthOptions {
                recent_window: (rng.next_u64() as usize) % 100,
                flap_threshold: (rng.next_u64() as usize) % 32,
                rollback_in_progress: rng.next_u64().is_multiple_of(5),
                slot_degraded: rng.next_u64().is_multiple_of(4),
                slot_unhealthy: rng.next_u64().is_multiple_of(6),
            },
        );
        assert!(!summary.advice.is_empty());
        state = next;
    }
}
