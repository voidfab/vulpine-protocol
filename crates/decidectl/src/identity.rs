//! Which model actually answered. A decision server may say
//! what it serves — the model, its revision, the quantisation, the adapter
//! (a LoRA), the tokenizer, the prompt template, the context policy and the
//! ABI — on its `/ready` body or on `/v1/models`. decidectl reads it once at
//! start with `/ready`, and the gateway's `decision_shadow` rows carry it, so
//! a weekly scorecard can never pool rows across a LoRA roll. A server that
//! says nothing gives `null`: the shape never changes, only what is known.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use vulpine_protocol::DecisionAnswer;

use crate::http::{self, Endpoint};

/// State key for the assistant's last spoken line (`[decision_shadow] state_assistant_last_said`).
pub const STATE_KEY_ASSISTANT_LAST_SAID: &str = "assistant_last_said";

/// One model's `/ready` read at start.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReadyReport {
    pub entry: String,
    pub ready: bool,
    /// The HTTP status, when the server answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Why there was no answer (connect / read failure, or the timeout).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What the server says it serves — from its `/ready` body,
    /// else its `/v1/models` entry for this model; `null` when it says
    /// nothing (or is not ready).
    pub identity: Option<ModelIdentity>,
    /// The engine and state mode the `/ready` body says it
    /// serves (systemone-ane); absent when it says neither.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub served: Option<ServedEngine>,
    /// State keys the served build's manifest / `/ready` metadata declares it was trained on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trained_state_keys: Vec<String>,
}

impl ReadyReport {
    pub fn trained_with_state_key(&self, key: &str) -> bool {
        self.trained_state_keys.iter().any(|k| k == key)
    }
}

/// Bounded state-key list from `/ready` metadata (`trained_state_keys` / `state_keys` at top level, under `manifest`, or under `identity`).
pub fn trained_state_keys_from_ready(body: &Value) -> Vec<String> {
    const MAX_KEYS: usize = 32;
    const MAX_KEY_BYTES: usize = 64;
    fn pick(obj: &Value) -> Option<&[Value]> {
        obj.get("trained_state_keys")
            .or_else(|| obj.get("state_keys"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
    }
    let Some(items) = pick(body)
        .or_else(|| body.get("manifest").and_then(pick))
        .or_else(|| body.get("identity").and_then(pick))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(key) = item.as_str() else {
            continue;
        };
        if key.is_empty()
            || key.len() > MAX_KEY_BYTES
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        {
            continue;
        }
        if !out.iter().any(|seen: &String| seen == key) {
            out.push(key.to_string());
            if out.len() >= MAX_KEYS {
                break;
            }
        }
    }
    out
}

/// A ready server's identity — its `/ready` body's, else one
/// `GET /v1/models` (under the same timeout; any failure is just `None`).
pub(crate) async fn ready_identity(
    ready_body: &[u8],
    models: &Endpoint,
    model: &str,
    timeout: Duration,
) -> Option<ModelIdentity> {
    if let Some(identity) = serde_json::from_slice::<Value>(ready_body)
        .ok()
        .and_then(|body| ModelIdentity::from_object(&body))
    {
        return Some(identity);
    }
    let reply = tokio::time::timeout(timeout, http::get(models, 256 * 1024))
        .await
        .ok()?
        .ok()?;
    if reply.status != 200 {
        return None;
    }
    let body: Value = serde_json::from_slice(&reply.body).ok()?;
    ModelIdentity::from_models(&body, model)
}

/// Model names that say which role answered, never which weights: a reply
/// naming one cannot be keyed in a scorecard (the served-identity rule).
const MODEL_ALIASES: &[&str] = &["local", "default", "auto", "latest"];

/// Whether `model` is empty or a role alias (`local`, `default`, `auto`, `*-latest`, `*:latest`).
pub fn is_model_alias(model: &str) -> bool {
    let name = model.trim().to_ascii_lowercase();
    name.is_empty()
        || MODEL_ALIASES.contains(&name.as_str())
        || name.ends_with("-latest")
        || name.ends_with(":latest")
}

/// Result of checking one decide reply's `model` field against the expected served identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AnswerIdentity {
    Matched { model: String },
    Mismatch { expected: String, actual: String },
    Alias { model: String },
    Unverified { model: String },
}

