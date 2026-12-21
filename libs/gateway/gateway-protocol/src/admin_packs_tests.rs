//! Packs: the wire shapes round-trip, and every answer is held to its bounds.

use serde_json::json;

use super::*;
use crate::{AdminRequest, AdminResponse, ADMIN_PROTOCOL_VERSION};

fn packs(answer: AdminPacksAnswer) -> AdminPacks {
    AdminPacks {
        protocol_version: ADMIN_PROTOCOL_VERSION,
        observed_at_ms: 1_792_074_476_000_u64.into(),
        answer,
    }
}

pub(crate) fn row() -> AdminPackRow {
    AdminPackRow {
        id: "byo-stt-mynah".into(),
        title: "Bring your own STT".into(),
        summary: Some("A Nemotron transcriber on this Mac, bound as the stt slot.".into()),
        category: Some("speech".into()),
        publisher: AdminPackPublisher::FirstParty,
        installed_version: Some("1.0.0".into()),
        available_version: Some("1.1.0".into()),
        state: "update_available".into(),
        components: vec![
            AdminPackComponent {
                id: "mynah-nemotron".into(),
                kind: "hardpoint".into(),
                contract: "hardpoint.stt".into(),
                at_least: "1.0".into(),
                below: 2,
                state: "installed".into(),
                reason: None,
            },
            AdminPackComponent {
                id: "glyph-dusk".into(),
                kind: "look".into(),
                contract: "look".into(),
                at_least: "1.0".into(),
                below: 2,
                state: "held".into(),
                reason: Some("no_look_contract".into()),
            },
        ],
        capabilities: vec!["audio_in".into()],
        egress: vec!["huggingface.co".into()],
        approval: "confirm_before_write".into(),
        bytes: 1_200_000_000_u64.into(),
        memory_peak_mb: Some(900),
        deprecated_contracts: Vec::new(),
        last_outcome: Some("ok".into()),
        last_receipt_at_ms: Some(1_792_070_000_000_u64.into()),
    }
}

pub(crate) fn plan() -> AdminPackPlan {
    AdminPackPlan {
        plan_id: "pack-plan-1".into(),
        digest: "ab".repeat(32),
        pack: "byo-stt-mynah".into(),
        version: "1.1.0".into(),
        action: AdminPackAction::Update,
        confirm: "byo-stt-mynah@1.1.0".into(),
        steps: vec!["verify".into(), "fetch_assets".into(), "swap".into()],
        depends: vec![AdminPackRef {
            id: "qwentts-cpp".into(),
            version: "0.4.2".into(),
        }],
        bytes: 1_200_000_000_u64.into(),
        files: 7,
        capabilities_added: vec!["audio_in".into()],
        egress_added: Vec::new(),
        approval: "confirm_before_write".into(),
        memory_peak_mb: Some(900),
        requires: vec!["gateway".into(), "tcc:microphone".into()],
        held: Vec::new(),
        binds_affected: vec!["house".into()],
        needs_idle: true,
        expires_at_ms: 1_792_075_076_000_u64.into(),
    }
}

pub(crate) fn receipt() -> AdminPackReceipt {
    AdminPackReceipt {
        receipt_id: "pack-receipt-9".into(),
        action: AdminPackAction::Update,
        pack: "byo-stt-mynah".into(),
        from_version: Some("1.0.0".into()),
        to_version: Some("1.1.0".into()),
        door: "admin".into(),
        steps: vec![
            AdminPackReceiptStep {
                step: "verify".into(),
                outcome: "ok".into(),
                reason: None,
                ms: 41,
            },
            AdminPackReceiptStep {
                step: "hardpoint_qualify".into(),
                outcome: "refused".into(),
                reason: Some("qualification_failed".into()),
                ms: 812,
            },
        ],
        outcome: "reverted".into(),
        held: Vec::new(),
        at_ms: 1_792_074_476_000_u64.into(),
    }
}

