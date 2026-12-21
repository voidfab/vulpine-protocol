//! Moved out of lib.rs's test module; a pure move, `super::*` still reaches the crate root.

use super::*;
use serde_json::json;

fn bar(series: Vec<(&str, Vec<f64>)>) -> RenderData {
    RenderData::Chart(ChartSpec {
        title: Some("Gateway events, last 15 min".into()),
        series: series
            .into_iter()
            .map(|(label, values)| ChartSeries {
                label: label.into(),
                points: None,
                values: Some(values),
            })
            .collect(),
        unit: Some("events".into()),
    })
}

#[test]
fn render_event_round_trips_and_omits_an_unset_ttl() {
    let event = ServerEvent::Render {
        render_id: "render-1".into(),
        kind: RenderComponentKind::Bar,
        data: bar(vec![("brain", vec![4.0]), ("stt", vec![2.0])]),
        status: RenderStatus::Complete,
        ttl_ms: None,
        turn_id: None,
    };
    let wire = serde_json::to_value(&event).unwrap();
    assert_eq!(
        wire,
        json!({"type": "render", "render_id": "render-1", "kind": "bar.v1",
            "data": {"title": "Gateway events, last 15 min", "series": [
                {"label": "brain", "values": [4.0]}, {"label": "stt", "values": [2.0]}
            ], "unit": "events"}, "status": "complete"})
    );
    assert_eq!(serde_json::from_value::<ServerEvent>(wire).unwrap(), event);

    let table = json!({"type": "render", "render_id": "r2", "kind": "table.v1",
        "data": {"columns": ["kind", "count"], "rows": [["brain", "4"]]},
        "status": "partial", "ttl_ms": 30000});
    match serde_json::from_value::<ServerEvent>(table).unwrap() {
        ServerEvent::Render {
            kind,
            data,
            status,
            ttl_ms,
            ..
        } => {
            assert_eq!(kind, RenderComponentKind::Table);
            assert!(matches!(data, RenderData::Table(_)));
            assert_eq!(status, RenderStatus::Partial);
            assert_eq!(ttl_ms, Some(30_000));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn render_body_refuses_unknown_fields_and_unknown_kinds() {
    // An unknown field (a color, an html body) fits neither shape.
    let colored = json!({"type": "render", "render_id": "r", "kind": "bar.v1",
        "data": {"series": [{"label": "a", "values": [1.0], "color": "red"}]},
        "status": "complete"});
    assert!(serde_json::from_value::<ServerEvent>(colored).is_err());
    let html = json!({"type": "render", "render_id": "r", "kind": "bar.v1",
        "data": {"html": "<b>x</b>"}, "status": "complete"});
    assert!(serde_json::from_value::<ServerEvent>(html).is_err());
    let unknown_kind = json!({"type": "render", "render_id": "r", "kind": "pie.v1",
        "data": {"series": [{"label": "a", "values": [1.0]}]}, "status": "complete"});
    assert!(serde_json::from_value::<ServerEvent>(unknown_kind).is_err());
}

#[test]
fn validate_render_refuses_each_closed_reason() {
    let ok = bar(vec![("brain", vec![4.0])]);
    let bar_kind = RenderComponentKind::Bar;
    assert_eq!(validate_render("r1", bar_kind, &ok, None), Ok(()));
    assert_eq!(
        validate_render("r1", RenderComponentKind::Table, &ok, None),
        Err(RenderRefusal::ShapeMismatch)
    );
    assert_eq!(
        validate_render("", bar_kind, &ok, None),
        Err(RenderRefusal::BadEnvelope)
    );
    assert_eq!(
        validate_render("r1", bar_kind, &ok, Some(10)),
        Err(RenderRefusal::BadEnvelope)
    );
    assert_eq!(
        validate_render("r1", bar_kind, &bar(vec![]), None),
        Err(RenderRefusal::Empty)
    );
    let markup = bar(vec![("<script>", vec![1.0])]);
    assert_eq!(
        validate_render("r1", bar_kind, &markup, None),
        Err(RenderRefusal::BadText)
    );
    let nan = bar(vec![("a", vec![f64::NAN])]);
    assert_eq!(
        validate_render("r1", bar_kind, &nan, None),
        Err(RenderRefusal::NotFinite)
    );
    let too_many: Vec<(&str, Vec<f64>)> = (0..25).map(|_| ("a", vec![1.0])).collect();
    assert_eq!(
        validate_render("r1", bar_kind, &bar(too_many), None),
        Err(RenderRefusal::OverLimit)
    );
    // A bar takes values, never points; a series needs exactly one.
    let points = RenderData::Chart(ChartSpec {
        title: None,
        series: vec![ChartSeries {
            label: "a".into(),
            points: Some(vec![ChartPoint { x: 0.0, y: 1.0 }]),
            values: None,
        }],
        unit: None,
    });
    assert_eq!(
        validate_render("r1", bar_kind, &points, None),
        Err(RenderRefusal::ShapeMismatch)
    );
    let line_kind = RenderComponentKind::Line;
    assert_eq!(validate_render("r1", line_kind, &points, None), Ok(()));
    let long_line = RenderData::Chart(ChartSpec {
        title: None,
        series: vec![ChartSeries {
            label: "a".into(),
            points: None,
            values: Some(vec![1.0; render_limits::LINE_POINTS_MAX + 1]),
        }],
        unit: None,
    });
    assert_eq!(
        validate_render("r1", line_kind, &long_line, None),
        Err(RenderRefusal::OverLimit)
    );
    let ragged = RenderData::Table(TableSpec {
        columns: vec!["a".into(), "b".into()],
        rows: vec![vec!["1".into()]],
    });
    assert_eq!(
        validate_render("r1", RenderComponentKind::Table, &ragged, None),
        Err(RenderRefusal::OverLimit)
    );
    assert_eq!(RenderRefusal::NotFinite.as_str(), "not_finite");
}

fn heatmap(columns: usize, rows: usize) -> RenderData {
    RenderData::Heatmap(HeatmapSpec {
        title: Some("Updates by hour".into()),
        x_labels: (0..columns).map(|c| format!("{c:02}h")).collect(),
        y_labels: (0..rows).map(|r| format!("day {r}")).collect(),
        cells: (0..rows)
            .map(|r| (0..columns).map(|c| (r * columns + c) as f64).collect())
            .collect(),
        unit: Some("updates".into()),
    })
}

/// `heatmap.v1` is a grid body that round-trips
/// untagged beside the chart and table bodies, and refuses a ragged,
/// oversized, non-finite or marked-up grid with the closed reasons.
#[test]
fn heatmap_kind_round_trips_and_refuses_each_closed_reason() {
    let kind = RenderComponentKind::Heatmap;
    let wire = json!({"type": "render", "render_id": "r1", "kind": "heatmap.v1",
        "data": {"x_labels": ["00h", "01h"], "y_labels": ["mon"],
            "cells": [[1.0, 2.5]]}, "status": "complete"});
    let event: ServerEvent = serde_json::from_value(wire.clone()).unwrap();
    let ServerEvent::Render { data, .. } = &event else {
        panic!("render");
    };
    assert!(matches!(data, RenderData::Heatmap(_)));
    assert_eq!(validate_render("r1", kind, data, None), Ok(()));
    assert_eq!(serde_json::to_value(&event).unwrap(), wire);

    assert_eq!(validate_render("r1", kind, &heatmap(24, 24), None), Ok(()));
    // A chart body for the heatmap kind, and a heatmap body for a chart kind.
    let bar_body = RenderData::Chart(ChartSpec {
        title: None,
        series: vec![ChartSeries {
            label: "a".into(),
            points: None,
            values: Some(vec![1.0]),
        }],
        unit: None,
    });
    assert_eq!(
        validate_render("r1", kind, &bar_body, None),
        Err(RenderRefusal::ShapeMismatch)
    );
    assert_eq!(
        validate_render("r1", RenderComponentKind::Bar, &heatmap(2, 2), None),
        Err(RenderRefusal::ShapeMismatch)
    );
    assert_eq!(
        validate_render("r1", kind, &heatmap(0, 2), None),
        Err(RenderRefusal::Empty)
    );
    // 49 columns, 25 rows, and 30 x 24 = 720 cells are each over.
    for (columns, rows) in [(49, 1), (1, 25), (30, 24)] {
        assert_eq!(
            validate_render("r1", kind, &heatmap(columns, rows), None),
            Err(RenderRefusal::OverLimit),
            "{columns} x {rows}"
        );
    }
    let RenderData::Heatmap(mut ragged) = heatmap(3, 2) else {
        unreachable!()
    };
    ragged.cells[1].pop();
    assert_eq!(
        validate_render("r1", kind, &RenderData::Heatmap(ragged), None),
        Err(RenderRefusal::OverLimit)
    );
    let RenderData::Heatmap(mut nan) = heatmap(2, 2) else {
        unreachable!()
    };
    nan.cells[0][0] = f64::INFINITY;
    assert_eq!(
        validate_render("r1", kind, &RenderData::Heatmap(nan), None),
        Err(RenderRefusal::NotFinite)
    );
    let RenderData::Heatmap(mut markup) = heatmap(2, 2) else {
        unreachable!()
    };
    markup.y_labels[0] = "<b>".into();
    assert_eq!(
        validate_render("r1", kind, &RenderData::Heatmap(markup), None),
        Err(RenderRefusal::BadText)
    );
    // A color is an unknown field: no body shape takes it.
    let colored = json!({"type": "render", "render_id": "r", "kind": "heatmap.v1",
        "data": {"x_labels": ["a"], "y_labels": ["b"], "cells": [[1.0]],
            "high_color": "red"}, "status": "complete"});
    assert!(serde_json::from_value::<ServerEvent>(colored).is_err());
}

/// The frontend's render receipt is a closed,
/// appended client frame; `reason` is optional and omitted when unset,
/// and an outcome or reason outside the closed sets fails to parse.
#[test]
fn render_receipt_frame_is_closed_and_appended() {
    let drawn = ClientControl::RenderReceipt {
        render_id: "gateway-events".into(),
        kind: "bar.v1".into(),
        outcome: RenderReceiptOutcome::Drawn,
        reason: None,
    };
    let wire = serde_json::to_value(&drawn).unwrap();
    assert_eq!(
        wire,
        json!({"type": "render_receipt", "render_id": "gateway-events",
            "kind": "bar.v1", "outcome": "drawn"})
    );
    assert_eq!(
        serde_json::from_value::<ClientControl>(wire).unwrap(),
        drawn
    );
    let refused: ClientControl = serde_json::from_value(json!({"type": "render_receipt",
        "render_id": "render-2", "kind": "pie.v1", "outcome": "refused",
        "reason": "unknown_kind"}))
    .unwrap();
    assert!(matches!(
        refused,
        ClientControl::RenderReceipt {
            outcome: RenderReceiptOutcome::Refused,
            reason: Some(RenderReceiptReason::UnknownKind),
            ..
        }
    ));
    for bad in [
        json!({"type": "render_receipt", "render_id": "r", "kind": "bar.v1", "outcome": "shown"}),
        json!({"type": "render_receipt", "render_id": "r", "kind": "bar.v1",
            "outcome": "refused", "reason": "too_pretty"}),
    ] {
        assert!(serde_json::from_value::<ClientControl>(bad).is_err());
    }
    assert_eq!(RenderReceiptOutcome::Dropped.as_str(), "dropped");
    assert_eq!(RenderReceiptReason::NoPanel.as_str(), "no_panel");
    // An older Admin row has no receipts; a row without any omits them.
    let old: AdminRenderRouting =
        serde_json::from_value(json!({"kinds": [], "sent": 1, "dropped": 0})).unwrap();
    assert_eq!(old.receipts, None);
    assert!(serde_json::to_value(&old)
        .unwrap()
        .get("receipts")
        .is_none());
}

/// `observe_session` names its session
/// or not; the observed events wrap the observed session's own frame.
#[test]
fn observe_session_frames_round_trip() {
    let any: ClientControl = serde_json::from_value(json!({"type": "observe_session"})).unwrap();
    assert_eq!(any, ClientControl::ObserveSession { session_id: None });
    assert_eq!(
        serde_json::to_value(&any).unwrap(),
        json!({"type": "observe_session"})
    );
    let named = ClientControl::ObserveSession {
        session_id: Some("s-1".into()),
    };
    assert_eq!(
        serde_json::to_value(&named).unwrap(),
        json!({"type": "observe_session", "session_id": "s-1"})
    );
    let observed = ServerEvent::Observed {
        session_id: "s-1".into(),
        event: Box::new(ServerEvent::BrainUiAnswered {
            method: "confirm".into(),
            outcome: "confirmed".into(),
            answered_by: "voice".into(),
        }),
    };
    let wire = serde_json::to_value(&observed).unwrap();
    assert_eq!(
        wire,
        json!({"type": "observed", "session_id": "s-1", "event": {
            "type": "brain_ui_answered", "method": "confirm",
            "outcome": "confirmed", "answered_by": "voice"}})
    );
    assert_eq!(
        serde_json::from_value::<ServerEvent>(wire).unwrap(),
        observed
    );
    let ended: ServerEvent = serde_json::from_value(
        json!({"type": "observe_ended", "session_id": "s-1", "reason": "ended"}),
    )
    .unwrap();
    assert!(matches!(ended, ServerEvent::ObserveEnded { .. }));
}

/// An observer's answer names the
/// observed session and carries that session's owner as a resume; the
/// token never reaches a Debug line.
#[test]
fn observed_answer_round_trips_with_the_owner_redacted() {
    let wire = json!({"type": "observed_answer", "session_id": "s-1", "text": "yes",
        "owner": {"mode": "resume", "owner_id": "o-1", "resume_token": "secret-token"}});
    let control: ClientControl = serde_json::from_value(wire.clone()).unwrap();
    assert!(matches!(
        &control,
        ClientControl::ObservedAnswer { session_id, text, owner: ClientOwnerHello::Resume { owner_id, .. } }
            if session_id == "s-1" && text == "yes" && owner_id == "o-1"
    ));
    assert_eq!(serde_json::to_value(&control).unwrap(), wire);
    assert!(!format!("{control:?}").contains("secret-token"));
    assert!(serde_json::from_value::<ClientControl>(
        json!({"type": "observed_answer", "session_id": "s-1", "text": "yes"})
    )
    .is_err());
}

/// The Admin row's role, kind, text_only and
/// observing are appended and optional; an older row has none.
#[test]
fn admin_session_row_carries_role_kind_and_text_only() {
    let old: AdminPresentationSession = serde_json::from_value(json!({
        "interaction_mode": null, "connection_id": "c", "session_id": null,
        "observation_generation": "1", "agent_id": null, "persona_id": null,
        "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
        "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
        "phase": "idle", "input_active": null, "output_active": null,
        "avatar_actions": [], "reduced_motion": null, "listener_state": "unknown",
        "persistent_error": null}))
    .unwrap();
    assert_eq!((old.role, old.kind, old.text_only), (None, None, None));
    assert_eq!(old.observing, None);
    let wire = serde_json::to_value(&old).unwrap();
    for key in ["role", "kind", "text_only", "observing"] {
        assert!(wire.get(key).is_none(), "{key}: {wire}");
    }
    let tui = AdminPresentationSession {
        role: Some(FrontendRole::Ui),
        kind: Some(FrontendKind::Vigil),
        text_only: Some(true),
        ..old
    };
    let wire = serde_json::to_value(&tui).unwrap();
    assert_eq!(
        (&wire["role"], &wire["kind"], &wire["text_only"]),
        (&json!("ui"), &json!("vigil"), &json!(true))
    );
}

#[test]
fn render_kinds_and_render_routing_are_optional_appended_fields() {
    // An older frontend's hello has no `render_kinds`.
    let old: FrontendCapabilities = serde_json::from_value(json!({
        "protocol_version": 5, "audio": null, "tools": [], "avatar_actions": []
    }))
    .unwrap();
    assert_eq!(old.render_kinds, None);
    assert!(serde_json::to_value(&old)
        .unwrap()
        .get("render_kinds")
        .is_none());
    let declared = FrontendCapabilities {
        render_kinds: Some(vec!["bar.v1".into()]),
        ..old.clone()
    };
    let wire = serde_json::to_value(&declared).unwrap();
    assert_eq!(wire["render_kinds"], json!(["bar.v1"]));
    assert_eq!(
        serde_json::from_value::<FrontendCapabilities>(wire).unwrap(),
        declared
    );

    let routing = AdminRenderRouting {
        kinds: vec!["bar.v1".into()],
        sent: 2,
        dropped: 1,
        last_kind: Some("table.v1".into()),
        last_dropped: Some(true),
        last_at_ms: 1_760_000_000_000,
        receipts: None,
        last_producer: None,
        calls_closed: None,
    };
    assert_eq!(
        serde_json::to_value(&routing).unwrap(),
        json!({"kinds": ["bar.v1"], "sent": 2, "dropped": 1,
            "last_kind": "table.v1", "last_dropped": true,
            "last_at_ms": 1_760_000_000_000u64})
    );
    assert_eq!(
        serde_json::to_value(AdminRenderRouting::default()).unwrap(),
        json!({"kinds": [], "sent": 0, "dropped": 0, "last_at_ms": 0})
    );
    // A row without the stamp (a hand-built fixture) still parses.
    let bare: AdminRenderRouting =
        serde_json::from_value(json!({"kinds": [], "sent": 0, "dropped": 0})).unwrap();
    assert_eq!(bare, AdminRenderRouting::default());
}