impl AnswerIdentity {
    pub fn is_matched(&self) -> bool {
        matches!(self, Self::Matched { .. })
    }

    pub fn is_mismatch(&self) -> bool {
        matches!(self, Self::Mismatch { .. })
    }

    pub fn served_model(&self) -> Option<&str> {
        match self {
            Self::Matched { model }
            | Self::Mismatch { actual: model, .. }
            | Self::Unverified { model } => Some(model.as_str()),
            Self::Alias { .. } => None,
        }
    }
}

/// Check a reply's `model` string against an expected served model name.
pub fn check_answer_model(actual: &str, expected: Option<&str>) -> AnswerIdentity {
    if is_model_alias(actual) {
        return AnswerIdentity::Alias {
            model: actual.to_string(),
        };
    }
    if let Some(expected) = expected.filter(|s| !is_model_alias(s)) {
        if actual == expected {
            AnswerIdentity::Matched {
                model: actual.to_string(),
            }
        } else {
            AnswerIdentity::Mismatch {
                expected: expected.to_string(),
                actual: actual.to_string(),
            }
        }
    } else {
        AnswerIdentity::Unverified {
            model: actual.to_string(),
        }
    }
}

/// Check a `DecisionAnswer`'s `model` against a `/ready` `ModelIdentity`.
pub fn check_answer_identity(
    answer: &DecisionAnswer,
    expected: Option<&ModelIdentity>,
) -> AnswerIdentity {
    check_answer_model(&answer.model, expected.and_then(|id| id.model.as_deref()))
}

pub(crate) fn verify_answer_model(
    actual: &str,
    expected: Option<&str>,
) -> Result<(), (String, String)> {
    let Some(exp) = expected.filter(|s| !is_model_alias(s)) else {
        return Ok(());
    };
    match check_answer_model(actual, Some(exp)) {
        AnswerIdentity::Matched { .. } | AnswerIdentity::Unverified { .. } => Ok(()),
        AnswerIdentity::Mismatch { expected, actual } => Err((expected, actual)),
        AnswerIdentity::Alias { model } => Err((exp.to_string(), model)),
    }
}

pub(crate) fn resolve_asked_model(
    pinned: bool,
    entry_model: &str,
    ready_model: Option<&str>,
    request_model: &str,
) -> String {
    if pinned {
        return entry_model.to_string();
    }
    if let Some(served) = ready_model.filter(|s| !s.trim().is_empty()) {
        return served.to_string();
    }
    if !entry_model.is_empty() {
        return entry_model.to_string();
    }
    request_model.to_string()
}

/// What a decision server says it serves. Every field is present on the
/// wire (`null` when the server did not say).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelIdentity {
    pub model: Option<String>,
    pub revision: Option<String>,
    pub quant: Option<String>,
    pub adapter: Option<String>,
    pub tokenizer: Option<String>,
    pub template: Option<String>,
    pub context_policy: Option<String>,
    pub abi: Option<String>,
}

const FIELDS: [&str; 8] = [
    "model",
    "revision",
    "quant",
    "adapter",
    "tokenizer",
    "template",
    "context_policy",
    "abi",
];

