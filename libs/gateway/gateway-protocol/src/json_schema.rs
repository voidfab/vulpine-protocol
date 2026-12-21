//! The language-neutral schema of each wire, emitted from the same Rust types ts-rs reads.
//!
//! Rust stays the one source of truth. ts-rs writes the TypeScript bindings; this module writes one JSON
//! Schema (draft-07) per wire, checked in under `docs/contracts/schema/` and held equal by
//! `cargo test -p vulpine-protocol schema_in_sync`. A Python, Kotlin or Go client generates its models from those
//! files, and compat checker diffs them between builds. The files are never hand-edited:
//! `VULPINE_BLESS_SCHEMA=1 cargo test -p vulpine-protocol schema_in_sync` rewrites them.
//!
//! Each document validates one frame of the wire: its root is an `anyOf` over the wire's directions, and its
//! `x-vulpine` block names each direction's root type, the version, the transport and the stability label. Object
//! keys are sorted recursively, so the bytes do not depend on which cargo features the build unified.

use schemars::gen::{SchemaGenerator, SchemaSettings};
use serde_json::{json, Map, Value};

use crate::{
    AdminRequest, AdminResponse, ClientControl, DecisionAnswer, DecisionRequest, ServerEvent,
    ADMIN_PROTOCOL_VERSION, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};

/// The folder the schema files live in, relative to the repository root.
pub const SCHEMA_DIR: &str = "docs/contracts/schema";

/// [`SCHEMA_DIR`] relative to this crate's folder: the one spelling of where the schema sits
/// beside the crate, the way [`crate::offered::WIRE_TS_PATH`] spells the TypeScript twin, so the tests climb no
/// further than the wire.
pub const SCHEMA_DIR_FROM_CRATE: &str = "../../../docs/contracts/schema";

/// The decision wire's version; `docs/contracts/decision.v1.md` is its contract.
pub const DECISION_VERSION: u32 = 1;

/// One wire: its file name under [`SCHEMA_DIR`] and the document generated for it.
#[derive(Debug, Clone, Copy)]
pub struct Wire {
    /// `frontend`, `admin` or `decision`.
    pub name: &'static str,
    /// The schema document, canonical (keys sorted).
    pub build: fn() -> Value,
}

impl Wire {
    /// `frontend.v5.schema.json`: the version is in the name, so a protocol bump writes a new file.
    pub fn file_name(&self) -> String {
        let version = match self.name {
            "frontend" => PROTOCOL_VERSION,
            "admin" => ADMIN_PROTOCOL_VERSION,
            _ => DECISION_VERSION,
        };
        format!("{}.v{version}.schema.json", self.name)
    }

    /// The document as the checked-in file's bytes: pretty-printed, one trailing newline.
    pub fn render(&self) -> String {
        let mut text = serde_json::to_string_pretty(&(self.build)()).expect("a schema serialises");
        text.push('\n');
        text
    }
}

/// Every wire that has a schema file. A wire added here gets its file from the bless run.
pub const WIRES: [Wire; 3] = [
    Wire {
        name: "frontend",
        build: frontend,
    },
    Wire {
        name: "admin",
        build: admin,
    },
    Wire {
        name: "decision",
        build: decision,
    },
];

/// The frontend protocol: JSON text frames on the gateway's WebSocket (binary frames are PCM and have no schema).
pub fn frontend() -> Value {
    let mut generator = generator();
    let to_gateway = generator.subschema_for::<ClientControl>();
    let to_client = generator.subschema_for::<ServerEvent>();
    document(
        &format!("vulpine frontend protocol {PROTOCOL_VERSION}"),
        "One JSON text frame on the gateway's frontend WebSocket: a ClientControl from a frontend, or a \
         ServerEvent from the gateway. Additive within the protocol version; the hello's `features` name the \
         optional families a peer speaks.",
        json!({
            "wire": "frontend",
            "protocol_version": PROTOCOL_VERSION,
            "min_protocol_version": MIN_PROTOCOL_VERSION,
            "stability": "public",
            "transport": "WebSocket, JSON text frames; binary frames carry PCM",
        }),
        [("client_to_gateway", to_gateway), ("gateway_to_client", to_client)],
        generator,
    )
}

/// The Admin owner socket: one JSON request line, one JSON response line.
pub fn admin() -> Value {
    let mut generator = generator();
    let request = generator.subschema_for::<AdminRequest>();
    let response = generator.subschema_for::<AdminResponse>();
    document(
        &format!("vulpine Admin protocol {ADMIN_PROTOCOL_VERSION}"),
        "One JSON line on the owner's Admin socket: an AdminRequest from the owner's tools, or the gateway's \
         AdminResponse. Owner-internal: it changes with every Admin slice and is not a public API.",
        json!({
            "wire": "admin",
            "protocol_version": ADMIN_PROTOCOL_VERSION,
            "stability": "owner",
            "transport": "Unix socket beside the gateway's state, one JSON line each way",
        }),
        [("request", request), ("response", response)],
        generator,
    )
}

/// decision.v1: one HTTP POST body in, one typed answer out (`docs/contracts/decision.v1.md`).
pub fn decision() -> Value {
    let mut generator = generator();
    let request = generator.subschema_for::<DecisionRequest>();
    let response = generator.subschema_for::<DecisionAnswer>();
    document(
        &format!("vulpine decision.v{DECISION_VERSION}"),
        "The typed-decision wire: a DecisionRequest POSTed to a decision model, and the DecisionAnswer it \
         returns. The contract is docs/contracts/decision.v1.md.",
        json!({
            "wire": "decision",
            "protocol_version": DECISION_VERSION,
            "stability": "public",
            "transport": "HTTP POST, a JSON body each way",
        }),
        [("request", request), ("response", response)],
        generator,
    )
}

/// What the schema promises and what it does not: it is this build's writer's view.
const READING: &str = "The schema validates what a writer of this build sends. A reader stays lenient where the Rust \
     types are: members it does not know are ignored (no object here forbids extra members unless its Rust type \
     denies unknown fields), and an enum whose Rust type keeps a catch-all word accepts words it does not know.";

fn generator() -> SchemaGenerator {
    SchemaSettings::draft07().into_generator()
}

fn document<const N: usize>(
    title: &str,
    description: &str,
    meta: Value,
    roots: [(&str, schemars::schema::Schema); N],
    mut generator: SchemaGenerator,
) -> Value {
    let mut frames = Map::new();
    let mut any_of = Vec::with_capacity(N);
    for (direction, schema) in roots {
        let schema = serde_json::to_value(schema).expect("a schema serialises");
        if let Some(reference) = schema.get("$ref") {
            frames.insert(direction.to_owned(), reference.clone());
        }
        any_of.push(schema);
    }
    let mut meta = meta;
    meta["frames"] = Value::Object(frames);
    meta["reading"] = json!(READING);
    meta["generated_by"] = json!(
        "VULPINE_BLESS_SCHEMA=1 cargo test -p vulpine-protocol schema_in_sync; never hand-edited"
    );
    let definitions =
        serde_json::to_value(generator.take_definitions()).expect("definitions serialise");
    canonical(json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "title": title,
        "description": description,
        "x-vulpine": meta,
        "anyOf": any_of,
        "definitions": definitions,
    }))
}

/// Object keys sorted at every depth; array order kept.
fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map.into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, canonical(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(canonical).collect()),
        other => other,
    }
}
