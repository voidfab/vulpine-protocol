//! The card is its own fallback. No id, transcript, absolute timestamp or
//! client-specific object may be needed to read it.
use vulpine_protocol::{
    card_table, degrade_card, validate_card_at, AdminTurnStageSpan, AdminTurnStages, PanelBlock,
    PanelBlockKind, ReplyTiming, ADMIN_TURN_STAGES,
};

fn recorded(first: u32, end: u32) -> AdminTurnStages {
    let spans = [
        (0, 120),
        (120.min(first), first),
        (first, first + 20),
        (first + 20, first + 270),
        (first + 270, end),
    ];
    AdminTurnStages {
        turn_id: "not-for-display".into(),
        final_at_ms: 1_800_000_000_704_u64.into(),
        stages: ADMIN_TURN_STAGES
            .into_iter()
            .zip(spans)
            .map(|(stage, (start_ms, end_ms))| AdminTurnStageSpan {
                stage: stage.into(),
                start_ms,
                end_ms,
            })
            .collect(),
    }
}

#[test]
fn director_reply_narration_marks_the_wait_not_the_later_total() {
    let timing = ReplyTiming::from_tracks(&recorded(1240, 1650)).unwrap();
    let (line, end) = timing.narration();
    assert_eq!(line, timing.card(None).summary);
    assert_eq!(
        &line[..end.unwrap()],
        "First text took the longest: 1120 ms"
    );
    let tie = ReplyTiming::from_spans([(0, 100), (100, 200), (200, 220), (220, 250), (250, 260)])
        .unwrap();
    let (line, end) = tie.narration();
    assert_eq!(line, tie.card(None).summary);
    assert_eq!(end, None);
}

#[test]
fn director_reply_terminal_projection_matches_the_native_walkthrough() {
    let pin = ReplyTiming::from_tracks(&recorded(1240, 1650)).unwrap();
    let earlier = [770, 890, 960, 1240, 930, 600, 760, 1010, 1850, 810]
        .map(|ms| ReplyTiming::from_tracks(&recorded(ms - 410, ms)).unwrap());
    let mut table: vulpine_protocol::TableSpec =
        serde_json::from_str(include_str!("fixtures/reply-timing-table.v1.json")).unwrap();
    assert_eq!(card_table(&pin.card(Some(&earlier))), table);
    table.rows.truncate(6);
    assert_eq!(card_table(&pin.card(None)), table);
}

#[test]
fn director_reply_text_only_keeps_every_measurement_without_guessing_from_a_title() {
    let pin = ReplyTiming::from_tracks(&recorded(1240, 1650)).unwrap();
    let prior = (0..10)
        .map(|i| ReplyTiming::from_tracks(&recorded(100, u32::MAX - i - 1)).unwrap())
        .collect::<Vec<_>>();
    let mut card = pin.card(Some(&prior));
    let original = card.clone();
    assert_eq!(degrade_card(&mut card, &[PanelBlockKind::Table]), 0);
    assert_eq!(card, original);
    assert_eq!(degrade_card(&mut card, &[]), 2);
    validate_card_at(&card).unwrap();
    assert_eq!(card.summary, original.summary);
    let [PanelBlock::Text(anchor), PanelBlock::Text(history)] = card.blocks.as_slice() else {
        panic!("not a compact card");
    };
    assert!(anchor.text.contains("Commit 120 ms"));
    assert!(anchor.text.contains("First text 1120 ms"));
    assert!(anchor.text.contains("Playback 140 ms"));
    assert!(anchor.text.contains("This reply 1650 ms"));
    assert!(history.text.contains("newest first") && history.text.contains("ms"));
    for timing in prior {
        assert!(history.text.contains(&timing.total_ms().to_string()));
    }
    assert!(anchor.text.chars().count() <= 160 && history.text.chars().count() <= 160);
    let mut forged = original;
    forged.summary = "An arbitrary table".into();
    degrade_card(&mut forged, &[]);
    let PanelBlock::Text(first) = &forged.blocks[0] else {
        panic!()
    };
    assert_eq!(first.text, "a table of 6 rows");
}

#[test]
fn director_reply_compact_preserves_the_overlap_instead_of_implying_additive_waits() {
    for spans in [
        [(0, 120), (45, 45), (45, 65), (65, 315), (315, 390)],
        [
            (0, 1_500_000_000),
            (1_000_000_000, 1_000_000_000),
            (1_000_000_000, 2_000_000_000),
            (2_000_000_000, 3_000_000_000),
            (3_000_000_000, 4_000_000_000),
        ],
    ] {
        let timing = ReplyTiming::from_spans(spans).unwrap();
        let mut card = timing.card(None);
        assert_eq!(degrade_card(&mut card, &[]), 1);
        validate_card_at(&card).unwrap();
        let PanelBlock::Text(body) = &card.blocks[0] else {
            panic!("missing text fallback");
        };
        assert!(body
            .text
            .contains(&format!("First text 0 ms at {} ms", spans[1].1)));
        assert!(body
            .text
            .ends_with(&format!("This reply {} ms", timing.total_ms())));
        assert_eq!(
            vulpine_protocol::panel_block_text(&card.blocks[0]),
            body.text
        );
    }
}