/// A field's text: a string as it is, a number or a bool written out; an
/// object, an array, an empty string or null is not an identity field.
fn text_of(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

impl ModelIdentity {
    /// The identity in one JSON object: its `identity` object when it has
    /// one, else the identity fields at its top level. `None` when it names
    /// none of them.
    pub fn from_object(value: &Value) -> Option<Self> {
        let source = value
            .get("identity")
            .filter(|v| v.is_object())
            .unwrap_or(value);
        let mut identity = ModelIdentity::default();
        for field in FIELDS {
            let text = text_of(source.get(field));
            match field {
                "model" => identity.model = text,
                "revision" => identity.revision = text,
                "quant" => identity.quant = text,
                "adapter" => identity.adapter = text,
                "tokenizer" => identity.tokenizer = text,
                "template" => identity.template = text,
                "context_policy" => identity.context_policy = text,
                _ => identity.abi = text,
            }
        }
        (identity != ModelIdentity::default()).then_some(identity)
    }

    /// The identity of `model` in a `/v1/models` body: OpenAI's
    /// `{"data": [{"id", …}]}` or kev.serve's `{"models": [{"name", …}]}`.
    /// The entry named `model`, else the only entry, else —
    /// when every entry serves the same run (kev.serve lists one run under
    /// two aliases) — the first. Its name is the model when it says no other.
    pub fn from_models(body: &Value, model: &str) -> Option<Self> {
        let (list, key) = match (body.get("data"), body.get("models")) {
            (Some(Value::Array(data)), _) if !data.is_empty() => (data, "id"),
            (_, Some(Value::Array(models))) => (models, "name"),
            _ => return None,
        };
        let picked = list
            .iter()
            .find(|m| m.get(key).and_then(Value::as_str) == Some(model))
            .or_else(|| (list.len() == 1).then(|| &list[0]))
            .or_else(|| one_run(list))?;
        let mut identity = ModelIdentity::from_object(picked).unwrap_or_default();
        if identity.model.is_none() {
            identity.model = text_of(picked.get(key));
        }
        identity.fill_from_kev(picked);
        (identity != ModelIdentity::default()).then_some(identity)
    }

    /// kev.serve's typed fields, where the entry names no identity field of
    /// its own: `release_date` is the revision, `backend` and `dtype`
    /// together the quant ("mlx/bfloat16"; either alone when only one is
    /// sent, as the scorer reads it), the
    /// last segment of `run` (the adapter's run directory; never the host's
    /// home path) the adapter, and `base` — the model the LoRA sits on, whose
    /// tokenizer it uses — the tokenizer. Its free-text `description` is not
    /// parsed.
    fn fill_from_kev(&mut self, entry: &Value) {
        if self.revision.is_none() {
            self.revision = text_of(entry.get("release_date"));
        }
        if self.quant.is_none() {
            self.quant = match (text_of(entry.get("backend")), text_of(entry.get("dtype"))) {
                (Some(backend), Some(dtype)) => Some(format!("{backend}/{dtype}")),
                (backend, dtype) => backend.or(dtype),
            };
        }
        if self.adapter.is_none() {
            self.adapter = text_of(entry.get("run")).and_then(|run| {
                run.trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            });
        }
        if self.tokenizer.is_none() {
            self.tokenizer = text_of(entry.get("base"));
        }
    }
}

/// Steer metadata from systemone-ane's `/ready` (`"off"` or active object).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ServedSteer {
    Off(String),
    Active {
        layer: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_package: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        norm: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sha256: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens: Option<String>,
    },
}

impl ServedSteer {
    fn from_value(v: &Value) -> Option<Self> {
        if let Some(s) = v.as_str() {
            return (s == "off").then(|| Self::Off("off".to_string()));
        }
        let obj = v.as_object()?;
        let layer = u32::try_from(obj.get("layer")?.as_u64()?).ok()?;
        let after_package = obj
            .get("after_package")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok());
        let norm = obj
            .get("norm")
            .and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n >= 0.0);
        let sha256 = obj
            .get("sha256")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_string);
        let tokens = obj
            .get("tokens")
            .and_then(Value::as_str)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 32
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            })
            .map(str::to_string);
        Some(Self::Active {
            layer,
            after_package,
            norm,
            sha256,
            tokens,
        })
    }
}

