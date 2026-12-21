//! Moved out of `tests.rs` (split, pure move): readiness, the STT fault frames and the Admin fleet, camera,
//! approval and stage rows.

use super::*;

/// Protocol slice item 4: owner-specific
/// readiness, limited to invocation and TTS, additive within protocol 5
/// and sent only to a client that declared `readiness`.
#[test]
fn readiness_event_names_its_owner_state_reason_and_generation() {
    use super::{ReadinessOwner, ReadinessReason, ReadinessState};
    let degraded = ServerEvent::Readiness {
        owner: ReadinessOwner::Tts,
        state: ReadinessState::Degraded,
        reason: Some(ReadinessReason::TextOnly),
        generation: 1,
    };
    assert_eq!(
        serde_json::to_value(&degraded).unwrap(),
        json!({
            "type": "readiness",
            "owner": "tts",
            "state": "degraded",
            "reason": "text_only",
            "generation": 1,
        })
    );
    let ready: ServerEvent = serde_json::from_value(json!({
        "type": "readiness",
        "owner": "invocation",
        "state": "ready",
        "generation": 2,
    }))
    .unwrap();
    assert_eq!(
        ready,
        ServerEvent::Readiness {
            owner: ReadinessOwner::Invocation,
            state: ReadinessState::Ready,
            reason: None,
            generation: 2,
        }
    );
    assert_eq!(
        serde_json::to_value(ReadinessReason::WakeFailedOpen).unwrap(),
        json!("wake_failed_open")
    );
    let stt_degraded = ServerEvent::Readiness {
        owner: ReadinessOwner::Stt,
        state: ReadinessState::Degraded,
        reason: Some(ReadinessReason::QualificationFailed),
        generation: 1,
    };
    assert_eq!(
        serde_json::to_value(&stt_degraded).unwrap(),
        json!({
            "type": "readiness",
            "owner": "stt",
            "state": "degraded",
            "reason": "qualification_failed",
            "generation": 1,
        })
    );
    assert!(serde_json::from_value::<ReadinessOwner>(json!("brain")).is_err());
}

/// The typed recogniser loss names its closed reason,
/// whether it is recoverable, and (optionally) the session it ended.
#[test]
fn stt_error_event_names_its_reason_and_recoverability() {
    use super::SttErrorReason;
    let event = ServerEvent::SttError {
        reason: SttErrorReason::TransportClosed,
        recoverable: false,
        session_id: Some("s-1".to_string()),
    };
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        json!({
            "type": "stt_error",
            "reason": "transport_closed",
            "recoverable": false,
            "session_id": "s-1",
        })
    );
    let bare: ServerEvent = serde_json::from_value(json!({
        "type": "stt_error",
        "reason": "duplicate_ready",
        "recoverable": false,
    }))
    .unwrap();
    assert_eq!(
        bare,
        ServerEvent::SttError {
            reason: SttErrorReason::DuplicateReady,
            recoverable: false,
            session_id: None,
        }
    );
    assert!(serde_json::from_value::<SttErrorReason>(json!("timeout")).is_err());
}

/// / (2026-10-04): an `error` may answer a
/// command by id, and a `reading_progress` may say no read is open —
/// both optional, so the old wire (and an old client) reads unchanged.
#[test]
fn read_fetch_errors_and_inactive_progress_carry_optional_fields() {
    let cancelled = ServerEvent::Error {
        code: "read_fetch_cancelled".to_string(),
        message: "the page fetch was cancelled".to_string(),
        request_id: Some("r-read".to_string()),
        candidates: None,
    };
    assert_eq!(
        serde_json::to_value(&cancelled).unwrap(),
        json!({
            "type": "error",
            "code": "read_fetch_cancelled",
            "message": "the page fetch was cancelled",
            "request_id": "r-read",
        })
    );
    let old: ServerEvent = serde_json::from_value(json!({
        "type": "error", "code": "reading_inactive", "message": "no read",
    }))
    .unwrap();
    assert_eq!(
        old,
        ServerEvent::Error {
            code: "reading_inactive".to_string(),
            message: "no read".to_string(),
            request_id: None,
            candidates: None,
        }
    );
    assert!(!serde_json::to_string(&old).unwrap().contains("request_id"));

    let progress = |active: Option<bool>| ServerEvent::ReadingProgress {
        request_id: Some("r-stop".to_string()),
        entry_id: String::new(),
        state: "stopped".to_string(),
        title: None,
        site: None,
        url: None,
        cursor: 0,
        segments: 0,
        words_total: 0,
        words_remaining: 0,
        position: "Nothing is being read.".to_string(),
        segment: None,
        active,
    };
    let wire = serde_json::to_value(progress(Some(false))).unwrap();
    assert_eq!(wire["type"], "reading_progress");
    assert_eq!(wire["request_id"], "r-stop");
    assert_eq!(wire["active"], false);
    assert!(serde_json::to_value(progress(None))
        .unwrap()
        .get("active")
        .is_none());
    let parsed: ServerEvent = serde_json::from_value(wire).unwrap();
    assert_eq!(parsed, progress(Some(false)));
}

