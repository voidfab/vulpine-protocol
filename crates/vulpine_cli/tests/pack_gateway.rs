//! `vulpine pack list|plan|install|enable|disable|update|remove|receipts|cancel|refresh` against a
//! fake gateway: a unix socket in an owner-only folder with the Admin's two markers, which answers each request the
//! way the gateway's pack manager does. The verbs go through the owner socket's authenticated client, so the markers, the
//! byte bound and every response bound are the real ones.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use vulpine_cli::ext_pack_gateway::{run, GatewayEnv, SocketLink};
use vulpine_cli::ext_pack_verbs::{self, PackEnv};
use vulpine_protocol::{
    AdminPackAction, AdminPackJob, AdminPackPlan, AdminPackPublisher, AdminPackReceipt,
    AdminPackReceiptStep, AdminPackRow, AdminPacks, AdminPacksAnswer, AdminPacksOp, AdminRequest,
    AdminResponse, ADMIN_PROTOCOL_VERSION,
};

type Seen = Arc<Mutex<Vec<AdminRequest>>>;

struct Fake {
    dir: tempfile::TempDir,
    seen: Seen,
}

fn packs(answer: AdminPacksAnswer) -> AdminResponse {
    AdminResponse::Packs {
        packs: Box::new(AdminPacks {
            protocol_version: ADMIN_PROTOCOL_VERSION,
            observed_at_ms: 1_000_u64.into(),
            answer,
        }),
    }
}

fn plan(action: AdminPackAction) -> AdminPackPlan {
    AdminPackPlan {
        plan_id: "pack-plan-1".into(),
        digest: "ab".repeat(32),
        pack: "porch-tts".into(),
        version: "1.0.0".into(),
        action,
        confirm: "porch-tts@1.0.0".into(),
        steps: vec!["verify".into(), "stage".into(), "register_disabled".into()],
        depends: Vec::new(),
        bytes: 2048_u64.into(),
        files: 2,
        capabilities_added: vec!["audio_out".into()],
        egress_added: Vec::new(),
        approval: "confirm_before_write".into(),
        memory_peak_mb: None,
        requires: vec!["gateway".into()],
        held: Vec::new(),
        binds_affected: Vec::new(),
        needs_idle: false,
        expires_at_ms: 601_000_u64.into(),
    }
}

fn job(phase: &str) -> AdminPackJob {
    AdminPackJob {
        job_id: "pack-job-1".into(),
        pack: Some("porch-tts".into()),
        action: Some(AdminPackAction::Install),
        phase: phase.into(),
        done_bytes: 0_u64.into(),
        total_bytes: 2048_u64.into(),
        ms: 12,
        reason: None,
    }
}

fn row(state: &str) -> AdminPackRow {
    AdminPackRow {
        id: "porch-tts".into(),
        title: "Porch speaker voice".into(),
        summary: None,
        category: Some("speech".into()),
        publisher: AdminPackPublisher::Local,
        installed_version: None,
        available_version: Some("1.0.0".into()),
        state: state.into(),
        components: Vec::new(),
        capabilities: vec!["audio_out".into()],
        egress: Vec::new(),
        approval: "confirm_before_write".into(),
        bytes: 2048_u64.into(),
        memory_peak_mb: None,
        deprecated_contracts: Vec::new(),
        last_outcome: None,
        last_receipt_at_ms: None,
    }
}

fn receipt(outcome: &str) -> AdminPackReceipt {
    AdminPackReceipt {
        receipt_id: "pack-receipt-1".into(),
        action: AdminPackAction::Install,
        pack: "porch-tts".into(),
        from_version: None,
        to_version: Some("1.0.0".into()),
        door: "admin".into(),
        steps: vec![AdminPackReceiptStep {
            step: "verify".into(),
            outcome: "ok".into(),
            reason: None,
            ms: 3,
        }],
        outcome: outcome.into(),
        held: Vec::new(),
        at_ms: 2_000_u64.into(),
    }
}

/// The request, up to where the client ends it. macOS now and then loses the wakeup of a read that is already blocked
/// when the other side shuts down its writing, and that read then hangs until the client gives up after 30 s; so this
/// asks again rather than blocks. The real gateway waits on kqueue, where the same loss was not seen.
fn read_request(stream: &mut UnixStream) -> Vec<u8> {
    let (mut body, mut chunk) = (Vec::new(), [0_u8; 4096]);
    stream.set_nonblocking(true).unwrap();
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => panic!("the fake gateway could not read a request: {error}"),
        }
    }
    stream.set_nonblocking(false).unwrap();
    body
}