/// Where a server's ops run and the prefill mode it serves, as
/// systemone-ane's `/ready` says it at the top level beside `identity`:
/// `engine` (`ane`, `gpu`, `cpu`, `mixed` or `unreported`; any other word
/// reads `other`), `units`, `device_share` (`ane` / `gpu` / `cpu` in 0..=1;
/// anything else is dropped), `state_boundary`, `state_t`, `phys_footprint_mb`,
/// plus served-path improvement flags `steer`, `specialize`, and `tail_chunk`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ServedEngine {
    pub engine: Option<String>,
    pub units: Option<String>,
    pub device_share: std::collections::BTreeMap<String, f64>,
    pub state_boundary: Option<bool>,
    pub state_t: Option<u32>,
    /// The helper's own phys_footprint in MB, read when `/ready` was asked (finite, under 1,000,000; else dropped).
    pub phys_footprint_mb: Option<f64>,
    /// Process resident set size in MB reported by `/health` or `/ready` (finite, under 1,000,000; else dropped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rss_mb: Option<f64>,
    /// Row-cache hit rate in `[0.0, 1.0]` reported by `/health` or `/ready` (finite; else dropped).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_cache_hit_rate: Option<f64>,
    /// Prefix-cache chunks saved counter reported by `/health` or `/ready` (non-negative integer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix_cache_chunks_saved: Option<u64>,
    /// Steer sidecar report (`"off"` or active object) from `/ready`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steer: Option<ServedSteer>,
    /// CoreML specialization strategy (`"fast"` or `"default"`) from `/ready`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub specialize: Option<String>,
    /// Whether the T=64 tail-chunk path is enabled from `/ready`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_chunk: Option<bool>,
}

const ENGINES: [&str; 5] = ["ane", "gpu", "cpu", "mixed", "unreported"];
const UNITS: [&str; 5] = ["cpu_and_ne", "cpu_only", "cpu_and_gpu", "all", "none"];
const DEVICES: [&str; 3] = ["ane", "gpu", "cpu"];
const SPECIALIZES: [&str; 2] = ["fast", "default"];

impl ServedEngine {
    /// `"; footprint N MB"` when the helper reported one, else empty (the Admin health line's tail).
    pub fn footprint_note(&self) -> String {
        self.phys_footprint_mb
            .map_or(String::new(), |mb| format!("; footprint {mb:.0} MB"))
    }

    /// Bounded telemetry tail for Admin health rows (preserves `footprint_note` when only `phys_footprint_mb` is set).
    pub fn telemetry_note(&self) -> String {
        let mut out = self.footprint_note();
        if let Some(rss) = self
            .rss_mb
            .filter(|v| v.is_finite() && (0.0..1_000_000.0).contains(v))
        {
            out.push_str(&format!("; rss {rss:.0} MB"));
        }
        if let Some(rate) = self
            .row_cache_hit_rate
            .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
        {
            out.push_str(&format!("; row_cache {rate:.3}"));
        }
        if let Some(saved) = self.prefix_cache_chunks_saved {
            out.push_str(&format!("; prefix_saved {saved}"));
        }
        out
    }

    pub fn from_ready(body: &Value) -> Option<Self> {
        let engine = body.get("engine").and_then(Value::as_str).map(|word| {
            if ENGINES.contains(&word) {
                word.to_string()
            } else {
                "other".to_string()
            }
        });
        let state_boundary = body.get("state_boundary").and_then(Value::as_bool);
        let steer = body.get("steer").and_then(ServedSteer::from_value);
        let specialize = body
            .get("specialize")
            .and_then(Value::as_str)
            .filter(|word| SPECIALIZES.contains(word))
            .map(str::to_string);
        let tail_chunk = body.get("tail_chunk").and_then(Value::as_bool);
        let phys_footprint_mb = body
            .get("phys_footprint_mb")
            .and_then(Value::as_f64)
            .filter(|mb| mb.is_finite() && (0.0..1_000_000.0).contains(mb));
        let rss_mb = body
            .get("rss_mb")
            .and_then(Value::as_f64)
            .filter(|mb| mb.is_finite() && (0.0..1_000_000.0).contains(mb));
        let row_cache_hit_rate = body
            .get("row_cache_hit_rate")
            .or_else(|| body.get("cache").and_then(|c| c.get("row_cache_hit_rate")))
            .and_then(Value::as_f64)
            .filter(|r| r.is_finite() && (0.0..=1.0).contains(r));
        let prefix_cache_chunks_saved = body
            .get("prefix_cache_chunks_saved")
            .or_else(|| body.get("prefix_chunks_saved"))
            .or_else(|| {
                body.get("cache").and_then(|c| {
                    c.get("prefix_cache_chunks_saved")
                        .or_else(|| c.get("prefix_chunks_saved"))
                })
            })
            .and_then(Value::as_u64);
        if engine.is_none()
            && state_boundary.is_none()
            && steer.is_none()
            && specialize.is_none()
            && tail_chunk.is_none()
            && phys_footprint_mb.is_none()
            && rss_mb.is_none()
            && row_cache_hit_rate.is_none()
            && prefix_cache_chunks_saved.is_none()
        {
            return None;
        }
        let units = body
            .get("units")
            .and_then(Value::as_str)
            .filter(|word| UNITS.contains(word))
            .map(str::to_string);
        let device_share = DEVICES
            .iter()
            .filter_map(|device| {
                let share = body.get("device_share")?.get(device)?.as_f64()?;
                (share.is_finite() && (0.0..=1.0).contains(&share))
                    .then(|| (device.to_string(), share))
            })
            .collect();
        let state_t = body
            .get("state_t")
            .and_then(Value::as_u64)
            .and_then(|t| u32::try_from(t).ok());
        Some(ServedEngine {
            engine,
            units,
            device_share,
            state_boundary,
            state_t,
            phys_footprint_mb,
            rss_mb,
            row_cache_hit_rate,
            prefix_cache_chunks_saved,
            steer,
            specialize,
            tail_chunk,
        })
    }
}