#[test]
fn the_requests_are_tagged_snake_case_and_round_trip() {
    let requests = [
        (
            AdminRequest::GetPacks {
                category: Some("speech".into()),
                include_available: true,
            },
            json!({"type": "get_packs", "category": "speech", "include_available": true}),
        ),
        (
            AdminRequest::PacksOp {
                op: AdminPacksOp::Plan {
                    id: "herdr-ops".into(),
                    version: None,
                    action: AdminPackAction::Install,
                },
            },
            json!({"type": "packs_op", "op": {"op": "plan", "id": "herdr-ops", "action": "install"}}),
        ),
        (
            AdminRequest::PacksOp {
                op: AdminPacksOp::Apply {
                    plan_id: "pack-plan-1".into(),
                    confirm: "herdr-ops@1.0.0".into(),
                },
            },
            json!({"type": "packs_op", "op": {"op": "apply", "plan_id": "pack-plan-1", "confirm": "herdr-ops@1.0.0"}}),
        ),
        (
            AdminRequest::PacksOp {
                op: AdminPacksOp::Refresh,
            },
            json!({"type": "packs_op", "op": {"op": "refresh"}}),
        ),
        (
            AdminRequest::GetPackReceipts {
                id: None,
                limit: 64,
            },
            json!({"type": "get_pack_receipts", "limit": 64}),
        ),
    ];
    for (request, wire) in requests {
        assert_eq!(serde_json::to_value(&request).unwrap(), wire);
        let back: AdminRequest = serde_json::from_value(wire).unwrap();
        assert_eq!(back, request);
    }
    // include_available defaults to false: an older Admin's bare GetPacks still decodes.
    let bare: AdminRequest = serde_json::from_value(json!({"type": "get_packs"})).unwrap();
    assert_eq!(
        bare,
        AdminRequest::GetPacks {
            category: None,
            include_available: false
        }
    );
}

#[test]
fn every_answer_round_trips_and_passes_its_bounds() {
    let answers = [
        AdminPacksAnswer::View {
            packs: vec![row()],
            index: Some(AdminPackIndex {
                channel: "stable".into(),
                generated_at_ms: 1_792_000_000_000_u64.into(),
                signer: "vulpine-tools-2026".into(),
                fresh: true,
            }),
            jobs: vec![AdminPackJob {
                job_id: "pack-job-3".into(),
                pack: Some("byo-stt-mynah".into()),
                action: Some(AdminPackAction::Update),
                phase: "fetch_assets".into(),
                done_bytes: 600_000_000_u64.into(),
                total_bytes: 1_200_000_000_u64.into(),
                ms: 9_000,
                reason: None,
            }],
        },
        AdminPacksAnswer::Plan {
            plan: Box::new(plan()),
        },
        AdminPacksAnswer::Receipts {
            receipts: vec![receipt()],
        },
        AdminPacksAnswer::Unavailable {
            reason: "packs_off".into(),
        },
        AdminPacksAnswer::Refused {
            reason: "plan_stale".into(),
        },
    ];
    for answer in answers {
        let reply = AdminResponse::Packs {
            packs: Box::new(packs(answer)),
        };
        let wire = serde_json::to_value(&reply).unwrap();
        assert_eq!(wire["type"], "packs");
        let back: AdminResponse = serde_json::from_value(wire).unwrap();
        assert_eq!(back, reply);
        let AdminResponse::Packs { packs } = back else {
            unreachable!()
        };
        assert_eq!(validate_admin_packs(&packs), Ok(()), "{packs:?}");
    }
    let unavailable = serde_json::to_value(packs(AdminPacksAnswer::Unavailable {
        reason: "not_built".into(),
    }))
    .unwrap();
    assert_eq!(
        unavailable["answer"],
        json!({"kind": "unavailable", "reason": "not_built"})
    );
}