/// The recogniser is back — `stt_recovered`, with the
/// session optional.
#[test]
fn stt_recovered_event_carries_only_an_optional_session() {
    let event = ServerEvent::SttRecovered {
        session_id: Some("s-1".to_string()),
    };
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        json!({ "type": "stt_recovered", "session_id": "s-1" })
    );
    let bare: ServerEvent = serde_json::from_value(json!({ "type": "stt_recovered" })).unwrap();
    assert_eq!(bare, ServerEvent::SttRecovered { session_id: None });
    assert_eq!(
        serde_json::to_value(&bare).unwrap(),
        json!({ "type": "stt_recovered" })
    );
}

/// A fleet host's grown directories round-trip with the
/// bytes as a decimal string, and a row from an older gateway (no
/// `disk_grown_dirs`, no `disk_snapshot_method`) reads as none.
#[test]
fn admin_fleet_host_grown_dirs_round_trip_and_default_to_none() {
    use super::{AdminDiskGrownDir, AdminFleetHost};
    let older = json!({
        "label": "laptop", "role": "workstation", "reachable": true, "error": null,
        "hostname": "h", "os": "macos 26.5", "arch": "arm64", "cpus": 12,
        "uptime_s": "60", "load_1m": 1.0, "load_5m": 1.0, "load_15m": 1.0,
        "mem_total_mb": 1, "mem_available_mb": 1, "disk_total_gb": 460, "disk_free_gb": 6,
        "logins": [], "ssh_sessions": [], "herdr_present": false, "herdr_version": null,
        "herdr_server": false, "agents": [], "tailnet": false, "probe_ms": null,
        "elapsed_ms": null, "seen_at_ms": "1"
    });
    let mut host: AdminFleetHost = serde_json::from_value(older).unwrap();
    assert!(host.disk_grown_dirs.is_empty());
    assert_eq!(host.disk_snapshot_method, None);
    let bare = serde_json::to_value(&host).unwrap();
    assert!(bare.get("disk_grown_dirs").is_none(), "absent stays absent");
    assert!(bare.get("disk_snapshot_method").is_none());
    host.disk_grown_dirs = vec![AdminDiskGrownDir {
        path: "~/Library/Caches".to_string(),
        bytes: 2_100_000_000u64.into(),
        new: false,
    }];
    host.disk_snapshot_method = Some("dua".to_string());
    let wire = serde_json::to_value(&host).unwrap();
    assert_eq!(
        wire["disk_grown_dirs"],
        json!([{ "path": "~/Library/Caches", "bytes": "2100000000", "new": false }])
    );
    assert_eq!(wire["disk_snapshot_method"], "dua");
    let back: AdminFleetHost = serde_json::from_value(wire).unwrap();
    assert_eq!(back, host);
}

