//! The question pack as a request builder, the same request the scorer's own
//! builder makes, so the gateway asks the model exactly what the scorer measured it on. The pack's
//! `_gates` cut an option (or a whole cascade branch) the state closes; span
//! questions (`criteria_from`) need the span cutter and are left out.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use vulpine_protocol::{DecisionQuestion, DecisionRequest};

use crate::state_fields::{StateChannel, StateRecent, StateTiming};
use crate::wire::{KeyOrder, WireOrder};

/// The pack's `state_schema`, as the gateway fills it for a live utterance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionState {
    pub utterance: String,
    #[serde(rename = "final")]
    pub final_: bool,
    pub silent_ms: u64,
    /// `idle` | `speaking`.
    pub playback: String,
    /// `none` | `approval` | `question`.
    pub pending_card: String,
    pub follow_up_open: bool,
    pub reading_open: bool,
    pub home_undo_open: bool,
    pub home_open: bool,
    pub dictation_open: bool,
    /// Vulpine read the operator a feed list within
    /// listing window (v3 gates `feeds_read` by it). Sent only while true —
    /// the schema's "absent means false", the shape every suite row has —
    /// and only to a pack whose `state_schema` names it (`PACK_SCOPED_KEYS`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub feeds_listed: bool,
    /// The home stage's state (`_stages.home.state`): one line
    /// per device in view, as the scorer's `device_line` writes it. Absent
    /// = the stage stays closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<String>>,
    /// Where the speaker is (room words), `unknown` when the station has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_room: Option<String>,
    /// What vulpine itself last said aloud — the last line the
    /// gateway handed to the TTS engine (plain words, never an id) and how
    /// long ago the speakers fell silent (0 while still audible). Lets
    /// `is_command` learn "this is my own echo" from the words. Absent when
    /// vulpine has said nothing recent (and on corpus rows that carry none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_last_said: Option<AssistantLastSaid>,
    /// The v4 state's timing, channel and recent-room
    /// objects, filled by the gateway at the ask only for a pack whose
    /// `state_schema` names them (`PACK_SCOPED_KEYS`); every member is
    /// present and `null` when unknown. A pack that names a key the state
    /// lacks is sent the all-null object.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing: Option<StateTiming>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<StateChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recent: Option<StateRecent>,
    /// `home_device`'s per-request options (id -> `<label>, <room>`), filled
    /// with `devices` by [`DecisionState::with_home`]; not part of the state.
    #[serde(skip)]
    pub device_options: BTreeMap<String, String>,
}

/// Vulpine's own last spoken line, as the decision state carries it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssistantLastSaid {
    /// The words, as handed to the TTS engine.
    pub text: String,
    /// Milliseconds since the shipped audio fell silent; 0 while audible.
    pub ended_ms_ago: u64,
}

/// One controllable subject in view, as the home stage describes it: the
/// homectl subject id, a plain label, its kind, the room in words and the
/// state it is in now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HomeDevice {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub room: String,
    pub state: String,
}

impl HomeDevice {
    /// The scorer's `device_line`: `<id>: <label>, in the <room> (<kind>, currently <state>)`.
    pub fn line(&self) -> String {
        format!(
            "{}: {}, in the {} ({}, currently {})",
            self.id, self.label, self.room, self.kind, self.state
        )
    }

    /// The scorer's `device_options` description: `<label>, <room>`.
    pub fn option(&self) -> String {
        format!("{}, {}", self.label, self.room)
    }
}

/// `home_device`'s extra option, as the scorer's `device_options` words it.
pub const HOME_DEVICE_NONE: &str = "Several fit equally, or the one named is missing";

impl DecisionState {
    /// Open the home stage: the devices in view and where the speaker is
    /// (the scorer's `state_of` for a home row — dashes to spaces, a
    /// missing room is `unknown`).
    pub fn with_home(mut self, devices: &[HomeDevice], user_room: Option<&str>) -> Self {
        self.devices = Some(devices.iter().map(HomeDevice::line).collect());
        self.user_room = Some(
            user_room
                .filter(|room| !room.trim().is_empty())
                .unwrap_or("unknown")
                .replace('-', " "),
        );
        self.device_options = devices.iter().map(|d| (d.id.clone(), d.option())).collect();
        self
    }