/// The first entry, when every entry names the same non-empty `run`.
fn one_run(list: &[Value]) -> Option<&Value> {
    let first = list.first()?;
    let run = text_of(first.get("run"))?;
    let trimmed = run.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    list.iter()
        .all(|m| {
            text_of(m.get("run"))
                .as_deref()
                .map(|r| r.trim_end_matches('/'))
                == Some(trimmed)
        })
        .then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_identity_object_or_top_level_fields_are_read_and_nothing_is_none() {
        let nested =
            json!({"ready": true, "identity": {"model": "r12s0", "adapter": "lora-r16", "abi": 2}});
        let got = ModelIdentity::from_object(&nested).unwrap();
        assert_eq!(got.model.as_deref(), Some("r12s0"));
        assert_eq!(got.adapter.as_deref(), Some("lora-r16"));
        assert_eq!(got.abi.as_deref(), Some("2"));
        assert_eq!(got.quant, None);
        let flat = json!({"ready": true, "quant": "bf16", "revision": "abc"});
        assert_eq!(
            ModelIdentity::from_object(&flat).unwrap().quant.as_deref(),
            Some("bf16")
        );
        assert_eq!(ModelIdentity::from_object(&json!({"ready": true})), None);
        assert_eq!(ModelIdentity::from_object(&json!({"model": ""})), None);
    }

    #[test]
    fn models_picks_the_named_entry_or_the_only_one() {
        let two = json!({"data": [{"id": "a"}, {"id": "jev-lora-r4", "quant": "4bit"}]});
        let got = ModelIdentity::from_models(&two, "jev-lora-r4").unwrap();
        assert_eq!(got.model.as_deref(), Some("jev-lora-r4"));
        assert_eq!(got.quant.as_deref(), Some("4bit"));
        assert_eq!(ModelIdentity::from_models(&two, "other"), None);
        let one = json!({"data": [{"id": "head_r9"}]});
        assert_eq!(
            ModelIdentity::from_models(&one, "test")
                .unwrap()
                .model
                .as_deref(),
            Some("head_r9")
        );
        assert_eq!(
            ModelIdentity::from_models(&json!({"answers": {}}), "x"),
            None
        );
    }

    /// A kev.serve `/v1/models` body, recorded once from a running server (its
    /// counters rounded, its run folders cut): two aliases of one served run,
    /// neither named as the config asks.
    fn kev_serve_body() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/kev-serve-v1-models.json")).unwrap()
    }

    #[test]
    fn kev_serves_models_by_name_and_its_typed_fields_fill_the_identity() {
        let body = kev_serve_body();
        let got = ModelIdentity::from_models(&body, "kev-latest").unwrap();
        assert_eq!(got.model.as_deref(), Some("kev-latest"));
        assert_eq!(got.revision.as_deref(), Some("2026-10-02"));
        assert_eq!(got.quant.as_deref(), Some("mlx/bfloat16"));
        assert_eq!(
            got.adapter.as_deref(),
            Some("jev-lora-aa8df969-20261002"),
            "the run's last path segment, never the host's home path"
        );
        assert_eq!(got.tokenizer.as_deref(), Some("Qwen/Qwen3.5-0.8B-Base"));
        assert_eq!(got.template, None);
        assert_eq!(got.context_policy, None);
        assert_eq!(got.abi, None);
        assert_eq!(
            ModelIdentity::from_models(&body, "jev-latest")
                .unwrap()
                .model
                .as_deref(),
            Some("jev-latest")
        );
    }

    #[test]
    fn an_unnamed_model_takes_the_served_run_when_every_entry_is_the_same_run() {
        // The config asks for a model kev.serve does not list; both of
        // its entries alias one run, so that run is what answers.
        let got =
            ModelIdentity::from_models(&kev_serve_body(), "jev-lora-r6-3799812e-20260926").unwrap();
        assert_eq!(got.model.as_deref(), Some("kev-latest"));
        assert_eq!(got.adapter.as_deref(), Some("jev-lora-aa8df969-20261002"));
        // Two different runs and no name match: nothing is claimed.
        let two_runs = json!({"models": [
            {"name": "a", "run": "/x/run-a"},
            {"name": "b", "run": "/x/run-b"}
        ]});
        assert_eq!(ModelIdentity::from_models(&two_runs, "c"), None);
        assert_eq!(
            ModelIdentity::from_models(&json!({"models": [{"name": "kev-latest"}]}), "kev-latest")
                .unwrap()
                .model
                .as_deref(),
            Some("kev-latest")
        );
    }

    /// kev.serve's `backend` and `dtype` together are the
    /// quant ("mlx/bfloat16"), as the scorecard's `identity_from_models`
    /// reads them; either alone when only one is sent; a `quant` of the
    /// entry's own still wins.
    #[test]
    fn kev_backend_and_dtype_together_are_the_quant() {
        let quant = |entry: Value| {
            ModelIdentity::from_models(&json!({ "models": [entry] }), "kev-latest")
                .and_then(|identity| identity.quant)
        };
        assert_eq!(
            quant(json!({"name": "kev-latest", "backend": "mlx", "dtype": "bfloat16"})).as_deref(),
            Some("mlx/bfloat16")
        );
        assert_eq!(
            quant(json!({"name": "kev-latest", "dtype": "bfloat16"})).as_deref(),
            Some("bfloat16"),
            "dtype alone: the quant it always was"
        );
        assert_eq!(
            quant(json!({"name": "kev-latest", "backend": "mlx"})).as_deref(),
            Some("mlx")
        );
        assert_eq!(
            quant(json!({"name": "kev-latest", "backend": "", "dtype": "bfloat16"})).as_deref(),
            Some("bfloat16"),
            "an empty backend is not said"
        );
        assert_eq!(
            quant(json!({"name": "kev-latest"})),
            None,
            "neither: unchanged"
        );
        assert_eq!(
            quant(json!({"name": "kev-latest", "quant": "4bit", "backend": "mlx", "dtype": "bfloat16"}))
                .as_deref(),
            Some("4bit"),
            "the entry's own quant wins"
        );
    }

    #[test]
    fn every_field_is_on_the_wire_null_when_unknown() {
        let text = serde_json::to_value(ModelIdentity {
            model: Some("m".to_string()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            text,
            json!({"model": "m", "revision": null, "quant": null, "adapter": null,
                   "tokenizer": null, "template": null, "context_policy": null, "abi": null})
        );
    }

    #[test]
    fn from_models_falls_through_empty_data_and_rejects_degenerate_or_malformed_models() {
        let mixed = json!({
            "data": [],
            "models": [{"name": "kev-latest", "run": "/runs/jev-lora-aa8df969-20261002", "backend": "mlx", "dtype": "bfloat16"}]
        });
        let got = ModelIdentity::from_models(&mixed, "kev-latest").unwrap();
        assert_eq!(got.model.as_deref(), Some("kev-latest"));
        assert_eq!(got.adapter.as_deref(), Some("jev-lora-aa8df969-20261002"));
        assert_eq!(got.quant.as_deref(), Some("mlx/bfloat16"));

        let trailing_slash = json!({"models": [
            {"name": "kev-latest", "run": "/runs/run-1"},
            {"name": "jev-latest", "run": "/runs/run-1/"}
        ]});
        let shared = ModelIdentity::from_models(&trailing_slash, "older-name").unwrap();
        assert_eq!(shared.model.as_deref(), Some("kev-latest"));
        assert_eq!(shared.adapter.as_deref(), Some("run-1"));

        let slash_only_run = json!({"models": [
            {"name": "a", "run": "/"},
            {"name": "b", "run": "/"}
        ]});
        assert_eq!(ModelIdentity::from_models(&slash_only_run, "other"), None);

        for malformed in [
            json!({"models": []}),
            json!({"models": [null]}),
            json!({"models": [{"name": "   "}]}),
            json!({"models": "kev-latest"}),
        ] {
            assert_eq!(ModelIdentity::from_models(&malformed, "kev-latest"), None);
        }
    }

    #[test]
    fn check_answer_identity_verifies_served_model_against_expected() {
        let answer = |model: &str| DecisionAnswer {
            model: model.to_string(),
            answers: Default::default(),
            usage: None,
        };
        let expected = ModelIdentity {
            model: Some("r19c-s2-ane-m".to_string()),
            ..Default::default()
        };
        let matched = check_answer_identity(&answer("r19c-s2-ane-m"), Some(&expected));
        assert!(matched.is_matched());
        assert_eq!(matched.served_model(), Some("r19c-s2-ane-m"));
        let mismatch = check_answer_identity(&answer("r13b-ane-l"), Some(&expected));
        assert!(mismatch.is_mismatch());
        assert_eq!(
            mismatch,
            AnswerIdentity::Mismatch {
                expected: "r19c-s2-ane-m".to_string(),
                actual: "r13b-ane-l".to_string(),
            }
        );
        let alias = check_answer_identity(&answer("kev-latest"), Some(&expected));
        assert_eq!(
            alias,
            AnswerIdentity::Alias {
                model: "kev-latest".to_string(),
            }
        );
        assert_eq!(alias.served_model(), None);
        assert_eq!(
            check_answer_identity(&answer("r19c-s2-ane-m"), None),
            AnswerIdentity::Unverified {
                model: "r19c-s2-ane-m".to_string(),
            }
        );
    }

    #[test]
    fn trained_state_keys_reads_manifest_and_drops_malformed_keys() {
        assert!(trained_state_keys_from_ready(&json!({"ready": true})).is_empty());
        assert_eq!(
            trained_state_keys_from_ready(&json!({
                "ready": true,
                "state_keys": ["utterance", "assistant_last_said", "utterance", "", "bad key", 42]
            })),
            vec!["utterance", "assistant_last_said"]
        );
        assert_eq!(
            trained_state_keys_from_ready(&json!({
                "ready": true,
                "manifest": {"trained_state_keys": ["assistant_last_said", "timing"]}
            })),
            vec!["assistant_last_said", "timing"]
        );
        assert_eq!(
            trained_state_keys_from_ready(&json!({
                "ready": true,
                "identity": {"model": "r22", "state_keys": ["assistant_last_said"]}
            })),
            vec!["assistant_last_said"]
        );
    }

    #[test]
    fn served_engine_keeps_steer_specialize_and_tail_chunk_and_drops_malformed() {
        let body = json!({
            "ready": true,
            "engine": "ane",
            "units": "cpu_and_ne",
            "state_boundary": true,
            "state_t": 64,
            "steer": {"layer": 16, "after_package": 3, "norm": 1.25, "sha256": "deadbeef", "tokens": "branch"},
            "specialize": "fast",
            "tail_chunk": true
        });
        let got = ServedEngine::from_ready(&body).unwrap();
        assert_eq!(got.specialize.as_deref(), Some("fast"));
        assert_eq!(got.tail_chunk, Some(true));
        assert_eq!(
            got.steer,
            Some(ServedSteer::Active {
                layer: 16,
                after_package: Some(3),
                norm: Some(1.25),
                sha256: Some("deadbeef".to_string()),
                tokens: Some("branch".to_string()),
            })
        );
        let wire = serde_json::to_value(&got).unwrap();
        assert_eq!(wire["specialize"], "fast");
        assert_eq!(wire["tail_chunk"], true);
        assert_eq!(wire["steer"]["layer"], 16);

        let off = ServedEngine::from_ready(&json!({
            "engine": "ane",
            "steer": "off",
            "specialize": "default",
            "tail_chunk": false
        }))
        .unwrap();
        assert_eq!(off.steer, Some(ServedSteer::Off("off".to_string())));
        assert_eq!(off.specialize.as_deref(), Some("default"));
        assert_eq!(off.tail_chunk, Some(false));

        let bad = ServedEngine::from_ready(&json!({
            "engine": "ane",
            "steer": "arbitrary",
            "specialize": "turbo",
            "tail_chunk": "yes"
        }))
        .unwrap();
        assert_eq!(bad.steer, None);
        assert_eq!(bad.specialize, None);
        assert_eq!(bad.tail_chunk, None);
    }

    #[test]
    fn served_engine_parses_sidecar_memory_and_cache_telemetry_with_backward_compat() {
        let ready = json!({
            "ready": true,
            "engine": "ane",
            "state_boundary": true,
            "phys_footprint_mb": 512.5,
            "rss_mb": 640.25,
            "row_cache_hit_rate": 0.875,
            "prefix_cache_chunks_saved": 42,
            "unknown_future_field": {"nested": [1, 2, 3]}
        });
        let got = ServedEngine::from_ready(&ready).unwrap();
        assert_eq!(got.phys_footprint_mb, Some(512.5));
        assert_eq!(got.rss_mb, Some(640.25));
        assert_eq!(got.row_cache_hit_rate, Some(0.875));
        assert_eq!(got.prefix_cache_chunks_saved, Some(42));
        assert_eq!(
            got.telemetry_note(),
            "; footprint 512 MB; rss 640 MB; row_cache 0.875; prefix_saved 42"
        );

        let health_nested = json!({
            "status": "ok",
            "ready": true,
            "rss_mb": 310.0,
            "phys_footprint_mb": 280.0,
            "cache": {
                "prefix_chunks_saved": 19,
                "row_cache_hit_rate": 0.5
            }
        });
        let from_health = ServedEngine::from_ready(&health_nested).unwrap();
        assert_eq!(from_health.rss_mb, Some(310.0));
        assert_eq!(from_health.phys_footprint_mb, Some(280.0));
        assert_eq!(from_health.row_cache_hit_rate, Some(0.5));
        assert_eq!(from_health.prefix_cache_chunks_saved, Some(19));

        let legacy = json!({"ready": true, "engine": "ane", "state_boundary": true});
        let old = ServedEngine::from_ready(&legacy).unwrap();
        assert_eq!(old.rss_mb, None);
        assert_eq!(old.phys_footprint_mb, None);
        assert_eq!(old.row_cache_hit_rate, None);
        assert_eq!(old.prefix_cache_chunks_saved, None);
        assert_eq!(old.telemetry_note(), "");
        let wire = serde_json::to_value(&old).unwrap();
        assert!(wire.get("rss_mb").is_none());
        assert!(wire.get("row_cache_hit_rate").is_none());
        assert!(wire.get("prefix_cache_chunks_saved").is_none());

        let invalid = json!({
            "ready": true,
            "engine": "ane",
            "rss_mb": -5.0,
            "phys_footprint_mb": 2_000_000.0,
            "row_cache_hit_rate": 1.25,
            "prefix_cache_chunks_saved": -7
        });
        let cleaned = ServedEngine::from_ready(&invalid).unwrap();
        assert_eq!(cleaned.rss_mb, None);
        assert_eq!(cleaned.phys_footprint_mb, None);
        assert_eq!(cleaned.row_cache_hit_rate, None);
        assert_eq!(cleaned.prefix_cache_chunks_saved, None);
    }
}