/// A gateway that serves `answer(request, nth)` and records every request it was sent.
fn fake_gateway(answer: impl Fn(&AdminRequest, usize) -> AdminResponse + Send + 'static) -> Fake {
    let dir = tempfile::Builder::new()
        .prefix("pc")
        .tempdir_in(std::env::temp_dir())
        .unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    for (name, body) in [
        (".fox9-admin-owner", "fox9-admin-socket-v1\n"),
        (".fox9-admin-endpoint", "admin.sock\n"),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let listener = UnixListener::bind(dir.path().join("admin.sock")).unwrap();
    let seen: Seen = Arc::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for (nth, stream) in listener.incoming().enumerate() {
            let Ok(mut stream) = stream else { break };
            let body = read_request(&mut stream);
            let request: AdminRequest = serde_json::from_slice(&body).unwrap();
            let reply = answer(&request, nth);
            log.lock().unwrap().push(request);
            stream
                .write_all(&serde_json::to_vec(&reply).unwrap())
                .unwrap();
        }
    });
    Fake { dir, seen }
}

fn env(dir: &Path, tty: bool) -> GatewayEnv {
    GatewayEnv {
        tty,
        admin_dir: dir.to_path_buf(),
        poll: Duration::from_millis(1),
    }
}

fn pack(fake: &Fake, tty: bool, words: &[&str]) -> vulpine_cli::tool_verbs::Outcome {
    let (verb, rest) = words.split_first().unwrap();
    let rest: Vec<String> = rest.iter().map(|w| (*w).to_string()).collect();
    run(
        verb,
        &rest,
        &env(fake.dir.path(), tty),
        &SocketLink {
            admin_dir: fake.dir.path().to_path_buf(),
        },
    )
}

fn ops(fake: &Fake) -> Vec<String> {
    fake.seen
        .lock()
        .unwrap()
        .iter()
        .map(|r| match r {
            AdminRequest::GetPacks { .. } => "get_packs".to_string(),
            AdminRequest::GetPackReceipts { .. } => "get_receipts".to_string(),
            AdminRequest::PacksOp { op } => match op {
                AdminPacksOp::Plan { action, .. } => format!("plan:{}", action.word()),
                AdminPacksOp::Apply { confirm, .. } => format!("apply:{confirm}"),
                AdminPacksOp::Refresh => "refresh".into(),
                AdminPacksOp::Cancel { .. } => "cancel".into(),
            },
            _ => "other".into(),
        })
        .collect()
}

/// The manager's happy path: plan card, apply job, the job running once then gone from the view, the receipt.
fn manager(request: &AdminRequest, nth: usize) -> AdminResponse {
    let _ = nth;
    match request {
        AdminRequest::GetPacks { .. } => packs(AdminPacksAnswer::View {
            packs: vec![row("available")],
            index: None,
            jobs: vec![job("done")],
        }),
        AdminRequest::GetPackReceipts { .. } => packs(AdminPacksAnswer::Receipts {
            receipts: vec![receipt("ok")],
        }),
        AdminRequest::PacksOp { op } => match op {
            AdminPacksOp::Plan { action, .. } => packs(AdminPacksAnswer::Plan {
                plan: Box::new(plan(*action)),
            }),
            AdminPacksOp::Apply { confirm, .. } if confirm != "porch-tts@1.0.0" => {
                packs(AdminPacksAnswer::Refused {
                    reason: "confirm_mismatch".into(),
                })
            }
            AdminPacksOp::Apply { .. } => packs(AdminPacksAnswer::Job { job: job("queued") }),
            AdminPacksOp::Refresh => packs(AdminPacksAnswer::Refused {
                reason: "index_unavailable".into(),
            }),
            AdminPacksOp::Cancel { .. } => packs(AdminPacksAnswer::Job { job: job("verify") }),
        },
        _ => panic!("a request a pack verb never sends"),
    }
}

#[test]
fn list_reads_the_packs_view_and_prints_json_when_piped() {
    let fake = fake_gateway(manager);
    let out = pack(&fake, false, &["list"]);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let v: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(v["schema"], "vulpine.extension-pack-list.v1");
    assert_eq!(v["packs"][0]["id"], "porch-tts");
    assert_eq!(ops(&fake), ["get_packs"]);
    let seen = fake.seen.lock().unwrap();
    match &seen[0] {
        AdminRequest::GetPacks {
            include_available, ..
        } => assert!(*include_available),
        other => panic!("{other:?}"),
    }
    drop(seen);
    let text = pack(&fake, true, &["list", "--installed"]);
    assert_eq!(text.code, 0);
    assert!(text.stdout.starts_with("porch-tts"), "{}", text.stdout);
    let seen = fake.seen.lock().unwrap();
    match &seen[1] {
        AdminRequest::GetPacks {
            include_available, ..
        } => assert!(!*include_available),
        other => panic!("{other:?}"),
    }
}