    /// A first partial with nothing else open: every gate closed but the
    /// routes that exist everywhere.
    pub fn partial(utterance: &str) -> Self {
        DecisionState {
            utterance: utterance.to_string(),
            final_: false,
            silent_ms: 0,
            playback: "idle".to_string(),
            pending_card: "none".to_string(),
            follow_up_open: false,
            reading_open: false,
            home_undo_open: false,
            home_open: false,
            dictation_open: false,
            feeds_listed: false,
            devices: None,
            user_room: None,
            assistant_last_said: None,
            timing: None,
            channel: None,
            recent: None,
            device_options: BTreeMap::new(),
        }
    }

    /// Carry the v4 objects (the gateway's rounded measurements).
    pub fn with_fields(mut self, fields: crate::StateFields) -> Self {
        self.timing = Some(fields.timing);
        self.channel = Some(fields.channel);
        self.recent = Some(fields.recent);
        self
    }
}

/// State keys a request carries only when its pack's
/// `state_schema` names them, so a pack that predates a key (v2, the live
/// one) is asked byte for byte as before. A v4 pack adds its objects.
const PACK_SCOPED_KEYS: &[&str] = &["feeds_listed", "timing", "channel", "recent"];

/// Keys every pack before v4 carries and a v4 schema leaves out
/// (`silent_ms`: the gateway sends 0 on every partial). Dropped only when the
/// pack has a `state_schema` that does not name them, so v2, v3 and a pack
/// without a schema are asked exactly as before.
const RETIRED_KEYS: &[&str] = &["silent_ms"];

/// The v4 objects' members, in wire order (the table's order).
const FIELD_MEMBERS: &[(&str, &[&str])] = &[
    ("timing", &["onset_gap_ms", "speech_ms"]),
    ("channel", &["echo_rho", "playback_share", "level_db"]),
    ("recent", &["room_speech_s", "unanswered"]),
];

/// `_state_limits`' key for the most characters of
/// `assistant_last_said.text` the pack is asked with (v4: 160, its tail).
const LAST_SAID_LIMIT_KEY: &str = "assistant_last_said.text";

/// The tail of `text` that fits in `max_chars`, cut at a word: the words from
/// the end while they fit, joined by one space (the gateway's
/// `assistant_last_said` rule; the scorer's `last_said_tail` in Python).
pub fn last_said_tail(text: &str, max_chars: usize) -> String {
    let mut kept: Vec<&str> = Vec::new();
    let mut chars = 0usize;
    for word in text.split_whitespace().rev() {
        let len = word.chars().count() + usize::from(!kept.is_empty());
        if chars + len > max_chars {
            break;
        }
        chars += len;
        kept.push(word);
    }
    kept.reverse();
    kept.join(" ")
}

/// Is `gate` open in the request's state? The scorer's `request_of`
/// `state.get(gate, False)`: a key the state does not carry CLOSES the gate
/// (an unknown key used to keep the option open, so a v3
/// request offered `feeds_read` everywhere), and a present value opens it
/// when Python would read it as true.
fn gate_open(state: &Value, gate: &str) -> bool {
    match state.get(gate) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(open)) => *open,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(fields)) => !fields.is_empty(),
    }
}