/// The pane-extensions row and the retired folders are optional at
/// the end of the host row: an older row reads as none, absent stays
/// absent, and the retired bytes are a decimal string.
#[test]
fn admin_fleet_host_pane_extensions_and_retired_are_optional() {
    use super::{AdminDiskRetired, AdminFleetHost, AdminFleetPaneExtensions};
    let older = json!({
        "label": "hub1", "role": "server", "reachable": true, "error": null,
        "hostname": "h", "os": "macos 26.5", "arch": "arm64", "cpus": 10,
        "uptime_s": "60", "load_1m": 1.0, "load_5m": 1.0, "load_15m": 1.0,
        "mem_total_mb": 1, "mem_available_mb": 1, "disk_total_gb": 228, "disk_free_gb": 5,
        "logins": [], "ssh_sessions": [], "herdr_present": true, "herdr_version": null,
        "herdr_server": true, "agents": [], "tailnet": false, "probe_ms": null,
        "elapsed_ms": null, "seen_at_ms": "1"
    });
    let mut host: AdminFleetHost = serde_json::from_value(older).unwrap();
    assert_eq!(host.pane_extensions, None);
    assert_eq!(host.disk_retired, None);
    let bare = serde_json::to_value(&host).unwrap();
    assert!(bare.get("pane_extensions").is_none());
    assert!(bare.get("disk_retired").is_none());
    host.pane_extensions = Some(AdminFleetPaneExtensions {
        state: "stale".to_string(),
        installed: Some("0a1b2c3d".to_string()),
        checkout: Some("4e5f6a7b".to_string()),
        compared: 5,
        differ: vec!["vulpine-report.ts".to_string()],
    });
    host.disk_retired = Some(AdminDiskRetired {
        bytes: 6_291_456u64.into(),
        folders: 1,
        oldest: Some("2026-10-12".to_string()),
        newest: Some("2026-10-12".to_string()),
        partial: false,
    });
    let wire = serde_json::to_value(&host).unwrap();
    assert_eq!(wire["pane_extensions"]["state"], "stale");
    assert_eq!(
        wire["pane_extensions"]["differ"],
        json!(["vulpine-report.ts"])
    );
    assert_eq!(wire["disk_retired"]["bytes"], "6291456");
    let back: AdminFleetHost = serde_json::from_value(wire).unwrap();
    assert_eq!(back, host);
}

/// The archive drive row is optional at the end of the host row: an older row reads as none,
/// absent stays absent, the byte and file counts are decimal strings.
#[test]
fn admin_fleet_host_disk_archive_is_optional_and_decimal() {
    use super::{AdminDiskArchive, AdminFleetHost};
    let older = json!({
        "label": "hub1", "role": "server", "reachable": true, "error": null,
        "hostname": "h", "os": "macos 26.5", "arch": "arm64", "cpus": 10,
        "uptime_s": "60", "load_1m": 1.0, "load_5m": 1.0, "load_15m": 1.0,
        "mem_total_mb": 1, "mem_available_mb": 1, "disk_total_gb": 228, "disk_free_gb": 5,
        "logins": [], "ssh_sessions": [], "herdr_present": true, "herdr_version": null,
        "herdr_server": true, "agents": [], "tailnet": false, "probe_ms": null,
        "elapsed_ms": null, "seen_at_ms": "1"
    });
    let mut host: AdminFleetHost = serde_json::from_value(older).unwrap();
    assert_eq!(host.disk_archive, None);
    assert!(serde_json::to_value(&host)
        .unwrap()
        .get("disk_archive")
        .is_none());
    host.disk_archive = Some(AdminDiskArchive {
        root: "/archive/mini".to_string(),
        mounted: true,
        free_bytes: Some(612_000_000_000u64.into()),
        size_bytes: Some(1_000_000_000_000u64.into()),
        bytes: 3_100_000_000u64.into(),
        files: 412u64.into(),
        oldest: Some("2026-10-20".to_string()),
        newest: None,
        partial: false,
    });
    let wire = serde_json::to_value(&host).unwrap();
    assert_eq!(wire["disk_archive"]["free_bytes"], "612000000000");
    assert_eq!(wire["disk_archive"]["files"], "412");
    assert_eq!(wire["disk_archive"]["mounted"], true);
    let back: AdminFleetHost = serde_json::from_value(wire).unwrap();
    assert_eq!(back, host);
}

/// A fleet agent's optional CI row — absent stays absent
/// on the wire, and `at_ms` is a decimal string like every Admin time.
#[test]
fn admin_fleet_agent_ci_is_optional_and_decimal() {
    use super::{AdminFleetAgent, AdminFleetCi};
    let bare: AdminFleetAgent = serde_json::from_value(json!({
        "pane": "w1:p1", "agent": "codex", "status": "idle",
        "cwd_base": "fox9", "title": null, "focused": false, "session_source": null,
    }))
    .unwrap();
    assert_eq!(bare.ci, None);
    assert!(serde_json::to_value(&bare).unwrap().get("ci").is_none());
    let with = AdminFleetAgent {
        ci: Some(AdminFleetCi {
            state: "failure".to_string(),
            at_ms: Some(1_900_u64.into()),
            label: Some("gateway-tests".to_string()),
        }),
        ..bare
    };
    assert_eq!(
        serde_json::to_value(&with).unwrap()["ci"],
        json!({ "state": "failure", "at_ms": "1900", "label": "gateway-tests" })
    );
}