#[test]
fn plan_changes_nothing_and_names_the_confirmation() {
    let fake = fake_gateway(manager);
    let out = pack(&fake, false, &["plan", "porch-tts", "--action", "remove"]);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let v: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(v["plan"]["confirm"], "porch-tts@1.0.0");
    assert_eq!(v["plan"]["action"], "remove");
    assert_eq!(ops(&fake), ["plan:remove"]);
}

#[test]
fn install_without_yes_prints_the_plan_and_applies_nothing() {
    let fake = fake_gateway(manager);
    let out = pack(&fake, true, &["install", "porch-tts"]);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("porch-tts@1.0.0"), "{}", out.stdout);
    assert!(out.stdout.contains("rerun with --yes"), "{}", out.stdout);
    assert_eq!(ops(&fake), ["plan:install"]);
    let json = pack(&fake, false, &["install", "porch-tts"]);
    let v: Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(
        (v["ok"].as_bool(), v["applied"].as_bool()),
        (Some(false), Some(false))
    );
    let wrong = pack(
        &fake,
        false,
        &["install", "porch-tts", "--confirm", "porch-tts@9.9.9"],
    );
    assert_eq!(wrong.code, 1);
    assert_eq!(
        serde_json::from_str::<Value>(&wrong.stdout).unwrap()["reason"],
        "confirm_mismatch"
    );
    assert!(
        !ops(&fake).iter().any(|op| op.starts_with("apply")),
        "a mismatched confirmation never reaches the gateway"
    );
}

#[test]
fn install_yes_plans_applies_waits_and_prints_the_receipt() {
    let fake = fake_gateway(manager);
    let out = pack(&fake, false, &["install", "porch-tts", "--yes"]);
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    let v: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(v["schema"], "vulpine.extension-pack-install.v1");
    assert_eq!(v["applied"], true);
    assert_eq!(v["job"]["phase"], "done");
    assert_eq!(v["receipt"]["outcome"], "ok");
    assert_eq!(
        ops(&fake),
        [
            "plan:install",
            "apply:porch-tts@1.0.0",
            "get_packs",
            "get_receipts"
        ]
    );
    let text = pack(
        &fake,
        true,
        &["install", "porch-tts", "--confirm", "porch-tts@1.0.0"],
    );
    assert_eq!(text.code, 0, "{}", text.stdout);
    assert!(text.stdout.contains("receipt:"), "{}", text.stdout);
}

/// The gateway restarted, or eight newer jobs pushed this one out: its receipt says how it ended, and a verb that finds
/// neither does not claim it worked.
#[test]
fn a_job_that_left_the_view_ends_as_its_receipt_says() {
    for (receipts, code, phase) in [
        (vec![receipt("ok")], 0, "done"),
        (vec![receipt("refused")], 1, "unknown"),
        (Vec::new(), 1, "unknown"),
    ] {
        let label = format!("{receipts:?}");
        let fake = fake_gateway(move |request, nth| match request {
            AdminRequest::GetPacks { .. } => packs(AdminPacksAnswer::View {
                packs: Vec::new(),
                index: None,
                jobs: Vec::new(),
            }),
            AdminRequest::GetPackReceipts { .. } => packs(AdminPacksAnswer::Receipts {
                receipts: receipts.clone(),
            }),
            other => manager(other, nth),
        });
        let out = pack(&fake, false, &["install", "porch-tts", "--yes"]);
        assert_eq!(out.code, code, "{label}: {}", out.stdout);
        let v: Value = serde_json::from_str(&out.stdout).unwrap();
        assert_eq!(v["ok"], code == 0, "{label}");
        assert_eq!(v["job"]["phase"], phase, "{label}");
    }
}

/// The receipt read back must be this job's: an older one of the same pack says nothing about it.
#[test]
fn an_older_receipt_does_not_speak_for_a_job_that_left_the_view() {
    let fake = fake_gateway(|request, nth| match request {
        AdminRequest::GetPacks { .. } => packs(AdminPacksAnswer::View {
            packs: Vec::new(),
            index: None,
            jobs: Vec::new(),
        }),
        AdminRequest::GetPackReceipts { .. } => {
            let mut other = receipt("ok");
            other.action = AdminPackAction::Remove;
            packs(AdminPacksAnswer::Receipts {
                receipts: vec![other],
            })
        }
        other => manager(other, nth),
    });
    let out = pack(&fake, false, &["install", "porch-tts", "--yes"]);
    assert_eq!(out.code, 1, "{}", out.stdout);
}

