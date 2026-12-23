//! The manifest's shape: its keys and their types (tool_manifest.ts `RawManifest`, an Effect Schema there). A
//! value of the wrong type is the `manifest_shape` rule; the semantic rules (lint.rs) come after, each named.

use toml::{Table, Value};

pub(crate) struct RawAction<'a> {
    pub(crate) summary: String,
    pub(crate) approval: String,
    pub(crate) args: Option<&'a Table>,
    pub(crate) ops: Option<Vec<String>>,
    pub(crate) views: Option<Vec<String>>,
    /// Why a free state-changing action on a write or messaging tool stays free (waives `approval_floor`).
    pub(crate) approval_reason: Option<String>,
    /// This action's in-turn budget (a free read past it answers pending).
    pub(crate) soft_budget_ms: Option<f64>,
    /// Act's terminal ops, each with its say templates (terminal_say.ts), in manifest order.
    pub(crate) terminal: Option<RawTerminal>,
}

pub(crate) struct RawHandler {
    pub(crate) kind: String,
    pub(crate) exec: Option<String>,
    pub(crate) timeout_ms: Option<f64>,
    pub(crate) env: Option<Vec<String>>,
    pub(crate) dialect: Option<String>,
    pub(crate) digest: Option<String>,
}

pub(crate) struct Raw<'a> {
    pub(crate) schema: String,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) purpose: String,
    pub(crate) tags: Option<Vec<String>>,
    pub(crate) latency_budget_ms: Option<f64>,
    pub(crate) soft_budget_ms: Option<f64>,
    pub(crate) guide: Option<String>,
    pub(crate) guide_pinned: Option<bool>,
    /// What the tool needs beyond its handler.
    pub(crate) requires: Option<Vec<String>>,
    /// Gateway feature tag(s) this tool needs before the gateway offers it.
    pub(crate) requires_gateway_feature: Option<Vec<String>>,
    /// The outside program(s) this tool wraps; the tool is an optional add-on.
    pub(crate) optional_addon: Option<Vec<String>>,
    pub(crate) extra_actions: Option<RawExtras>,
    pub(crate) handler: RawHandler,
    pub(crate) capability_set: Option<Vec<String>>,
    pub(crate) egress: Option<Vec<String>>,
    pub(crate) receipt_fields: Option<Vec<String>>,
    pub(crate) error_codes: Option<Vec<String>>,
    pub(crate) actions: Vec<(String, RawAction<'a>)>,
}

type Shape<T> = Result<T, String>;
/// `extra_actions` as read: each name and its reason, when it gives one.
pub(crate) type RawExtras = Vec<(String, Option<String>)>;
/// `actions.act.terminal` as read: each op and its say templates.
pub(crate) type RawTerminal = Vec<(String, Vec<String>)>;

fn type_err(at: &str, want: &str) -> String {
    format!("{at}: Expected {want}")
}

fn join(at: &str, key: &str) -> String {
    if at.is_empty() {
        key.to_string()
    } else {
        format!("{at}.{key}")
    }
}

fn req_str(t: &Table, key: &str, at: &str) -> Shape<String> {
    match t.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(type_err(&join(at, key), "string")),
        None => Err(format!("{}: Missing key", join(at, key))),
    }
}

fn opt_str(t: &Table, key: &str, at: &str) -> Shape<Option<String>> {
    match t.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(type_err(&join(at, key), "string")),
    }
}

pub(crate) fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn opt_num(t: &Table, key: &str, at: &str) -> Shape<Option<f64>> {
    match t.get(key) {
        None => Ok(None),
        Some(v) => number(v)
            .map(Some)
            .ok_or_else(|| type_err(&join(at, key), "number")),
    }
}

fn opt_bool(t: &Table, key: &str, at: &str) -> Shape<Option<bool>> {
    match t.get(key) {
        None => Ok(None),
        Some(Value::Boolean(b)) => Ok(Some(*b)),
        Some(_) => Err(type_err(&join(at, key), "boolean")),
    }
}

fn opt_strs(t: &Table, key: &str, at: &str) -> Shape<Option<Vec<String>>> {
    let Some(value) = t.get(key) else {
        return Ok(None);
    };
    let Value::Array(items) = value else {
        return Err(type_err(&join(at, key), "array"));
    };
    items
        .iter()
        .enumerate()
        .map(|(i, v)| match v {
            Value::String(s) => Ok(s.clone()),
            _ => Err(type_err(&format!("{}.{i}", join(at, key)), "string")),
        })
        .collect::<Shape<Vec<String>>>()
        .map(Some)
}

fn opt_str_or_strs(t: &Table, key: &str, at: &str) -> Shape<Option<Vec<String>>> {
    match t.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(vec![s.clone()])),
        Some(Value::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(i, v)| match v {
                Value::String(s) => Ok(s.clone()),
                _ => Err(type_err(&format!("{}.{i}", join(at, key)), "string")),
            })
            .collect::<Shape<Vec<String>>>()
            .map(Some),
        Some(_) => Err(type_err(&join(at, key), "string or array")),
    }
}

