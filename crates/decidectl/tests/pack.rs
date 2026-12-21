//! Follow-up: the gateway builds its decision.v1 request from a
//! question pack, so `Pack::request` must say exactly what the Python builder
//! (`request_of`) says: gated options the state closes are cut, a closed
//! family's branch question is dropped, span questions (`criteria_from`) are
//! left out. The packs here are small invented ones (`tests/fixtures/synthetic/`)
//! and the goldens are the Python builder's own output over them, so the crate
//! tests stand alone; `vulpine_pack.rs` runs the same checks over vulpine's
//! real packs.

use decidectl::{AssistantLastSaid, DecisionState, HomeDevice, Pack};
use serde_json::Value;

/// A file under `tests/fixtures/`.
fn fixture(path: &str) -> String {
    format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"))
}

fn pack() -> Pack {
    Pack::from_json(&std::fs::read_to_string(fixture("synthetic/pack-v2.json")).unwrap()).unwrap()
}

fn fixtures() -> Vec<Value> {
    serde_json::from_str(&std::fs::read_to_string(fixture("synthetic/request_of-v2.json")).unwrap())
        .unwrap()
}

#[test]
fn the_request_matches_the_python_builder_for_every_fixture_state() {
    let pack = pack();
    for expected in fixtures() {
        let state: DecisionState = serde_json::from_value(expected["state"].clone()).unwrap();
        let built = pack.request(&state, &[]).unwrap();
        assert_eq!(serde_json::to_value(&built).unwrap(), expected);
    }
}

#[test]
fn a_question_subset_asks_only_those_questions() {
    let pack = pack();
    let state = DecisionState::partial("hey assistant what time");
    let only = ["is_command".to_string(), "complete".to_string()];
    let built = pack.request(&state, &only).unwrap();
    assert_eq!(
        built.questions.keys().cloned().collect::<Vec<_>>(),
        vec!["complete".to_string(), "is_command".to_string()]
    );
    assert_eq!(built.model, "local");
    assert_eq!(built.state["utterance"], "hey assistant what time");
    assert_eq!(built.state["final"], false);
}

#[test]
fn an_unknown_question_in_the_subset_is_refused() {
    let err = pack()
        .request(&DecisionState::partial("x"), &["is_comand".to_string()])
        .unwrap_err();
    assert!(err.contains("is_comand"), "{err}");
}

