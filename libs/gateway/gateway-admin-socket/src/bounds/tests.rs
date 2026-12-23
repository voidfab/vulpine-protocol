//! The response check runs from admin_markers alone, and the
//! pipelines' closed words come from the shared table at build time.

use vulpine_protocol::{AdminPipelinesSnapshot, AdminResponse, ADMIN_PROTOCOL_VERSION};

use super::pipelines::{
    closed_words, AGENT_KINDS, CARRIERS, CLOSED_WORDS, HELD_BY, SKIP_WHYS, STALL_SIGNALS,
    STALL_SIGNALS_WIRE, START_PROOFS,
};
use super::validate_admin_response;

/// A raw text, not one json! call: the host's thirty keys pass serde_json's macro recursion limit.
const HOST: &str = r#"{"label": "laptop", "role": "console", "reachable": true, "error": null,
    "hostname": null, "os": null, "arch": null, "cpus": null, "uptime_s": null, "load_1m": null,
    "load_5m": null, "load_15m": null, "mem_total_mb": null, "mem_available_mb": null, "disk_total_gb": null,
    "disk_free_gb": null, "logins": [], "ssh_sessions": [], "services": [], "listeners": 0,
    "herdr_present": false, "herdr_version": null, "herdr_server": false, "agents": [], "tailnet": false,
    "probe_ms": null, "elapsed_ms": null, "seen_at_ms": "1"}"#;

fn pipelines(store: &str) -> AdminResponse {
    AdminResponse::Pipelines {
        pipelines: AdminPipelinesSnapshot {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1_791_000_000_000.into(),
            store: store.to_string(),
            include_closed: false,
            records: 0,
            closed_hidden: 0,
            files_rejected: 0,
            pipelines: Vec::new(),
        },
    }
}

#[test]
fn the_full_response_check_runs_without_the_gateway() {
    let error = |protocol_version| AdminResponse::Error {
        protocol_version,
        request_id: None,
        code: "x".to_string(),
        message: "y".to_string(),
    };
    assert!(validate_admin_response(&error(ADMIN_PROTOCOL_VERSION)).is_ok());
    assert!(validate_admin_response(&error(ADMIN_PROTOCOL_VERSION + 1)).is_err());
    // The pipelines arm reads the closed store words
    assert!(validate_admin_response(&pipelines("ok")).is_ok());
    assert!(validate_admin_response(&pipelines("absent")).is_ok());
    assert!(validate_admin_response(&pipelines("elsewhere")).is_err());
}