#[test]
fn requests_are_held_to_their_shapes() {
    assert_eq!(validate_packs_op(&AdminPacksOp::Refresh), Ok(()));
    let plan = |id: &str, version: Option<&str>| AdminPacksOp::Plan {
        id: id.into(),
        version: version.map(Into::into),
        action: AdminPackAction::Remove,
    };
    assert_eq!(validate_packs_op(&plan("herdr-ops", Some("1.2.3"))), Ok(()));
    assert_eq!(validate_packs_op(&plan("../etc", None)), Err("id"));
    assert_eq!(validate_packs_op(&plan("Herdr", None)), Err("id"));
    assert_eq!(
        validate_packs_op(&plan("herdr-ops", Some("1.2"))),
        Err("version")
    );
    assert_eq!(
        validate_packs_op(&plan("herdr-ops", Some("01.2.3"))),
        Err("version")
    );
    let apply = |plan_id: &str, confirm: &str| AdminPacksOp::Apply {
        plan_id: plan_id.into(),
        confirm: confirm.into(),
    };
    assert_eq!(validate_packs_op(&apply("p-1", "herdr-ops@1.0.0")), Ok(()));
    assert_eq!(
        validate_packs_op(&apply("p 1", "herdr-ops@1.0.0")),
        Err("plan_id")
    );
    assert_eq!(
        validate_packs_op(&apply("p-1", "herdr-ops")),
        Err("confirm")
    );
    assert_eq!(
        validate_packs_op(&apply("p-1", "herdr-ops@1.0.0@x")),
        Err("confirm")
    );
    assert_eq!(
        validate_packs_op(&AdminPacksOp::Cancel {
            job_id: "x".repeat(65)
        }),
        Err("job_id")
    );
    assert_eq!(validate_get_packs(Some("ops")), Ok(()));
    assert_eq!(validate_get_packs(Some("everything")), Err("category"));
    assert_eq!(validate_get_pack_receipts(None, 64), Ok(()));
    assert_eq!(validate_get_pack_receipts(None, 65), Err("limit"));
    assert_eq!(validate_get_pack_receipts(None, 0), Err("limit"));
    assert_eq!(validate_get_pack_receipts(Some("a/b"), 1), Err("id"));
}

#[test]
fn an_answer_is_held_to_its_bounds() {
    let view = |packs_rows: Vec<AdminPackRow>| {
        packs(AdminPacksAnswer::View {
            packs: packs_rows,
            index: None,
            jobs: Vec::new(),
        })
    };
    assert_eq!(
        validate_admin_packs(&view(vec![row(); PACKS_MAX_ROWS])),
        Ok(())
    );
    assert_eq!(
        validate_admin_packs(&view(vec![row(); PACKS_MAX_ROWS + 1])),
        Err("packs")
    );
    let mut nine = row();
    nine.components = vec![nine.components[0].clone(); 9];
    assert_eq!(
        validate_admin_packs(&view(vec![nine; PACKS_MAX_ROWS])),
        Err("packs.components"),
        "the view's total component bound keeps it inside the socket's node bound"
    );
    let mut wide = row();
    wide.components = vec![wide.components[0].clone(); PACK_COMPONENTS_MAX + 1];
    assert_eq!(
        validate_admin_packs(&view(vec![wide])),
        Err("packs.components")
    );
    let mut odd = row();
    odd.state = "installing".into();
    assert_eq!(validate_admin_packs(&view(vec![odd])), Err("packs.state"));
    let mut odd = row();
    odd.components[0].below = 1;
    assert_eq!(
        validate_admin_packs(&view(vec![odd])),
        Err("packs.components")
    );
    assert!(pack_range_ok("1.4", 2) && !pack_range_ok("1", 2) && !pack_range_ok("01.0", 2));
    let mut odd = row();
    odd.capabilities = vec!["root".into()];
    assert_eq!(
        validate_admin_packs(&view(vec![odd])),
        Err("packs.capabilities")
    );
    let mut odd = plan();
    odd.confirm = "byo-stt-mynah@1.0.0".into();
    assert_eq!(
        validate_admin_packs(&packs(AdminPacksAnswer::Plan {
            plan: Box::new(odd)
        })),
        Err("plan.confirm")
    );
    let mut odd = plan();
    odd.steps = vec!["run_script".into()];
    assert_eq!(
        validate_admin_packs(&packs(AdminPacksAnswer::Plan {
            plan: Box::new(odd)
        })),
        Err("plan.steps")
    );
    let mut odd = receipt();
    odd.steps[1].reason = None;
    assert_eq!(
        validate_admin_packs(&packs(AdminPacksAnswer::Receipts {
            receipts: vec![odd]
        })),
        Err("receipts")
    );
    assert_eq!(
        validate_admin_packs(&packs(AdminPacksAnswer::Receipts {
            receipts: vec![receipt(); PACK_RECEIPTS_MAX + 1]
        })),
        Err("receipts")
    );
    assert_eq!(
        validate_admin_packs(&packs(AdminPacksAnswer::Unavailable {
            reason: "down".into()
        })),
        Err("reason")
    );
    assert_eq!(
        validate_admin_packs(&packs(AdminPacksAnswer::Refused {
            reason: "packs_off".into()
        })),
        Err("reason")
    );
    let mut stale = packs(AdminPacksAnswer::Unavailable {
        reason: "packs_off".into(),
    });
    stale.protocol_version = 5;
    assert_eq!(validate_admin_packs(&stale), Err("protocol_version"));
}