/// A presence row's `ci` is the fleet row's shape, optional
/// both ways (an older gateway's row parses; absent stays absent).
#[test]
fn agent_presence_ci_is_optional_and_the_fleet_rows_shape() {
    use super::{AdminFleetCi, AgentPresence};
    let bare: AgentPresence = serde_json::from_value(json!({
        "id": "laptop:w1:p1:codex", "host": "laptop", "agent": "codex",
        "harness": "codex", "state": "busy", "since_ms": "10",
        "seen_watermark_ms": "0", "unseen": true,
    }))
    .unwrap();
    assert_eq!(bare.ci, None);
    assert!(serde_json::to_value(&bare).unwrap().get("ci").is_none());
    let with = AgentPresence {
        ci: Some(AdminFleetCi {
            state: "in_progress".to_string(),
            at_ms: None,
            label: Some("ci".to_string()),
        }),
        ..bare
    };
    assert_eq!(
        serde_json::to_value(&with).unwrap()["ci"],
        json!({ "state": "in_progress", "label": "ci" })
    );
}

/// The Admin session row's STT fault is optional (absent
/// from an older gateway and whenever no fault is open) and, when
/// present, `{since_ms: number, reason, on_fault: "text_only"}`.
#[test]
fn admin_session_stt_fault_is_optional_with_a_numeric_since() {
    use super::{AdminSttFault, AdminSttOnFault};
    let fault = AdminSttFault {
        since_ms: 1_791_000_000_123,
        reason: "transport_closed".to_string(),
        on_fault: AdminSttOnFault::TextOnly,
    };
    assert_eq!(
        serde_json::to_value(&fault).unwrap(),
        json!({ "since_ms": 1_791_000_000_123_u64, "reason": "transport_closed", "on_fault": "text_only" })
    );
    let row: super::AdminPresentationSession = serde_json::from_value(json!({
        "interaction_mode": null, "connection_id": "c", "session_id": "s",
        "observation_generation": "1", "agent_id": null, "persona_id": null,
        "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
        "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
        "phase": "idle", "input_active": null, "output_active": null,
        "avatar_actions": [], "reduced_motion": null, "listener_state": "ready",
        "persistent_error": null,
    }))
    .unwrap();
    assert_eq!(row.stt_fault, None);
    assert!(serde_json::to_value(&row)
        .unwrap()
        .get("stt_fault")
        .is_none());
    let faulted = super::AdminPresentationSession {
        stt_fault: Some(fault),
        ..row
    };
    assert_eq!(
        serde_json::to_value(&faulted).unwrap()["stt_fault"]["on_fault"],
        "text_only"
    );
}

/// (2026-10-04): the Admin session row's door runs are
/// optional (absent from an older gateway) and, when present,
/// `{open: number, busy_refused: number}`.
#[test]
fn admin_session_door_runs_is_optional_with_two_counts() {
    use super::AdminDoorRuns;
    let row: super::AdminPresentationSession = serde_json::from_value(json!({
        "interaction_mode": null, "connection_id": "c", "session_id": "s",
        "observation_generation": "1", "agent_id": null, "persona_id": null,
        "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
        "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
        "phase": "idle", "input_active": null, "output_active": null,
        "avatar_actions": [], "reduced_motion": null, "listener_state": "ready",
        "persistent_error": null,
    }))
    .unwrap();
    assert_eq!(row.door_runs, None);
    assert!(serde_json::to_value(&row)
        .unwrap()
        .get("door_runs")
        .is_none());
    let running = super::AdminPresentationSession {
        door_runs: Some(AdminDoorRuns {
            open: 1,
            busy_refused: 2,
            longest_bound_s: Some(240),
            ..AdminDoorRuns::default()
        }),
        ..row
    };
    assert_eq!(
        serde_json::to_value(&running).unwrap()["door_runs"],
        json!({ "open": 1, "busy_refused": 2, "longest_bound_s": 240 })
    );
}