#[test]
fn the_build_time_words_are_the_tables_words() {
    let table: serde_json::Value = serde_json::from_str(CLOSED_WORDS).unwrap();
    assert_eq!(table["schema"], "pipeline-closed-words/1");
    let words = |key: &str| -> Vec<String> {
        table[key]
            .as_array()
            .unwrap_or_else(|| panic!("no {key} in the table"))
            .iter()
            .map(|w| w.as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(words("agent_kinds"), AGENT_KINDS);
    assert_eq!(words("carriers"), CARRIERS);
    assert_eq!(words("start_proofs"), START_PROOFS);
    assert_eq!(words("held_by"), HELD_BY);
    assert_eq!(words("stall_signals"), STALL_SIGNALS);
    assert_eq!(words("stall_signals_wire"), STALL_SIGNALS_WIRE);
    assert!(
        STALL_SIGNALS_WIRE.iter().all(|w| !w.contains("token")),
        "a wire word the socket's sanitizer would blank"
    );
    assert_eq!(words("skip_whys"), SKIP_WHYS);
}

#[test]
fn the_parser_reads_a_key_not_a_value_that_names_it() {
    const TABLE: &str = r#"{ "about": "carriers", "carriers" : [ "a" ,"b-c"],
        "x": [] }"#;
    assert_eq!(closed_words::<2>(TABLE, "carriers"), ["a", "b-c"]);
    assert_eq!(closed_words::<0>(TABLE, "x"), [""; 0]);
}

#[test]
#[should_panic(expected = "more words than the constant holds")]
fn a_table_with_an_extra_word_stops_the_build() {
    closed_words::<1>(r#"{"k": ["a", "b"]}"#, "k");
}

#[test]
#[should_panic(expected = "fewer words than the constant holds")]
fn a_table_missing_a_word_stops_the_build() {
    closed_words::<3>(r#"{"k": ["a", "b"]}"#, "k");
}

#[test]
#[should_panic(expected = "a key is missing")]
fn a_missing_key_stops_the_build() {
    closed_words::<1>(r#"{"k": ["a"]}"#, "agent_kinds");
}

#[test]
fn a_continuity_id_is_one_rule() {
    use super::caps::background_work::continuity_id_is_valid;
    assert!(continuity_id_is_valid("voice:glyph-1"));
    assert!(!continuity_id_is_valid(""));
    assert!(!continuity_id_is_valid(" padded"));
    assert!(!continuity_id_is_valid("line\nbreak"));
    assert!(!continuity_id_is_valid(&"x".repeat(201)));
}

/// A fleet host's own launchd jobs are bounded like the gateway host's: the station's labels, at most
/// `FLEET_JOBS_MAX`; an app-launch row an older gateway still lists decodes.
#[test]
fn a_fleet_hosts_jobs_are_bounded() {
    let fleet = |jobs: serde_json::Value| -> AdminResponse {
        let mut host: serde_json::Value = serde_json::from_str(HOST).unwrap();
        host["launchd_jobs"] = jobs;
        serde_json::from_value(serde_json::json!({
            "type": "fleet",
            "fleet": {
                "protocol_version": ADMIN_PROTOCOL_VERSION, "observed_at_ms": "1", "enabled": true,
                "connected": true, "adapter": null, "interval_s": 30, "at_ms": "1",
                "snapshots_total": "1", "recent": [], "hosts": [host]
            }
        }))
        .unwrap()
    };
    let job = |label: &str| serde_json::json!({"label": label, "running": true, "last_exit": 0});
    validate_admin_response(&fleet(serde_json::json!([
        job("com.voidfab.vulpine.glyph-relay"),
        job("application.com.voidfab.vulpine.1.2")
    ])))
    .expect("the station's labels pass");
    assert!(validate_admin_response(&fleet(serde_json::json!([job("com.apple.Finder")]))).is_err());
    let many: Vec<serde_json::Value> = (0..65)
        .map(|n| job(&format!("com.voidfab.vulpine.j{n}")))
        .collect();
    assert!(validate_admin_response(&fleet(serde_json::Value::Array(many))).is_err());
}

#[test]
fn counter_sums_reject_u32_wraparound_without_panicking() {
    use super::operator_affect::validate_operator_affect;
    use super::pipelines::{acceptance_is_bounded, contract_counts_are_bounded};
    use vulpine_protocol::{
        AdminContractCounts, AdminDecisionShadowSnapshot, AdminDecisionShadowWindow,
        AdminEffortCounts, AdminEffortHistogram, AdminOperatorAffect, AdminPipelineAcceptance,
        AdminPipelineRow,
    };

    let shadow = AdminResponse::DecisionShadow {
        decision_shadow: AdminDecisionShadowSnapshot {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1u64.into(),
            enabled: true,
            recent: AdminDecisionShadowWindow {
                label: "recent".to_string(),
                asked: 0,
                decided: u32::MAX,
                abstained: 1,
                errors: 0,
                entries: Vec::new(),
                latency_p50_ms: None,
                latency_p95_ms: None,
                is_command_rate: None,
                bleed_share: None,
                fired_during_playback: 0,
                last_at_ms: None,
                asks: None,
                by_shape: None,
            },
            sessions: Vec::new(),
            pair: None,
            pick: None,
        },
    };
    assert!(validate_admin_response(&shadow).is_err());

    let affect = AdminOperatorAffect {
        opt_in: true,
        opted_in_at_ms: Some(1u64.into()),
        paused: None,
        receipt_state: Some("missing".to_string()),
        receipt: None,
        friction: None,
        effort_histogram: Some(AdminEffortHistogram {
            counts: AdminEffortCounts {
                whispered: u32::MAX,
                soft: 1,
                normal: 0,
                raised: 0,
            },
            lombard_count: 0,
            total: 0,
        }),
    };
    assert!(validate_operator_affect(&affect).is_err());

    let mut row: AdminPipelineRow = serde_json::from_value(serde_json::json!({
        "name": "p",
        "host": "hub1",
        "stage": 1,
        "of": 1,
        "disputed": 0,
        "stale": false,
        "updated_at_ms": "1"
    }))
    .unwrap();
    row.contract = Some(AdminContractCounts {
        files_passed: 0,
        files_total: u32::MAX,
        commands_passed: 0,
        commands_total: 1,
    });
    assert!(!contract_counts_are_bounded(&row));
    row.acceptance = Some(AdminPipelineAcceptance {
        files: u32::MAX,
        commands: 1,
        met: false,
    });
    assert!(!acceptance_is_bounded(&row));
}

/// A name the Admin prints holds no escape sequence and no hidden direction character.
#[test]
fn an_avatar_name_carries_no_control_or_hidden_direction_character() {
    use super::avatar::{admin_avatar_row_is_valid, admin_name};
    for good in ["wave", "head tilt", "\u{7b11}\u{9854}", "caf\u{e9}"] {
        assert!(admin_name(good), "{good:?}");
        assert!(admin_avatar_row_is_valid(&[good.to_string()], None));
    }
    for bad in ["wave\u{1b}[2J", "a\nb", "a\u{202e}b", "a\u{200b}b", " ", ""] {
        assert!(!admin_name(bad), "{bad:?}");
        assert!(!admin_avatar_row_is_valid(&[bad.to_string()], None));
    }
}

fn pi_spend(edit: impl FnOnce(&mut serde_json::Value)) -> AdminResponse {
    let day = serde_json::json!({"day": "2026-11-22", "cost_microdollars": "1", "turns": "1", "sessions": 1});
    let mut spend = serde_json::json!({
        "protocol_version": ADMIN_PROTOCOL_VERSION, "observed_at_ms": "1", "scanned_at_ms": "1",
        "sessions_dir_ok": true, "files_seen": 1, "parse_failures": 0, "today": day,
        "week_cost_microdollars": "1", "week_turns": "1", "by_day": [],
        "by_model": [{"model": "xai/grok-4.6", "cost_microdollars": "1", "turns": "1", "sessions": 1}],
        "by_tool": [{"tool": "bash", "calls": 1}],
        "recent": [{"id": "01a20125-2bdd-7000-84e4-15021b3ffd6d", "name": "read a/b and c",
            "started_at_ms": "1", "last_at_ms": "1", "model": "openai/gpt-oss-20b", "turns": 1,
            "cost_microdollars": "1", "tool_calls": 0}]
    });
    edit(&mut spend);
    serde_json::from_value(serde_json::json!({"type": "pi_spend", "pi_spend": spend})).unwrap()
}

#[test]
fn a_pi_spend_answer_is_bounded_and_its_labels_are_no_paths() {
    let models = |count: usize| {
        pi_spend(|spend| {
            let row = spend["by_model"][0].clone();
            spend["by_model"] = serde_json::Value::Array(vec![row; count]);
        })
    };
    validate_admin_response(&models(1)).expect("an ordinary answer passes");
    validate_admin_response(&models(512)).expect("as many rows as the gateway can send pass");
    assert!(validate_admin_response(&models(513)).is_err());
    for path in [
        "/opt/x",
        " /opt/x",
        "~/x",
        "\t~/x",
        "~",
        "\\\\host\\x",
        "C:\\x",
    ] {
        let model = pi_spend(|spend| spend["by_model"][0]["model"] = path.into());
        assert!(validate_admin_response(&model).is_err(), "model {path:?}");
        let tool = pi_spend(|spend| spend["by_tool"][0]["tool"] = path.into());
        assert!(validate_admin_response(&tool).is_err(), "tool {path:?}");
        let id = pi_spend(|spend| spend["recent"][0]["id"] = path.into());
        assert!(validate_admin_response(&id).is_err(), "id {path:?}");
    }
    // A session's name is a person's own words: one that starts like a home path does not cost the whole card (the
    // gateway's export blanks it), a rooted one is refused as before.
    let name = |text: &str| pi_spend(|spend| spend["recent"][0]["name"] = text.to_string().into());
    validate_admin_response(&name("~/x cleanup")).expect("a name is not a path");
    assert!(validate_admin_response(&name("/opt/x")).is_err());
}

/// Every list of the home, room-speaker, home-action and fleet answers stops where the gateway's own export stops.
#[test]
fn a_household_answer_cannot_carry_an_endless_list() {
    let answer = |kind: &str, lists: &[&str], over: Option<&str>, row: &serde_json::Value| {
        let mut body = match kind {
            "home" => serde_json::json!({"enabled": true, "connected": true, "source": null,
                "upstream": null, "events_total": "1", "churn_dropped": "0", "reconnects": "0"}),
            "home_actions" => {
                serde_json::json!({"enabled": true, "allow_kinds": [], "confirm_subjects": []})
            }
            _ => {
                serde_json::json!({"enabled": true, "connected": true, "adapter": null, "interval_s": 30,
                "at_ms": "1", "snapshots_total": "1"})
            }
        };
        body["protocol_version"] = ADMIN_PROTOCOL_VERSION.into();
        body["observed_at_ms"] = "1".into();
        for list in lists {
            let count = if over == Some(*list) { 513 } else { 0 };
            body[*list] = serde_json::Value::Array(vec![row.clone(); count]);
        }
        serde_json::from_value::<AdminResponse>(serde_json::json!({"type": kind, kind: body}))
    };
    let words = serde_json::json!("light");
    let full = answer("home_actions", &["recent", "allow_kinds"], None, &words).unwrap();
    validate_admin_response(&full).expect("an ordinary answer passes");
    let over = answer(
        "home_actions",
        &["recent", "allow_kinds"],
        Some("allow_kinds"),
        &words,
    );
    assert!(validate_admin_response(&over.unwrap()).is_err());

    let host: serde_json::Value = serde_json::from_str(HOST).unwrap();
    let full = answer("fleet", &["hosts", "recent"], None, &host).unwrap();
    validate_admin_response(&full).expect("an ordinary answer passes");
    let over = answer("fleet", &["hosts", "recent"], Some("hosts"), &host).unwrap();
    assert!(validate_admin_response(&over).is_err());
}