#[test]
fn director_reply_tracks_reject_partial_or_invented_milestones() {
    let mut r = recorded(1240, 1650);
    r.stages[2].start_ms += 1;
    assert!(ReplyTiming::from_tracks(&r).is_none());
    let mut r = recorded(1240, 1650);
    r.stages[1].stage = "request".into();
    assert!(ReplyTiming::from_tracks(&r).is_none());
    let mut r = recorded(1240, 1650);
    r.stages.pop();
    assert!(ReplyTiming::from_tracks(&r).is_none());
    assert!(ReplyTiming::from_tracks(&recorded(1240, 1490)).is_none());
}

#[test]
fn director_reply_tracks_use_real_spans_not_the_sum_of_prefetch_and_commit() {
    let timing = ReplyTiming::from_tracks(&recorded(45, 390)).unwrap();
    assert_eq!(timing.total_ms(), 390);
    assert_eq!(timing.spans()[1], (45, 45));
    let card = timing.card(None);
    validate_card_at(&card).unwrap();
    assert!(card.summary.contains("390 ms"));
    assert!(card_table(&card)
        .rows
        .iter()
        .any(|row| row[0] == "First text" && row[1].contains("0 ms")));
    assert_eq!(ReplyTiming::recognize(&card).unwrap().0, timing);
}

#[test]
fn director_reply_tracks_compare_ten_older_measurements_without_replacing_the_anchor() {
    let timing = ReplyTiming::from_tracks(&recorded(1240, 1650)).unwrap();
    let initial = timing.card(None);
    let history = (0..10)
        .map(|n| ReplyTiming::from_tracks(&recorded(180, 500 + n)).unwrap())
        .collect::<Vec<_>>();
    let comparison = timing.card(Some(&history));
    for card in [&initial, &comparison] {
        validate_card_at(card).unwrap();
        let json = serde_json::to_string(card).unwrap();
        assert!(!json.contains("not-for-display") && !json.contains("1800000000704"));
        let table = card_table(card);
        assert!(table
            .rows
            .iter()
            .any(|row| row[0] == "First text" && row[1].contains("1120 ms")));
        assert!(table
            .rows
            .iter()
            .any(|row| row[0] == "This reply" && row[1].contains("1650 ms")));
        assert_eq!(ReplyTiming::recognize(card).unwrap().0, timing);
    }
    assert!(initial.summary.contains("First text") && initial.summary.contains("1120 ms"));
    assert_eq!(initial.blocks[0], comparison.blocks[0]);
    let (_, prior) = ReplyTiming::recognize(&comparison).unwrap();
    assert_eq!(prior.unwrap(), (500..510).collect::<Vec<u32>>());
    let plain = card_table(&comparison);
    assert_eq!(plain.rows.len(), 16);
    for (i, r) in plain.rows[6..].iter().enumerate() {
        assert_eq!(
            r,
            &[format!("{} earlier", i + 1), format!("{} ms", 500 + i)]
        );
    }
    assert!(timing
        .card(Some(&history[..3]))
        .summary
        .contains("3 earlier"));
    assert!(timing.card(Some(&[])).summary.contains("No earlier"));
    let mut forged = comparison;
    forged.summary = "The network was slow.".into();
    assert!(ReplyTiming::recognize(&forged).is_none());
}

#[test]
fn director_reply_tracks_never_name_a_winner_for_a_tie_or_call_a_tie_faster() {
    // Both first text and voice generation took 250 ms.
    let timing = ReplyTiming::from_tracks(&recorded(370, 720)).unwrap();
    let card = timing.card(None);
    assert!(!card.summary.contains("longest"));
    assert!(timing.dominant().is_none());
    let history = [
        timing,
        ReplyTiming::from_tracks(&recorded(180, 500)).unwrap(),
        ReplyTiming::from_tracks(&recorded(370, 820)).unwrap(),
    ];
    let comparison = timing.card(Some(&history));
    assert!(
        comparison.summary.contains("1 of 3 earlier"),
        "{}",
        comparison.summary
    );
    let mut altered = comparison;
    let vulpine_protocol::PanelBlock::Table(t) = &mut altered.blocks[0] else {
        panic!()
    };
    t.rows[0][1] = "0 ms".into();
    assert!(ReplyTiming::recognize(&altered).is_none());
}