/// (2026-10-08): the Admin session row's noise floor is
/// optional (absent from an older gateway); `snr_db` is omitted when the
/// capture had no level.
#[test]
fn admin_session_noise_floor_is_optional_with_floor_snr_and_window() {
    use super::AdminNoiseFloor;
    let row: super::AdminPresentationSession = serde_json::from_value(json!({
        "interaction_mode": null, "connection_id": "c", "session_id": "s",
        "observation_generation": "1", "agent_id": null, "persona_id": null,
        "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
        "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
        "phase": "idle", "input_active": null, "output_active": null,
        "avatar_actions": [], "reduced_motion": null, "listener_state": "ready",
        "persistent_error": null,
    }))
    .unwrap();
    assert_eq!(row.noise_floor, None);
    assert!(serde_json::to_value(&row)
        .unwrap()
        .get("noise_floor")
        .is_none());
    let measured = super::AdminPresentationSession {
        noise_floor: Some(AdminNoiseFloor {
            floor_dbfs: -58.5,
            snr_db: Some(31.5),
            window_s: 60.0,
        }),
        ..row.clone()
    };
    assert_eq!(
        serde_json::to_value(&measured).unwrap()["noise_floor"],
        json!({ "floor_dbfs": -58.5, "snr_db": 31.5, "window_s": 60.0 })
    );
    let levelless = super::AdminPresentationSession {
        noise_floor: Some(AdminNoiseFloor {
            floor_dbfs: -58.5,
            snr_db: None,
            window_s: 12.5,
        }),
        ..row
    };
    assert_eq!(
        serde_json::to_value(&levelless).unwrap()["noise_floor"],
        json!({ "floor_dbfs": -58.5, "window_s": 12.5 })
    );
}

/// (2026-10-11): the Admin session row's owner
/// readiness is optional (absent from an older gateway); a present row
/// carries only the owners that changed, each with the event's typed
/// state, reason and generation.
#[test]
fn admin_session_readiness_is_optional_per_owner() {
    use super::{AdminOwnerReadiness, AdminSessionReadiness, ReadinessReason, ReadinessState};
    let row: super::AdminPresentationSession = serde_json::from_value(json!({
        "interaction_mode": null, "connection_id": "c", "session_id": "s",
        "observation_generation": "1", "agent_id": null, "persona_id": null,
        "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
        "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
        "phase": "idle", "input_active": null, "output_active": null,
        "avatar_actions": [], "reduced_motion": null, "listener_state": "ready",
        "persistent_error": null,
    }))
    .unwrap();
    assert_eq!(row.readiness, None);
    assert!(serde_json::to_value(&row)
        .unwrap()
        .get("readiness")
        .is_none());
    let degraded = super::AdminPresentationSession {
        readiness: Some(AdminSessionReadiness {
            invocation: None,
            tts: Some(AdminOwnerReadiness {
                state: ReadinessState::Degraded,
                reason: Some(ReadinessReason::TextOnly),
                generation: 1,
                since_ms: 1_000,
            }),
            stt: Some(AdminOwnerReadiness {
                state: ReadinessState::Degraded,
                reason: Some(ReadinessReason::QualificationFailed),
                generation: 1,
                since_ms: 1_000,
            }),
        }),
        ..row
    };
    assert_eq!(
        serde_json::to_value(&degraded).unwrap()["readiness"],
        json!({
            "tts": { "state": "degraded", "reason": "text_only", "generation": 1, "since_ms": 1_000 },
            "stt": { "state": "degraded", "reason": "qualification_failed", "generation": 1, "since_ms": 1_000 },
        })
    );
}

/// (2026-10-08): the camera row's `camera_changed` is optional
/// (absent from an older gateway and before the brain asked); when present
/// it carries the verdict, the sentence, the confidence and the time.
#[test]
fn admin_camera_frame_camera_changed_is_optional_and_round_trips() {
    use super::{AdminCameraChange, AdminCameraFrame};
    let row: AdminCameraFrame = serde_json::from_value(json!({
        "subject": "camera-1", "place": "backyard", "file": "camera-1.jpg",
        "bytes": 15423, "captured_at_ms": "1789266825000", "error": null,
    }))
    .unwrap();
    assert_eq!(row.camera_changed, None);
    assert!(serde_json::to_value(&row)
        .unwrap()
        .get("camera_changed")
        .is_none());
    let changed = AdminCameraFrame {
        camera_changed: Some(AdminCameraChange {
            changed: false,
            summary: Some("Nothing has changed.".to_string()),
            confidence_pct: Some(90),
            at_ms: 1_789_266_900_000.into(),
        }),
        ..row
    };
    let wire = serde_json::to_value(&changed).unwrap();
    assert_eq!(wire["camera_changed"]["changed"], json!(false));
    assert_eq!(
        wire["camera_changed"]["summary"],
        json!("Nothing has changed.")
    );
    assert_eq!(wire["camera_changed"]["confidence_pct"], json!(90));
    let back: AdminCameraFrame = serde_json::from_value(wire).unwrap();
    assert_eq!(back, changed);
}