/// The strings an answer must never carry: a home path, a pack folder path, a URL with a query, a URL without one,
/// an iroh-style fetch ticket, a mail address.
pub(crate) const FORBIDDEN: [&str; 6] = [
    "~/Library/Application Support/Vulpine/packs",
    "packs/byo-stt-mynah/1.1.0",
    "https://huggingface.co/x/resolve/main/m.bin?download=true",
    "https://relay.example",
    "blobaeqm4gsqvrjzltmrtd2gctqaxoabqqbvqcuucamaaxg3ddb5qb3cxanfbcyx7fqsshb2",
    "owner@example.org",
];

#[test]
fn no_text_field_carries_a_path_url_query_or_ticket() {
    for bad in FORBIDDEN {
        let mut odd = row();
        odd.title = bad.chars().take(PACK_TITLE_MAX).collect();
        assert_ne!(
            validate_admin_packs(&packs(AdminPacksAnswer::View {
                packs: vec![odd],
                index: None,
                jobs: Vec::new()
            })),
            Ok(()),
            "title {bad}"
        );
        let mut odd = row();
        odd.summary = Some(format!("Fetched from {bad} at install"));
        assert_ne!(
            validate_admin_packs(&packs(AdminPacksAnswer::View {
                packs: vec![odd],
                index: None,
                jobs: Vec::new()
            })),
            Ok(()),
            "summary {bad}"
        );
        let mut odd = row();
        odd.egress = vec![bad.into()];
        assert_ne!(
            validate_admin_packs(&packs(AdminPacksAnswer::View {
                packs: vec![odd],
                index: None,
                jobs: Vec::new()
            })),
            Ok(()),
            "egress {bad}"
        );
        let mut odd = row();
        odd.components[0].contract = bad.chars().take(PACK_CONTRACT_MAX).collect();
        assert_ne!(
            validate_admin_packs(&packs(AdminPacksAnswer::View {
                packs: vec![odd],
                index: None,
                jobs: Vec::new()
            })),
            Ok(()),
            "contract {bad}"
        );
        let mut odd = plan();
        odd.requires = vec![format!("host:{bad}")];
        assert_ne!(
            validate_admin_packs(&packs(AdminPacksAnswer::Plan {
                plan: Box::new(odd)
            })),
            Ok(()),
            "requires {bad}"
        );
        let mut odd = receipt();
        odd.steps[1].reason = Some(bad.into());
        assert_ne!(
            validate_admin_packs(&packs(AdminPacksAnswer::Receipts {
                receipts: vec![odd]
            })),
            Ok(()),
            "reason {bad}"
        );
    }
}