#[derive(Debug, Clone)]
pub struct Pack {
    model: String,
    questions: BTreeMap<String, Value>,
    gates: BTreeMap<String, BTreeMap<String, String>>,
    cascade_root: Option<String>,
    branches: BTreeMap<String, String>,
    /// `_stages`: question id -> the state keys its stage needs. A stage
    /// question is asked only when the state carries every one of them (the
    /// home stage needs `devices` and `user_room`, which a live partial does
    /// not carry yet).
    stage_keys: BTreeMap<String, Vec<String>>,
    /// `_stages`: stage name -> its question ids, in the pack's order.
    stages: BTreeMap<String, Vec<String>>,
    /// The order the scorer asks in (the pack file's).
    wire_order: WireOrder,
    /// `_ask_when_named.questions` — asked only when `only`
    /// names them (`operator_tone`, evidence only); a whole-pack request
    /// leaves them out, as the scorer's `request_of` does.
    named_only: Vec<String>,
    /// The `PACK_SCOPED_KEYS` this pack's `state_schema`
    /// names; the others are dropped from its requests' state.
    scoped_keys: Vec<String>,
    /// The `RETIRED_KEYS` this pack's schema leaves out.
    retired_keys: Vec<String>,
    /// `_state_limits."assistant_last_said.text"` (v4: 160).
    last_said_max_chars: Option<usize>,
}

/// `DecisionState`'s fields in declaration order — the scorer's `state_of`
/// order, and the pack's `state_schema` order; a pack without a schema still
/// sends the state the way the scorer builds it.
const STATE_ORDER: &[&str] = &[
    "utterance",
    "final",
    "silent_ms",
    "playback",
    "pending_card",
    "follow_up_open",
    "reading_open",
    "home_undo_open",
    "home_open",
    "dictation_open",
    "feeds_listed",
    "devices",
    "user_room",
    "assistant_last_said",
    "timing",
    "channel",
    "recent",
];

/// The request's key order from the pack file's own order —
/// the scorer's `request_of`: `{model, state, questions}`, the state in
/// `state_schema` order, the questions in the pack's order, each one as
/// `{type, instructions, criteria}` with its instructions and options (and
/// their descriptions) as the pack file writes them.
fn wire_order_of(file: &KeyOrder, device_questions: Vec<String>) -> WireOrder {
    let leaf = KeyOrder::leaf;
    let mut state = KeyOrder::default();
    let schema = file.child("state_schema");
    let names = schema
        .into_iter()
        .flat_map(KeyOrder::names)
        .chain(STATE_ORDER.iter().copied())
        .map(str::to_string)
        .collect::<Vec<_>>();
    for name in names {
        let members = FIELD_MEMBERS
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, members)| *members);
        let child = if name == "assistant_last_said" {
            KeyOrder::of([
                ("text".to_string(), leaf()),
                ("ended_ms_ago".to_string(), leaf()),
            ])
        } else if let Some(members) = members {
            KeyOrder::of(members.iter().map(|m| (m.to_string(), leaf())))
        } else {
            leaf()
        };
        state.push(name, child);
    }
    let mut questions = KeyOrder::default();
    if let Some(pack_questions) = file.child("questions") {
        for qid in pack_questions.names() {
            let q = pack_questions.child(qid).cloned().unwrap_or_default();
            questions.push(
                qid.to_string(),
                KeyOrder::of([
                    ("type".to_string(), leaf()),
                    (
                        "instructions".to_string(),
                        q.child("instructions").cloned().unwrap_or_default(),
                    ),
                    (
                        "criteria".to_string(),
                        q.child("criteria").cloned().unwrap_or_default(),
                    ),
                ]),
            );
        }
    }
    WireOrder::from_tree(
        KeyOrder::of([
            ("model".to_string(), leaf()),
            ("state".to_string(), state),
            ("questions".to_string(), questions),
        ]),
        device_questions,
    )
}