/// A camera row's number, source and
/// liveness are additive — an older gateway's row (none of them) reads,
/// and an absent field is never written.
#[test]
fn admin_camera_frame_number_source_and_live_are_additive() {
    use super::AdminCameraFrame;
    let old: AdminCameraFrame = serde_json::from_value(json!({
        "subject": "camera-3", "place": "living room", "file": "camera-3.jpg",
        "bytes": 15423, "captured_at_ms": "1789266825000", "error": null,
    }))
    .unwrap();
    assert_eq!(
        (old.number, old.source.as_deref(), old.live),
        (None, None, None)
    );
    let wire = serde_json::to_value(&old).unwrap();
    for absent in ["number", "source", "live"] {
        assert!(
            wire.get(absent).is_none(),
            "{absent} is not written when absent"
        );
    }
    let ring = AdminCameraFrame {
        subject: "front-door".to_string(),
        number: None,
        source: Some("ring".to_string()),
        live: Some(false),
        ..old.clone()
    };
    let wire = serde_json::to_value(&ring).unwrap();
    assert_eq!(wire["source"], json!("ring"));
    assert_eq!(wire["live"], json!(false));
    let three = AdminCameraFrame {
        number: Some(3),
        ..old
    };
    assert_eq!(serde_json::to_value(&three).unwrap()["number"], json!(3));
    let back: AdminCameraFrame = serde_json::from_value(wire).unwrap();
    assert_eq!(back, ring);
}

/// The approval row's `path` and the pending row's word
/// pair are additive on protocol 5 — an older gateway's rows (neither
/// field) still read, and an absent field is never written.
#[test]
fn approval_path_and_words_are_additive_and_round_trip() {
    use super::{AdminApprovalPending, AdminApprovalRecord};
    let old: AdminApprovalRecord = serde_json::from_value(json!({
        "id": "a1", "agent": "hello-ten", "label": "run ls in web-01",
        "kinds": ["exec"], "state": "approved", "by": "operator",
        "remember": null, "received_at_ms": "1", "decided_at_ms": "2",
    }))
    .unwrap();
    assert_eq!(old.path, None);
    assert!(serde_json::to_value(&old).unwrap().get("path").is_none());
    assert_eq!(old.rule, None);
    assert!(serde_json::to_value(&old).unwrap().get("rule").is_none());
    let signed = AdminApprovalRecord {
        path: Some("signed".to_string()),
        by: "signed".to_string(),
        rule: Some("lockdown".to_string()),
        ..old
    };
    let wire = serde_json::to_value(&signed).unwrap();
    assert_eq!(wire["path"], json!("signed"));
    assert_eq!(wire["rule"], json!("lockdown"), "");
    let back: AdminApprovalRecord = serde_json::from_value(wire).unwrap();
    assert_eq!(back, signed);

    let pending: AdminApprovalPending = serde_json::from_value(json!({
        "id": "a2", "agent": "the home bridge",
        "label": "grant unlock on front-door/lock", "kinds": ["grant"],
        "assets": ["front-door/lock"], "received_at_ms": "1",
        "deadline_ms": "60001", "card_seq": 0, "call_id": null,
    }))
    .unwrap();
    assert_eq!(pending.words, None);
    assert!(serde_json::to_value(&pending)
        .unwrap()
        .get("words")
        .is_none());
    let named = AdminApprovalPending {
        words: Some("amber falcon".to_string()),
        ..pending
    };
    let wire = serde_json::to_value(&named).unwrap();
    assert_eq!(wire["words"], json!("amber falcon"));
    assert!(wire.get("signed_only").is_none());
    assert!(wire.get("rule").is_none());
    assert_eq!(
        serde_json::from_value::<AdminApprovalPending>(wire).unwrap(),
        named
    );
    let ruled = AdminApprovalPending {
        signed_only: Some(true),
        rule: Some("signed_default".to_string()),
        ..named
    };
    let wire = serde_json::to_value(&ruled).unwrap();
    assert_eq!(wire["rule"], json!("signed_default"), "");
    assert!(wire.get("hazard_class").is_none(), ": additive");
    assert_eq!(
        serde_json::from_value::<AdminApprovalPending>(wire).unwrap(),
        ruled
    );
    // the hazard class is additive the same way
    let classed = AdminApprovalPending {
        hazard_class: Some("H2".to_string()),
        ..ruled.clone()
    };
    let wire = serde_json::to_value(&classed).unwrap();
    assert_eq!(wire["hazard_class"], json!("H2"));
    assert_eq!(
        serde_json::from_value::<AdminApprovalPending>(wire).unwrap(),
        classed
    );
    assert!(serde_json::to_value(&signed)
        .unwrap()
        .get("hazard_class")
        .is_none());
    // the H3 class rides the row and round-trips
    let classed = AdminApprovalPending {
        rule: Some("permission_answer".to_string()),
        hazard_class: Some("H3".to_string()),
        ..ruled
    };
    let wire = serde_json::to_value(&classed).unwrap();
    assert_eq!(wire["hazard_class"], json!("H3"));
    assert_eq!(
        serde_json::from_value::<AdminApprovalPending>(wire).unwrap(),
        classed
    );
}