fn opt_table<'a>(t: &'a Table, key: &str, at: &str) -> Shape<Option<&'a Table>> {
    match t.get(key) {
        None => Ok(None),
        Some(Value::Table(inner)) => Ok(Some(inner)),
        Some(_) => Err(type_err(&join(at, key), "object")),
    }
}

fn req_table<'a>(t: &'a Table, key: &str, at: &str) -> Shape<&'a Table> {
    opt_table(t, key, at)?.ok_or_else(|| format!("{}: Missing key", join(at, key)))
}

fn shape_handler(t: &Table) -> Shape<RawHandler> {
    let h = req_table(t, "handler", "")?;
    if let Some(map) = opt_table(h, "map", "handler")? {
        for (key, value) in map {
            if !matches!(value, Value::String(_)) {
                return Err(type_err(&format!("handler.map.{key}"), "string"));
            }
        }
    }
    Ok(RawHandler {
        kind: req_str(h, "kind", "handler")?,
        exec: opt_str(h, "exec", "handler")?,
        timeout_ms: opt_num(h, "timeout_ms", "handler")?,
        env: opt_strs(h, "env", "handler")?,
        dialect: opt_str(h, "dialect", "handler")?,
        digest: opt_str(h, "digest", "handler")?,
    })
}

fn shape_extras(t: &Table) -> Shape<Option<RawExtras>> {
    let Some(value) = t.get("extra_actions") else {
        return Ok(None);
    };
    let Value::Array(items) = value else {
        return Err(type_err("extra_actions", "array"));
    };
    let mut out = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let at = format!("extra_actions.{i}");
        let Value::Table(e) = item else {
            return Err(type_err(&at, "object"));
        };
        out.push((req_str(e, "name", &at)?, opt_str(e, "reason", &at)?));
    }
    Ok(Some(out))
}

fn shape_actions(t: &Table) -> Shape<Vec<(String, RawAction<'_>)>> {
    let actions = req_table(t, "actions", "")?;
    let mut out = Vec::with_capacity(actions.len());
    for (name, value) in actions {
        let at = format!("actions.{name}");
        let Value::Table(a) = value else {
            return Err(type_err(&at, "object"));
        };
        let args = opt_table(a, "args", &at)?;
        if let Some(args) = args {
            for (arg, spec) in args {
                if !matches!(spec, Value::Table(_)) {
                    return Err(type_err(&format!("{at}.args.{arg}"), "object"));
                }
            }
        }
        out.push((
            name.clone(),
            RawAction {
                summary: req_str(a, "summary", &at)?,
                approval: req_str(a, "approval", &at)?,
                args,
                ops: opt_strs(a, "ops", &at)?,
                views: opt_strs(a, "views", &at)?,
                approval_reason: opt_str(a, "approval_reason", &at)?,
                soft_budget_ms: opt_num(a, "soft_budget_ms", &at)?,
                terminal: shape_terminal(a, &at)?,
            },
        ));
    }
    Ok(out)
}

/// `actions.<name>.terminal`: a table of op -> an array of template strings.
fn shape_terminal(a: &Table, at: &str) -> Shape<Option<RawTerminal>> {
    let Some(table) = opt_table(a, "terminal", at)? else {
        return Ok(None);
    };
    let at = join(at, "terminal");
    let mut out = Vec::with_capacity(table.len());
    for op in table.keys() {
        out.push((op.clone(), opt_strs(table, op, &at)?.unwrap_or_default()));
    }
    Ok(Some(out))
}

pub(crate) fn shape(t: &Table) -> Shape<Raw<'_>> {
    let capabilities = opt_table(t, "capabilities", "")?;
    let receipt = opt_table(t, "receipt", "")?;
    let errors = opt_table(t, "errors", "")?;
    let raw = Raw {
        schema: req_str(t, "schema", "")?,
        name: req_str(t, "name", "")?,
        version: req_str(t, "version", "")?,
        purpose: req_str(t, "purpose", "")?,
        tags: opt_strs(t, "tags", "")?,
        latency_budget_ms: opt_num(t, "latency_budget_ms", "")?,
        soft_budget_ms: opt_num(t, "soft_budget_ms", "")?,
        guide: opt_str(t, "guide", "")?,
        guide_pinned: opt_bool(t, "guide_pinned", "")?,
        requires: opt_strs(t, "requires", "")?,
        requires_gateway_feature: opt_str_or_strs(t, "requires_gateway_feature", "")?,
        optional_addon: opt_strs(t, "optional_addon", "")?,
        extra_actions: shape_extras(t)?,
        handler: shape_handler(t)?,
        capability_set: capabilities
            .map(|c| opt_strs(c, "set", "capabilities"))
            .transpose()?
            .flatten(),
        egress: capabilities
            .map(|c| opt_strs(c, "egress", "capabilities"))
            .transpose()?
            .flatten(),
        receipt_fields: receipt
            .map(|r| opt_strs(r, "fields", "receipt"))
            .transpose()?
            .flatten(),
        error_codes: errors
            .map(|e| opt_strs(e, "codes", "errors"))
            .transpose()?
            .flatten(),
        actions: shape_actions(t)?,
    };
    opt_str(t, "provenance", "")?;
    opt_str(t, "source", "")?;
    Ok(raw)
}