#[test]
fn each_lifecycle_verb_plans_its_own_action() {
    for verb in ["enable", "disable", "update", "rollback", "remove"] {
        let fake = fake_gateway(manager);
        let out = pack(&fake, false, &[verb, "porch-tts", "--yes", "--no-wait"]);
        assert_eq!(out.code, 0, "{verb}: {}{}", out.stdout, out.stderr);
        assert_eq!(ops(&fake)[0], format!("plan:{verb}"));
    }
}

#[test]
fn a_failed_job_exits_one_with_its_reason() {
    let fake = fake_gateway(|request, nth| match request {
        AdminRequest::GetPacks { .. } => {
            let mut failed = job("failed");
            failed.reason = Some("verify_refused".into());
            packs(AdminPacksAnswer::View {
                packs: Vec::new(),
                index: None,
                jobs: vec![failed],
            })
        }
        AdminRequest::GetPackReceipts { .. } => packs(AdminPacksAnswer::Receipts {
            receipts: vec![receipt("refused")],
        }),
        other => manager(other, nth),
    });
    let out = pack(&fake, false, &["install", "porch-tts", "--yes"]);
    assert_eq!(out.code, 1, "{}", out.stdout);
    let v: Value = serde_json::from_str(&out.stdout).unwrap();
    assert_eq!(v["job"]["reason"], "verify_refused");
    assert_eq!(v["receipt"]["outcome"], "refused");
}

#[test]
fn a_refusal_and_packs_off_exit_one_with_the_gateways_word() {
    let refusing = fake_gateway(|_, _| {
        packs(AdminPacksAnswer::Refused {
            reason: "unknown_pack".into(),
        })
    });
    let out = pack(&refusing, false, &["install", "nope-pack", "--yes"]);
    assert_eq!(out.code, 1);
    assert_eq!(
        serde_json::from_str::<Value>(&out.stdout).unwrap()["reason"],
        "unknown_pack"
    );
    let off = fake_gateway(|_, _| {
        packs(AdminPacksAnswer::Unavailable {
            reason: "packs_off".into(),
        })
    });
    let out = pack(&off, true, &["list"]);
    assert_eq!(out.code, 1);
    assert!(out.stdout.contains("packs_off"), "{}", out.stdout);
    assert!(
        out.stdout.contains("[packs] enabled = true"),
        "{}",
        out.stdout
    );
}

#[test]
fn receipts_refresh_and_cancel_are_one_request_each() {
    let fake = fake_gateway(manager);
    let out = pack(&fake, false, &["receipts", "porch-tts", "--limit", "3"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    assert_eq!(
        serde_json::from_str::<Value>(&out.stdout).unwrap()["receipts"][0]["pack"],
        "porch-tts"
    );
    // The first-party index is not built gateway-side yet: refresh says so, exit 1.
    assert_eq!(pack(&fake, false, &["refresh"]).code, 1);
    assert_eq!(pack(&fake, false, &["cancel", "pack-job-1"]).code, 0);
    assert_eq!(pack(&fake, false, &["receipts", "--limit", "0"]).code, 64);
    assert_eq!(ops(&fake), ["get_receipts", "refresh", "cancel"]);
}

#[test]
fn usage_and_io_have_their_codes() {
    let fake = fake_gateway(manager);
    assert_eq!(pack(&fake, false, &["install"]).code, 64);
    assert_eq!(pack(&fake, false, &["install", "a-b", "c-d"]).code, 64);
    assert_eq!(pack(&fake, false, &["list", "--bogus"]).code, 64);
    assert_eq!(
        pack(&fake, false, &["plan", "porch-tts", "--action", "bind"]).code,
        64
    );
    assert_eq!(
        pack(&fake, false, &["install", "porch-tts", "--timeout", "0"]).code,
        64
    );
    assert!(ops(&fake).is_empty(), "usage errors never reach the socket");
    // No gateway: the folder is missing, an I/O error.
    let missing = tempfile::tempdir().unwrap();
    let out = ext_pack_verbs::run(
        &[
            "list".to_string(),
            "--admin-dir".to_string(),
            missing.path().join("none").to_str().unwrap().to_string(),
        ],
        &PackEnv {
            tty: false,
            repo: None,
            admin_dir: None,
        },
    );
    assert_eq!(out.code, 2, "{}{}", out.stdout, out.stderr);
}