/// `glyphctl avatar`'s control carries the action as JSON,
/// untouched (the gateway's strict parse judges it).
#[test]
fn the_operator_avatar_action_round_trips() {
    let wire = json!({"type": "avatar_action", "action": {"type": "play_animation", "animation": "error"}});
    let control: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(
        control,
        ClientControl::AvatarAction {
            action: json!({"type": "play_animation", "animation": "error"}),
            session_id: None,
        }
    );
    assert_eq!(serde_json::to_value(&control).unwrap(), wire);
    assert!(serde_json::from_value::<ClientControl>(json!({"type": "avatar_action"})).is_err());
}

/// (enrolled gate): the inject span's open and close, and
/// the Admin event's channel, round-trip; an event without a channel
/// (every older one) still reads, and writes no `channel` key.
#[test]
fn the_inject_span_and_the_admin_channel_round_trip() {
    for open in [true, false] {
        let wire = json!({"type": "inject_span", "open": open, "span_id": "inject-7"});
        let span: ClientControl = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(
            span,
            ClientControl::InjectSpan {
                open,
                span_id: "inject-7".into()
            }
        );
        assert_eq!(serde_json::to_value(&span).unwrap(), wire);
    }
    assert!(serde_json::from_value::<ClientControl>(json!({"type": "inject_span"})).is_err());
    let mut record = AdminEventRecord {
        event_id: "enrolled-gate-1-0".into(),
        component_id: "gateway.enrolled_gate".into(),
        continuity_id: None,
        operation_id: None,
        observation_generation: 1.into(),
        phase: "request_refused".into(),
        severity: AdminEventSeverity::Warning,
        recoverability: AdminRecoverability::Automatic,
        outcome: AdminEventOutcome::Observed,
        message: "m".into(),
        repair_action: None,
        observed_at_ms: 1.into(),
        persistent: false,
        frame: None,
        channel: None,
    };
    let bare = serde_json::to_value(&record).unwrap();
    assert!(bare.get("channel").is_none());
    assert_eq!(
        serde_json::from_value::<AdminEventRecord>(bare).unwrap(),
        record
    );
    record.channel = Some(crate::AdminEventChannel {
        kind: "overlay".into(),
        role: "full".into(),
        room: Some("office".into()),
        source: "inject".into(),
    });
    let wire = serde_json::to_value(&record).unwrap();
    assert_eq!(
        wire["channel"],
        json!({"kind": "overlay", "role": "full", "room": "office", "source": "inject"})
    );
    assert_eq!(
        serde_json::from_value::<AdminEventRecord>(wire).unwrap(),
        record
    );
}