impl Pack {
    pub fn from_json(text: &str) -> Result<Pack, String> {
        let pack: Value =
            serde_json::from_str(text).map_err(|e| format!("the pack is not JSON: {e}"))?;
        let questions = pack
            .get("questions")
            .and_then(Value::as_object)
            .ok_or("the pack has no questions")?
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<BTreeMap<_, _>>();
        if questions.is_empty() {
            return Err("the pack has no questions".to_string());
        }
        let file_order: KeyOrder =
            serde_json::from_str(text).map_err(|e| format!("the pack is not JSON: {e}"))?;
        let device_questions = questions
            .iter()
            .filter(|(_, q)| {
                q.get("criteria_from")
                    .and_then(Value::as_str)
                    .is_some_and(|from| from.starts_with("state.devices"))
            })
            .map(|(qid, _)| qid.clone())
            .collect();
        let gates = match pack.get("_gates") {
            Some(v) => {
                serde_json::from_value(v.clone()).map_err(|e| format!("the pack's _gates: {e}"))?
            }
            None => BTreeMap::new(),
        };
        let cascade = pack.get("_cascade");
        let cascade_root = cascade
            .and_then(|c| c.get("root"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let branches = match cascade.and_then(|c| c.get("branches")) {
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|e| format!("the pack's _cascade.branches: {e}"))?,
            None => BTreeMap::new(),
        };
        let mut stage_keys = BTreeMap::new();
        let mut stage_ids: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if let Some(stages) = pack.get("_stages").and_then(Value::as_object) {
            for (name, stage) in stages {
                stage_ids.insert(
                    name.clone(),
                    stage
                        .get("questions")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                );
                let keys: Vec<String> = stage
                    .get("state")
                    .and_then(Value::as_array)
                    .map(|keys| {
                        keys.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                for qid in stage
                    .get("questions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if let Some(qid) = qid.as_str() {
                        stage_keys
                            .entry(qid.to_string())
                            .or_insert_with(|| keys.clone());
                    }
                }
            }
        }
        let named_only = pack
            .get("_ask_when_named")
            .and_then(|n| n.get("questions"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        let schema = pack.get("state_schema").and_then(Value::as_object);
        let scoped_keys = PACK_SCOPED_KEYS
            .iter()
            .filter(|key| schema.is_some_and(|schema| schema.contains_key(**key)))
            .map(|key| key.to_string())
            .collect();
        let retired_keys = RETIRED_KEYS
            .iter()
            .filter(|key| schema.is_some_and(|schema| !schema.contains_key(**key)))
            .map(|key| key.to_string())
            .collect();
        let last_said_max_chars = match pack.get("_state_limits").map(|l| l.get(LAST_SAID_LIMIT_KEY)) {
            None | Some(None) => None,
            Some(Some(limit)) => Some(
                limit
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("the pack's _state_limits.{LAST_SAID_LIMIT_KEY} is not a positive integer"))?,
            ),
        };
        Ok(Pack {
            model: pack
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("local")
                .to_string(),
            questions,
            gates,
            cascade_root,
            branches,
            stage_keys,
            stages: stage_ids,
            wire_order: wire_order_of(&file_order, device_questions),
            named_only,
            scoped_keys,
            retired_keys,
            last_said_max_chars,
        })
    }

    /// The order this pack's requests go on the wire in — the
    /// order the scorer asked every receipt's questions in. Give it to the
    /// client (`DecideConfig::wire_order`) that asks this pack's questions.
    pub fn wire_order(&self) -> WireOrder {
        self.wire_order.clone()
    }

    /// Whether this pack's `state_schema` names any of the v4
    /// objects (`timing`, `channel`, `recent`), so the gateway measures them
    /// for its asks. False for v2 and v3: nothing is measured or sent.
    pub fn names_state_fields(&self) -> bool {
        self.scoped_keys
            .iter()
            .any(|key| FIELD_MEMBERS.iter().any(|(field, _)| field == key))
    }

    /// A stage's question ids (`_stages.<name>.questions`); empty for a stage
    /// the pack does not have.
    pub fn stage_questions(&self, stage: &str) -> Vec<String> {
        self.stages.get(stage).cloned().unwrap_or_default()
    }

    /// The wire request for `state`. `only` (when not empty) keeps just those
    /// questions — the shadow asks the two nouls on a partial; an id the pack
    /// does not have is refused, so a config typo is loud.
    pub fn request(
        &self,
        state: &DecisionState,
        only: &[String],
    ) -> Result<DecisionRequest, String> {
        if let Some(missing) = only.iter().find(|q| !self.questions.contains_key(*q)) {
            return Err(format!("the pack has no question {missing:?}"));
        }
        let mut state_value = serde_json::to_value(state).map_err(|e| e.to_string())?;
        if let Value::Object(fields) = &mut state_value {
            for key in PACK_SCOPED_KEYS {
                if !self.scoped_keys.iter().any(|named| named == key) {
                    fields.remove(*key);
                }
            }
            for key in &self.retired_keys {
                fields.remove(key);
            }
            // a named v4 object the state lacks goes as all-null
            // members ("unknown"), never absent.
            for (key, members) in FIELD_MEMBERS {
                if self.scoped_keys.iter().any(|named| named == key) && !fields.contains_key(*key) {
                    let nulls = members
                        .iter()
                        .map(|m| (m.to_string(), Value::Null))
                        .collect();
                    fields.insert(key.to_string(), Value::Object(nulls));
                }
            }
            if let (Some(max), Some(Value::String(text))) = (
                self.last_said_max_chars,
                fields
                    .get_mut("assistant_last_said")
                    .and_then(|said| said.get_mut("text")),
            ) {
                *text = last_said_tail(text, max);
            }
        }
        let root_gates = self
            .cascade_root
            .as_ref()
            .and_then(|root| self.gates.get(root));
        let closed_branches: Vec<&String> = self
            .branches
            .iter()
            .filter(|(family, _)| {
                root_gates
                    .and_then(|g| g.get(*family))
                    .is_some_and(|gate| !gate_open(&state_value, gate))
            })
            .map(|(_, branch)| branch)
            .collect();
        let stage_open = |qid: &String| {
            self.stage_keys
                .get(qid)
                .is_none_or(|keys| keys.iter().all(|key| state_value.get(key).is_some()))
        };
        let mut questions = BTreeMap::new();
        for (qid, q) in &self.questions {
            // A `criteria_from` question needs the span cutter — except the
            // home stage's `state.devices` one, whose options are this
            // request's devices plus none (the scorer's `device_options`).
            let from_devices = q
                .get("criteria_from")
                .and_then(Value::as_str)
                .is_some_and(|from| from.starts_with("state.devices"));
            if (q.get("criteria_from").is_some() && !from_devices)
                || closed_branches.contains(&qid)
                || !stage_open(qid)
            {
                continue;
            }
            if !only.is_empty() && !only.contains(qid) {
                continue;
            }
            if only.is_empty() && self.named_only.contains(qid) {
                continue;
            }
            let mut body = Map::new();
            body.insert(
                "type".to_string(),
                q.get("type").cloned().unwrap_or(Value::Null),
            );
            body.insert(
                "instructions".to_string(),
                q.get("instructions").cloned().unwrap_or(Value::Null),
            );
            let mut criteria = if from_devices {
                let mut options: Map<String, Value> = state
                    .device_options
                    .iter()
                    .map(|(id, text)| (id.clone(), Value::String(text.clone())))
                    .collect();
                options.insert(
                    "none".to_string(),
                    Value::String(HOME_DEVICE_NONE.to_string()),
                );
                Some(Value::Object(options))
            } else {
                q.get("criteria").cloned()
            };
            if let (Some(gates), Some(Value::Object(options))) = (self.gates.get(qid), &criteria) {
                let kept: Map<String, Value> = options
                    .iter()
                    .filter(|(option, _)| {
                        gates
                            .get(*option)
                            .is_none_or(|gate| gate_open(&state_value, gate))
                    })
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                criteria = Some(Value::Object(kept));
            }
            if let Some(criteria) = criteria {
                body.insert("criteria".to_string(), criteria);
            }
            let question: DecisionQuestion = serde_json::from_value(Value::Object(body))
                .map_err(|e| format!("pack question {qid}: {e}"))?;
            questions.insert(qid.clone(), question);
        }
        Ok(DecisionRequest {
            model: self.model.clone(),
            state: state_value,
            questions,
        })
    }
}