#[test]
fn a_pack_without_questions_is_refused() {
    assert!(Pack::from_json(r#"{"model": "local"}"#).is_err());
    assert!(Pack::from_json("not json").is_err());
}

/// A state carrying the devices in view and the speaker's room
/// opens the home stage, and `device_pick`'s options are built per request
/// from those devices — exactly as `request_of` builds them for a home-v1 row
/// (`tests/fixtures/vulpine_make_synthetic.py`).
#[test]
fn the_home_stage_matches_the_python_builder_for_home_rows() {
    let pack = pack();
    let cases: Vec<Value> = serde_json::from_str(
        &std::fs::read_to_string(fixture("synthetic/request_of-v2-home.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(cases.len(), 3);
    for case in cases {
        let expected = &case["request"];
        let devices: Vec<HomeDevice> =
            serde_json::from_value(case["home"]["devices"].clone()).unwrap();
        let room = case["home"]["user_room"].as_str();
        let mut state = DecisionState::partial(expected["state"]["utterance"].as_str().unwrap());
        // request_of's row state: a final utterance with every gate open.
        state.final_ = true;
        state.silent_ms = 1000;
        state.home_undo_open = true;
        state.home_open = true;
        state.dictation_open = true;
        let state = state.with_home(&devices, room);
        let built = pack.request(&state, &[]).unwrap();
        assert_eq!(serde_json::to_value(&built).unwrap(), *expected);
    }
}

#[test]
fn without_devices_the_home_stage_stays_closed_and_its_ids_are_named() {
    let pack = pack();
    let built = pack
        .request(&DecisionState::partial("the studio lamp"), &[])
        .unwrap();
    assert!(!built.questions.contains_key("device_pick"));
    assert!(built.state.get("devices").is_none());
    assert_eq!(
        pack.stage_questions("devices"),
        vec![
            "device_pick".to_string(),
            "device_action".to_string(),
            "device_unclear".to_string(),
        ]
    );
    assert!(pack.stage_questions("no-such-stage").is_empty());
}

/// The state says what vulpine itself last said, so `is_command`
/// can read "this is my own echo" from the words; a state without it (every
/// corpus row today) is built exactly as before.
#[test]
fn the_state_carries_what_fox9_last_said_and_omits_it_when_there_is_none() {
    let pack = pack();
    let mut state = DecisionState::partial("in tanzania at about");
    state.assistant_last_said = Some(AssistantLastSaid {
        text: "Mount Kilimanjaro, in Tanzania, at about 19,341 feet.".to_string(),
        ended_ms_ago: 1_400,
    });
    let built = pack.request(&state, &["is_command".to_string()]).unwrap();
    assert_eq!(
        built.state["assistant_last_said"]["text"],
        "Mount Kilimanjaro, in Tanzania, at about 19,341 feet."
    );
    assert_eq!(built.state["assistant_last_said"]["ended_ms_ago"], 1_400);
    let round: DecisionState = serde_json::from_value(built.state.clone()).unwrap();
    assert_eq!(round.assistant_last_said, state.assistant_last_said);

    let silent = pack
        .request(&DecisionState::partial("x"), &["is_command".to_string()])
        .unwrap();
    assert!(silent.state.get("assistant_last_said").is_none());
}

// ---------------------------------------------------------------- the wire's key order
//
// serde_json here has no `preserve_order` (turning it on would reorder every
// JSON object the gateway writes), so a `Value` forgets the pack's order and
// the old wire asked `intent` / `family` / every verb choice alphabetically
// while every receipt asked the pack's order. These tests read the WIRE BYTES'
// key order back with an order-keeping reader (`Keys` below) — the `Value`
// comparisons above are order-blind and could not see the defect.

/// The order a JSON document's object keys were written in, as a tree.
#[derive(Debug, Default, PartialEq)]
struct Keys(Vec<(String, Keys)>);

impl Keys {
    fn names(&self) -> Vec<&str> {
        self.0.iter().map(|(k, _)| k.as_str()).collect()
    }

    fn at(&self, path: &[&str]) -> &Keys {
        path.iter().fold(self, |node, key| {
            &node
                .0
                .iter()
                .find(|(k, _)| k == key)
                .unwrap_or_else(|| panic!("no key {key:?} in {:?}", node.names()))
                .1
        })
    }
}

impl<'de> serde::Deserialize<'de> for Keys {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Keys;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Keys, A::Error> {
                let mut keys = Vec::new();
                while let Some(k) = m.next_key::<String>()? {
                    keys.push((k, m.next_value::<Keys>()?));
                }
                Ok(Keys(keys))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut s: A) -> Result<Keys, A::Error> {
                while s.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(Keys::default())
            }
            fn visit_str<E>(self, _: &str) -> Result<Keys, E> {
                Ok(Keys::default())
            }
            fn visit_bool<E>(self, _: bool) -> Result<Keys, E> {
                Ok(Keys::default())
            }
            fn visit_u64<E>(self, _: u64) -> Result<Keys, E> {
                Ok(Keys::default())
            }
            fn visit_i64<E>(self, _: i64) -> Result<Keys, E> {
                Ok(Keys::default())
            }
            fn visit_f64<E>(self, _: f64) -> Result<Keys, E> {
                Ok(Keys::default())
            }
            fn visit_unit<E>(self) -> Result<Keys, E> {
                Ok(Keys::default())
            }
        }
        d.deserialize_any(V)
    }
}

fn keys_of(bytes: &[u8]) -> Keys {
    serde_json::from_slice(bytes).unwrap()
}

/// A state with every gate open, so every option of every choice is asked.
fn everything_open(utterance: &str) -> DecisionState {
    let mut state = DecisionState::partial(utterance);
    state.final_ = true;
    state.follow_up_open = true;
    state.reading_open = true;
    state.home_undo_open = true;
    state.home_open = true;
    state.dictation_open = true;
    state
}

#[test]
fn the_wire_asks_every_choice_in_the_pack_files_order() {
    for file in ["synthetic/pack-v1.json", "synthetic/pack-v2.json"] {
        let text = std::fs::read_to_string(fixture(file)).unwrap();
        let pack = Pack::from_json(&text).unwrap();
        let file_keys = keys_of(text.as_bytes());
        let built = pack.request(&everything_open("that is all"), &[]).unwrap();
        let wire = decidectl::wire_body(&built, &pack.wire_order()).unwrap();
        let sent = keys_of(&wire);
        // The body is the request, whatever the order.
        assert_eq!(
            serde_json::from_slice::<Value>(&wire).unwrap(),
            serde_json::to_value(&built).unwrap(),
            "{file}"
        );
        let mut choices = 0;
        for (qid, question) in &built.questions {
            let Some(Value::Object(criteria)) = &question.criteria else {
                continue;
            };
            let pack_order: Vec<&str> = file_keys
                .at(&["questions", qid, "criteria"])
                .names()
                .into_iter()
                .filter(|k| criteria.contains_key(*k))
                .collect();
            assert_eq!(
                sent.at(&["questions", qid, "criteria"]).names(),
                pack_order,
                "{file}: {qid}'s options must go in the pack's order"
            );
            choices += usize::from(question.kind == vulpine_protocol::DecisionQuestionType::Choice);
        }
        assert!(choices > 0, "{file}: no choice question was asked");
        let pack_questions: Vec<&str> = file_keys
            .at(&["questions"])
            .names()
            .into_iter()
            .filter(|q| built.questions.contains_key(*q))
            .collect();
        assert_eq!(sent.at(&["questions"]).names(), pack_questions, "{file}");
    }
}

/// The v1 pack's `intent`: hangup first and thinking last
/// of the eight verbs, never alphabetical.
#[test]
fn intent_goes_in_pack_order_not_alphabetical() {
    let text = std::fs::read_to_string(fixture("synthetic/pack-v1.json")).unwrap();
    let pack = Pack::from_json(&text).unwrap();
    let built = pack
        .request(&everything_open("that is all"), &["intent".to_string()])
        .unwrap();
    let sent = keys_of(&decidectl::wire_body(&built, &pack.wire_order()).unwrap());
    let intent = sent.at(&["questions", "intent", "criteria"]).names();
    assert_eq!(
        intent[..8],
        [
            "hangup",
            "status",
            "recalibrate",
            "reading",
            "undo",
            "devices",
            "dictation",
            "thinking"
        ]
    );
}

/// The whole body in the Python builder's order — the questions, each
/// question's `type` / `instructions` / `criteria`, every option's
/// description, the state in `state_schema` order and `device_pick`'s options
/// in the order the devices are in view (`fixtures/vulpine_make_synthetic.py`).
#[test]
fn the_wire_body_is_in_the_python_builders_key_order() {
    let pack = pack();
    let text = std::fs::read_to_string(fixture("synthetic/request_of-v2-ordered.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let ordered: Vec<Keys> = serde_json::from_str(&text).unwrap();
    assert_eq!(cases.len(), 6);
    for (case, order) in cases.iter().zip(&ordered) {
        let expected = &case["request"];
        let state = match case.get("home") {
            None => serde_json::from_value(expected["state"].clone()).unwrap(),
            Some(home) => {
                let devices: Vec<HomeDevice> =
                    serde_json::from_value(home["devices"].clone()).unwrap();
                let mut state: DecisionState =
                    serde_json::from_value(expected["state"].clone()).unwrap();
                state.devices = None;
                state.user_room = None;
                state.with_home(&devices, home["user_room"].as_str())
            }
        };
        let built = pack.request(&state, &[]).unwrap();
        let wire = decidectl::wire_body(&built, &pack.wire_order()).unwrap();
        assert_eq!(&serde_json::from_slice::<Value>(&wire).unwrap(), expected);
        assert_eq!(&keys_of(&wire), order.at(&["request"]));
    }
}

/// No order (`WireOrder::alpha`, the default) is exactly the old wire, so the
/// golden round-trip and every receipt taken before the fix stay comparable.
#[test]
fn the_alpha_order_is_the_old_wire_byte_for_byte() {
    let pack = pack();
    let built = pack.request(&everything_open("that is all"), &[]).unwrap();
    assert_eq!(
        decidectl::wire_body(&built, &decidectl::WireOrder::alpha()).unwrap(),
        serde_json::to_vec(&built).unwrap()
    );
    assert_ne!(
        decidectl::wire_body(&built, &pack.wire_order()).unwrap(),
        serde_json::to_vec(&built).unwrap(),
        "the pack's order is not the alphabet"
    );
}

/// `operator_tone`, the pack's first `score` question, is asked
/// only when named: a whole-pack request leaves it out (every fixture above
/// stays byte-identical), a named subset carries the legend array in order on
/// the wire, and a `score` answer to it passes the reply guard (a score has
/// only its type checked) and round-trips through `DecisionAnswerValue`.
#[test]
fn operator_tone_is_a_score_asked_only_when_named() {
    let pack = pack();
    let state = DecisionState::partial("no I said the studio lamp");
    let whole = pack.request(&state, &[]).unwrap();
    assert!(!whole.questions.contains_key("operator_tone"));
    let only = [
        "is_command".to_string(),
        "complete".to_string(),
        "operator_tone".to_string(),
    ];
    let named = pack.request(&state, &only).unwrap();
    let tone = &named.questions["operator_tone"];
    assert_eq!(tone.kind, vulpine_protocol::DecisionQuestionType::Score);
    assert_eq!(
        tone.criteria,
        Some(serde_json::json!(["calm", "impatient", "frustrated"]))
    );
    let wire: Value =
        serde_json::from_slice(&decidectl::wire_body(&named, &pack.wire_order()).unwrap()).unwrap();
    assert_eq!(
        wire["questions"]["operator_tone"]["criteria"],
        serde_json::json!(["calm", "impatient", "frustrated"])
    );
    let reply: vulpine_protocol::DecisionAnswer = serde_json::from_value(serde_json::json!({
        "model": "local",
        "answers": {
            "is_command": {"type": "noul", "noul": 0.9},
            "complete": {"type": "noul", "noul": 0.8},
            "operator_tone": {
                "type": "score",
                "score": 1.4,
                "legend": {"0": "calm", "1": "impatient", "2": "frustrated"},
                "probabilities": {"0": 0.1, "1": 0.4, "2": 0.5}
            }
        }
    }))
    .unwrap();
    reply.check_reply(&named, 0.02).unwrap();
    let back: vulpine_protocol::DecisionAnswer =
        serde_json::from_value(serde_json::to_value(&reply).unwrap()).unwrap();
    assert_eq!(back, reply);
    match &back.answers["operator_tone"] {
        vulpine_protocol::DecisionAnswerValue::Score { score, legend, .. } => {
            assert_eq!(*score, 1.4);
            assert_eq!(legend["2"], "frustrated");
        }
        other => panic!("not a score: {other:?}"),
    }
}

// ---------------------------------------------------------------- feeds_listed and the closed gate
//
// v3 gates its `list_read` family leaf by the state key `feeds_listed`, which
// only a state said inside 90-second listing window carries. Python's
// `request_of` closes a gate whose key the state lacks (`state.get(gate,
// False)`); the Rust builder must do the same, or a v3 request built here
// would offer `list_read` on every utterance. The v2 pack does not name the
// key, so a v2 request never carries it: the live wire is unchanged.

fn pack_at(file: &str) -> Pack {
    Pack::from_json(&std::fs::read_to_string(fixture(file)).unwrap()).unwrap()
}

/// The Python builder's own v3 requests (`fixtures/vulpine_make_synthetic.py`):
/// the ordinal with the key true, the same words with the key absent, a home row.
#[test]
fn the_v3_feeds_gate_matches_the_python_builder_in_its_order() {
    let pack = pack_at("synthetic/pack-v3.json");
    let text = std::fs::read_to_string(fixture("synthetic/request_of-v3-feeds.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let ordered: Vec<Keys> = serde_json::from_str(&text).unwrap();
    assert_eq!(cases.len(), 3);
    let offered: Vec<bool> = cases
        .iter()
        .map(|c| !c["request"]["questions"]["family"]["criteria"]["list_read"].is_null())
        .collect();
    assert_eq!(offered, [true, false, false], "the fixture's own shape");
    for (case, order) in cases.iter().zip(&ordered) {
        let expected = &case["request"];
        let state: DecisionState = serde_json::from_value(expected["state"].clone()).unwrap();
        let built = pack.request(&state, &[]).unwrap();
        let wire = decidectl::wire_body(&built, &pack.wire_order()).unwrap();
        assert_eq!(&serde_json::from_slice::<Value>(&wire).unwrap(), expected);
        assert_eq!(&keys_of(&wire), order.at(&["request"]));
    }
}

/// A gate whose key the state does not carry is CLOSED (the Python rule), not
/// kept open as an unknown pack: the option is cut before the ask.
#[test]
fn a_gate_whose_key_is_missing_from_the_state_closes() {
    let pack = Pack::from_json(
        r#"{"model": "local",
            "_gates": {"pick": {"gated": "no_such_key", "opened": "final"}},
            "questions": {"pick": {"type": "choice", "instructions": "which",
              "criteria": {"gated": "a", "opened": "b", "none": "c"}}}}"#,
    )
    .unwrap();
    let mut state = DecisionState::partial("x");
    state.final_ = true;
    let built = pack.request(&state, &[]).unwrap();
    let options: Vec<&String> = match &built.questions["pick"].criteria {
        Some(Value::Object(options)) => options.keys().collect(),
        other => panic!("no options: {other:?}"),
    };
    assert_eq!(options, ["none", "opened"]);
}

/// The live pack is v2, which does not name `feeds_listed`: a state with the
/// window open sends v2 the same bytes as a state without it, and those bytes
/// are still the Python builder's (`synthetic/request_of-v2-ordered.json`).
#[test]
fn the_v2_wire_is_byte_identical_with_the_feeds_window_open() {
    let pack = pack();
    let text = std::fs::read_to_string(fixture("synthetic/request_of-v2-ordered.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let ordered: Vec<Keys> = serde_json::from_str(&text).unwrap();
    let mut checked = 0;
    for (case, order) in cases.iter().zip(&ordered) {
        if case.get("home").is_some() {
            continue;
        }
        let expected = &case["request"];
        let closed: DecisionState = serde_json::from_value(expected["state"].clone()).unwrap();
        let mut open_state = expected["state"].clone();
        open_state["feeds_listed"] = Value::Bool(true);
        let open: DecisionState = serde_json::from_value(open_state).unwrap();
        let closed_wire =
            decidectl::wire_body(&pack.request(&closed, &[]).unwrap(), &pack.wire_order()).unwrap();
        let open_built = pack.request(&open, &[]).unwrap();
        assert!(open_built.state.get("feeds_listed").is_none());
        let open_wire = decidectl::wire_body(&open_built, &pack.wire_order()).unwrap();
        assert_eq!(open_wire, closed_wire, "v2's bytes moved with feeds_listed");
        assert_eq!(
            &serde_json::from_slice::<Value>(&open_wire).unwrap(),
            expected
        );
        assert_eq!(&keys_of(&open_wire), order.at(&["request"]));
        checked += 1;
    }
    assert_eq!(checked, 3);
}

// the v4 pack's state. A v2 or v3 request never carries the timing, channel or recent objects
// and keeps `silent_ms`; a v4 request drops `silent_ms`, sends every named object (all-null when the state lacks
// it, last, members in the table's order) and cuts vulpine's last line to its last 160 characters. The fixture is the
// Python builder's (`fixtures/vulpine_make_synthetic.py`).

fn measured() -> decidectl::StateFields {
    decidectl::RawFields {
        ended_ms_ago: Some(1_400),
        speech_ms: Some(760),
        last_said: true,
        echo_rho: Some(0.07),
        playback_share: Some(0.0),
        level_over_floor_db: Some(18.2),
        room_speech_ms: Some(3_100),
        unanswered: Some(1),
    }
    .rounded()
}

#[test]
fn the_v4_request_matches_the_python_builder_in_its_order() {
    let pack = pack_at("synthetic/pack-v4.json");
    let text = std::fs::read_to_string(fixture("synthetic/request_of-v4-state.json")).unwrap();
    let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
    let ordered: Vec<Keys> = serde_json::from_str(&text).unwrap();
    assert_eq!(cases.len(), 3);
    for (case, order) in cases.iter().zip(&ordered) {
        let expected = &case["request"];
        let state: DecisionState = serde_json::from_value(case["state_in"].clone()).unwrap();
        let built = pack.request(&state, &[]).unwrap();
        let wire = decidectl::wire_body(&built, &pack.wire_order()).unwrap();
        assert_eq!(&serde_json::from_slice::<Value>(&wire).unwrap(), expected);
        assert_eq!(&keys_of(&wire), order.at(&["request"]));
        assert!(expected["state"].get("silent_ms").is_none());
        for key in ["timing", "channel", "recent"] {
            assert!(expected["state"][key].is_object(), "{key}: {expected}");
        }
    }
    let said = cases[1]["request"]["state"]["assistant_last_said"]["text"]
        .as_str()
        .unwrap();
    assert!(
        said.chars().count() <= 160 && said.ends_with("the pasta or the tea?"),
        "{said}"
    );
}

#[test]
fn a_v2_and_a_v3_request_are_byte_identical_with_the_v4_fields_measured() {
    for file in ["synthetic/pack-v2.json", "synthetic/pack-v3.json"] {
        let pack = pack_at(file);
        let mut state = DecisionState {
            follow_up_open: true,
            assistant_last_said: Some(AssistantLastSaid {
                text: "word ".repeat(56).trim().to_string(),
                ended_ms_ago: 900,
            }),
            ..DecisionState::partial("the tea one")
        };
        let before =
            decidectl::wire_body(&pack.request(&state, &[]).unwrap(), &pack.wire_order()).unwrap();
        state = state.with_fields(measured());
        let after =
            decidectl::wire_body(&pack.request(&state, &[]).unwrap(), &pack.wire_order()).unwrap();
        assert_eq!(
            String::from_utf8(before).unwrap(),
            String::from_utf8(after.clone()).unwrap(),
            "{file}"
        );
        let body: Value = serde_json::from_slice(&after).unwrap();
        assert_eq!(body["state"]["silent_ms"], 0, "{file} keeps silent_ms");
        assert_eq!(
            body["state"]["assistant_last_said"]["text"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            279,
            "{file} keeps the 280-character line"
        );
        for key in ["timing", "channel", "recent"] {
            assert!(body["state"].get(key).is_none(), "{file} sent {key}");
        }
    }
}

#[test]
fn a_v4_request_sends_unknown_fields_as_nulls_and_measured_ones_rounded() {
    let pack = pack_at("synthetic/pack-v4.json");
    let only = ["is_command".to_string(), "complete".to_string()];
    let bare = pack.request(&DecisionState::partial("and"), &only).unwrap();
    assert_eq!(
        bare.state["timing"],
        serde_json::json!({"onset_gap_ms": null, "speech_ms": null})
    );
    assert_eq!(
        bare.state["channel"],
        serde_json::json!({"echo_rho": null, "playback_share": null, "level_db": null})
    );
    assert_eq!(
        bare.state["recent"],
        serde_json::json!({"room_speech_s": null, "unanswered": null})
    );
    let state = DecisionState::partial("and").with_fields(measured());
    let wire =
        decidectl::wire_body(&pack.request(&state, &only).unwrap(), &pack.wire_order()).unwrap();
    let text = String::from_utf8(wire).unwrap();
    assert!(
        text.contains(r#""timing":{"onset_gap_ms":650,"speech_ms":750},"channel":{"echo_rho":0.05,"playback_share":0.0,"level_db":18},"recent":{"room_speech_s":3,"unanswered":1}"#),
        "{text}"
    );
    assert!(!text.contains("silent_ms"), "{text}");
}

#[test]
fn a_pack_without_a_schema_keeps_silent_ms_and_a_bad_limit_is_refused() {
    let pack = Pack::from_json(
        r#"{"model": "local", "questions": {"is_command": {"type": "noul", "instructions": "x"}}}"#,
    )
    .unwrap();
    let built = pack
        .request(&DecisionState::partial("x").with_fields(measured()), &[])
        .unwrap();
    assert_eq!(built.state["silent_ms"], 0);
    assert!(built.state.get("timing").is_none());
    let err = Pack::from_json(
        r#"{"model": "local", "_state_limits": {"assistant_last_said.text": 0},
            "questions": {"is_command": {"type": "noul", "instructions": "x"}}}"#,
    )
    .unwrap_err();
    assert!(err.contains("_state_limits"), "{err}");
}

#[test]
fn the_last_said_tail_is_cut_at_a_word() {
    assert_eq!(decidectl::last_said_tail("one two three", 9), "two three");
    assert_eq!(decidectl::last_said_tail("one two three", 8), "three");
    assert_eq!(
        decidectl::last_said_tail("  spaced   out  ", 160),
        "spaced out"
    );
}