/// The Glyph's signed card reaches a gateway on another
/// host — the redemption's four fields, the deny, and the event that
/// answers both. Additive within protocol 5.
#[test]
fn the_signed_card_controls_and_their_answer_round_trip() {
    let redeem: ClientControl = serde_json::from_value(json!({
        "type": "approval_redeem",
        "id": "a7deadbeef",
        "nonce": "01".repeat(32),
        "exp": 1_800_000_030u64,
        "sig": "MEUCIQ==",
    }))
    .unwrap();
    assert_eq!(
        redeem,
        ClientControl::ApprovalRedeem {
            id: "a7deadbeef".into(),
            nonce: "01".repeat(32),
            exp: 1_800_000_030,
            sig: "MEUCIQ==".into(),
        }
    );
    let deny: ClientControl =
        serde_json::from_value(json!({"type": "approval_deny", "id": "a7deadbeef"})).unwrap();
    assert_eq!(
        deny,
        ClientControl::ApprovalDeny {
            id: "a7deadbeef".into()
        }
    );
    // a redemption missing a field is not a redemption
    assert!(serde_json::from_value::<ClientControl>(
        json!({"type": "approval_redeem", "id": "a7deadbeef", "nonce": "01".repeat(32), "exp": 1})
    )
    .is_err());
    let pending = ServerEvent::SignedApproval {
        id: "a7deadbeef".into(),
        words: "golden mountain".into(),
        state: crate::SignedApprovalState::Pending,
        deadline_ms: 1_800_000_060_000,
        reason: None,
    };
    let wire = serde_json::to_value(&pending).unwrap();
    assert_eq!(wire["type"], json!("signed_approval"));
    assert_eq!(wire["state"], json!("pending"));
    assert!(wire.get("reason").is_none());
    assert_eq!(
        serde_json::from_value::<ServerEvent>(wire).unwrap(),
        pending
    );
    let refused = ServerEvent::SignedApproval {
        id: "a7deadbeef".into(),
        words: "golden mountain".into(),
        state: crate::SignedApprovalState::Refused,
        deadline_ms: 1_800_000_060_000,
        reason: Some("signed_bad_signature".into()),
    };
    let wire = serde_json::to_value(&refused).unwrap();
    assert_eq!(wire["reason"], json!("signed_bad_signature"));
    assert_eq!(
        serde_json::from_value::<ServerEvent>(wire).unwrap(),
        refused
    );
    // a lapse clears the card (additive within protocol 5)
    let wire = json!({"type": "signed_approval", "id": "a7deadbeef",
        "words": "golden mountain", "state": "expired", "deadline_ms": 0});
    match serde_json::from_value::<ServerEvent>(wire).unwrap() {
        ServerEvent::SignedApproval { state, .. } => {
            assert_eq!(state, crate::SignedApprovalState::Expired)
        }
        other => panic!("{other:?}"),
    }
}

/// A stage event's note is optional at the end:
/// an older event reads as none, absent stays absent on the wire.
#[test]
fn admin_stage_event_note_is_optional_at_the_end() {
    use super::AdminStageEvent;
    let older: AdminStageEvent =
        serde_json::from_value(json!({"kind": "stage", "at": "2026-10-14T18:00:00Z"})).unwrap();
    assert_eq!(older.note, None);
    assert!(serde_json::to_value(&older).unwrap().get("note").is_none());
    let noted = AdminStageEvent {
        note: Some("kept pane w3:p1: last pane of its workspace".into()),
        ..older
    };
    let wire = serde_json::to_value(&noted).unwrap();
    assert_eq!(
        wire["note"],
        json!("kept pane w3:p1: last pane of its workspace")
    );
    assert_eq!(
        serde_json::from_value::<AdminStageEvent>(wire).unwrap(),
        noted
    );
}

/// The fleet snapshot's away-doctor rows are
/// optional at the end: an older snapshot reads as none, a row round-trips.
#[test]
fn admin_fleet_away_doctor_is_optional_at_the_end() {
    use super::{AdminAwayDoctor, AdminFleetSnapshot};
    let older = json!({
        "protocol_version": 5, "observed_at_ms": "1", "enabled": true, "connected": true,
        "adapter": null, "interval_s": 30, "at_ms": "1", "snapshots_total": "1",
        "hosts": [], "recent": []
    });
    let mut fleet: AdminFleetSnapshot = serde_json::from_value(older).unwrap();
    assert_eq!(fleet.away_doctor, None);
    assert!(serde_json::to_value(&fleet)
        .unwrap()
        .get("away_doctor")
        .is_none());
    fleet.away_doctor = Some(vec![AdminAwayDoctor {
        host: "hub1".into(),
        fallback: Some("lab-mini-access".into()),
        master: "no master".into(),
        ok: false,
        checked_at: "2026-10-14T18:00:00Z".into(),
        stale: false,
        from: None,
        access: Some("expired".into()),
    }]);
    let wire = serde_json::to_value(&fleet).unwrap();
    // `access`, never a key with `token` in it (the Admin socket aliases those)
    assert_eq!(wire["away_doctor"][0]["access"], "expired");
    assert!(wire["away_doctor"][0].get("token").is_none());
    assert_eq!(wire["away_doctor"][0]["master"], "no master");
    let back: AdminFleetSnapshot = serde_json::from_value(wire).unwrap();
    assert_eq!(back, fleet);
    // what a gateway's socket sent (the key aliased): the row still decodes, its
    // access not reported
    let aliased: AdminAwayDoctor = serde_json::from_value(json!({
        "host": "hub1", "fallback": "homelab-cloudflare", "redacted-id-1": "valid",
        "master": "master running", "ok": true, "checked_at": "2026-10-16T14:47:56Z",
        "stale": true, "from": "laptop"
    }))
    .unwrap();
    assert_eq!(aliased.access, None);
}
