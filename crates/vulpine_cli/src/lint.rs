//! The manifest's lint: tool_manifest.ts's rules, rule for rule and with the same names (see manifest.rs).

use toml::{Table, Value};

use crate::manifest::{
    dedupe, is_arg_name, is_code, is_digest, is_host, is_tool_name, js_json, js_len, js_trim,
    parse_semver, toml_to_json, Approval, ArgSpec, ArgType, GuideText, Handler, Lint,
    ManifestAction, Severity, ToolManifest, Verdict, ARG_TYPES, CAPABILITIES, CONTENT_FIELDS,
    GUIDE_MAX_BYTES, HANDLER_KINDS, LIST_MAX_CEILING, MANIFEST_SCHEMA, PURPOSE_MAX, REQUIRES,
    STRING_MAX_CEILING, TOOL_V1_ACTIONS, TOOL_V1_WRITES,
};
use crate::shape::{number, shape, Raw, RawAction, RawHandler};

#[derive(Default)]
struct Sink {
    lint: Vec<Lint>,
}

impl Sink {
    fn err(&mut self, rule: &'static str, message: impl Into<String>) {
        self.lint.push(Lint {
            severity: Severity::Error,
            rule,
            message: message.into(),
        });
    }
    fn warn(&mut self, rule: &'static str, message: impl Into<String>) {
        self.lint.push(Lint {
            severity: Severity::Warning,
            rule,
            message: message.into(),
        });
    }
    fn failed(&self) -> bool {
        self.lint.iter().any(|l| l.severity == Severity::Error)
    }
}

/// tool_manifest.ts `num`: a finite number, or none.
fn finite(raw: &Table, key: &str) -> Option<f64> {
    raw.get(key).and_then(number).filter(|n| n.is_finite())
}

struct ArgCtx<'a> {
    at: &'a str,
    raw: &'a Table,
    depth: usize,
    required: bool,
    doc: Option<String>,
}

impl ArgCtx<'_> {
    fn spec(&self, ty: ArgType) -> ArgSpec {
        ArgSpec {
            ty,
            required: self.required,
            doc: self.doc.clone(),
        }
    }
}

fn unbounded(ctx: &ArgCtx<'_>, out: &mut Sink, message: &str) -> Option<ArgSpec> {
    out.err("arg_unbounded", format!("{}: {message}", ctx.at));
    None
}

fn type_unknown(at: &str, out: &mut Sink, message: &str) -> Option<ArgSpec> {
    out.err("arg_type_unknown", format!("{at}: {message}"));
    None
}

fn lint_string(ctx: &ArgCtx<'_>, out: &mut Sink) -> Option<ArgSpec> {
    let max = finite(ctx.raw, "max");
    let Some(max) = max.filter(|m| *m >= 1.0 && *m <= STRING_MAX_CEILING) else {
        return unbounded(
            ctx,
            out,
            &format!("a string needs max in 1..{STRING_MAX_CEILING}"),
        );
    };
    Some(ctx.spec(ArgType::String {
        max,
        min: finite(ctx.raw, "min"),
    }))
}

fn lint_numeric(ctx: &ArgCtx<'_>, out: &mut Sink, integer: bool) -> Option<ArgSpec> {
    let word = if integer { "integer" } else { "number" };
    match (finite(ctx.raw, "min"), finite(ctx.raw, "max")) {
        (Some(min), Some(max)) if min <= max => Some(ctx.spec(if integer {
            ArgType::Integer { min, max }
        } else {
            ArgType::Number { min, max }
        })),
        _ => unbounded(ctx, out, &format!("an {word} needs min <= max")),
    }
}

fn lint_enum(ctx: &ArgCtx<'_>, out: &mut Sink) -> Option<ArgSpec> {
    let values: Vec<String> = match ctx.raw.get("values") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| match v {
                Value::String(s) if !s.is_empty() && js_len(s) <= 64 => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    if values.is_empty() || values.len() > 64 {
        return unbounded(ctx, out, "an enum needs 1..64 values");
    }
    Some(ctx.spec(ArgType::Enum {
        values: dedupe(&values),
    }))
}

fn lint_list(ctx: &ArgCtx<'_>, out: &mut Sink) -> Option<ArgSpec> {
    let max_items = finite(ctx.raw, "max_items");
    let Some(max_items) = max_items.filter(|m| *m >= 1.0 && *m <= LIST_MAX_CEILING) else {
        return unbounded(
            ctx,
            out,
            &format!("a list needs max_items in 1..{LIST_MAX_CEILING}"),
        );
    };
    let of = match ctx.raw.get("of") {
        Some(Value::Table(of)) if ctx.depth <= 2 => of,
        _ => return type_unknown(ctx.at, out, "a list needs `of`, an argument spec"),
    };
    let of = lint_arg(&format!("{}.of", ctx.at), of, out, ctx.depth + 1)?;
    Some(ctx.spec(ArgType::List {
        of: Box::new(of),
        max_items,
    }))
}

fn lint_object(ctx: &ArgCtx<'_>, out: &mut Sink) -> Option<ArgSpec> {
    let fields = match ctx.raw.get("fields") {
        Some(fields @ (Value::Table(_) | Value::Array(_))) if ctx.depth <= 2 => fields,
        _ => return type_unknown(ctx.at, out, "an object needs `fields`"),
    };
    let fields = lint_args_value(ctx.at, fields, out, ctx.depth + 1);
    Some(ctx.spec(ArgType::Object { fields }))
}

/// Lint one argument spec at `at` (`actions.get.args.plant`).
fn lint_arg(at: &str, raw: &Table, out: &mut Sink, depth: usize) -> Option<ArgSpec> {
    let ty = match raw.get("type") {
        Some(Value::String(s)) if ARG_TYPES.contains(&s.as_str()) => s.as_str(),
        other => {
            let shown =
                other.map_or_else(|| "undefined".to_string(), |v| toml_to_json(v).to_string());
            return type_unknown(
                at,
                out,
                &format!("type {shown} is not one of {}", ARG_TYPES.join(", ")),
            );
        }
    };
    let doc = match raw.get("doc") {
        Some(Value::String(s)) => Some(s.encode_utf16().take(200).collect::<Vec<u16>>())
            .map(|u| String::from_utf16_lossy(&u)),
        _ => None,
    };
    let ctx = ArgCtx {
        at,
        raw,
        depth,
        required: matches!(raw.get("required"), Some(Value::Boolean(true))),
        doc,
    };
    match ty {
        "string" => lint_string(&ctx, out),
        "integer" => lint_numeric(&ctx, out, true),
        "number" => lint_numeric(&ctx, out, false),
        "boolean" => Some(ctx.spec(ArgType::Boolean)),
        "enum" => lint_enum(&ctx, out),
        "list" => lint_list(&ctx, out),
        _ => lint_object(&ctx, out),
    }
}

/// Lint a map of argument specs (an action's `args`, an object's `fields`). An array of fields is read as
/// JavaScript's `Object.entries` reads it: by index, so each name fails `arg_name_invalid`.
fn lint_args_value(at: &str, raw: &Value, out: &mut Sink, depth: usize) -> Vec<(String, ArgSpec)> {
    let entries: Vec<(String, &Value)> = match raw {
        Value::Table(t) => t.iter().map(|(k, v)| (k.clone(), v)).collect(),
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        _ => Vec::new(),
    };
    let mut args = Vec::with_capacity(entries.len());
    for (name, spec) in entries {
        if !is_arg_name(&name) {
            out.err("arg_name_invalid", format!("{at}.{name} is not snake_case"));
            continue;
        }
        let where_ = format!("{at}.{name}");
        let compiled = match spec {
            Value::Table(t) => lint_arg(&where_, t, out, depth),
            Value::Array(_) => type_unknown(&where_, out, "type undefined is not an argument type"),
            _ => type_unknown(&where_, out, "not an argument spec"),
        };
        if let Some(compiled) = compiled {
            args.push((name, compiled));
        }
    }
    args
}

fn lint_identity(raw: &Raw<'_>, folder: Option<&str>, out: &mut Sink) {
    if raw.schema != MANIFEST_SCHEMA {
        out.err(
            "schema_version",
            format!("schema is {}, not {MANIFEST_SCHEMA}", js_json(&raw.schema)),
        );
    }
    if !is_tool_name(&raw.name) {
        out.err(
            "name_invalid",
            format!(
                "name {} is not ^[a-z][a-z0-9_]{{1,63}}$",
                js_json(&raw.name)
            ),
        );
    }
    if let Some(folder) = folder.filter(|f| *f != raw.name) {
        out.err(
            "name_mismatch",
            format!("the folder is {folder} but the name is {}", raw.name),
        );
    }
    if parse_semver(&raw.version).is_none() {
        out.err(
            "version_invalid",
            format!("version {} is not major.minor.patch", js_json(&raw.version)),
        );
    }
    let purpose = js_len(js_trim(&raw.purpose));
    if purpose == 0 {
        out.err("purpose_empty", "purpose is empty");
    }
    if purpose > PURPOSE_MAX {
        out.err(
            "purpose_long",
            format!("purpose is {purpose} chars (at most {PURPOSE_MAX})"),
        );
    }
    let budget_ok = raw
        .latency_budget_ms
        .is_some_and(|b| b > 0.0 && b <= 600_000.0);
    if !budget_ok {
        out.err(
            "latency_budget_missing",
            "latency_budget_ms must be set, in 1..600000",
        );
    }
    // 0 is the opt-out of the default, as in tool_manifest.ts.
    if let Some(soft) = raw.soft_budget_ms.filter(|s| *s != 0.0) {
        if !(soft > 0.0 && raw.latency_budget_ms.is_some_and(|b| soft < b)) {
            let budget = raw
                .latency_budget_ms
                .map_or_else(|| "(unset)".to_string(), |b| b.to_string());
            out.err(
                "soft_budget_invalid",
                format!(
                    "soft_budget_ms {soft} must be 0 (no soft budget) or above 0 and under latency_budget_ms {budget}"
                ),
            );
        }
    }
}

/// Whether a relative `handler.exec` names something outside the manifest's folder, read by its words alone (`bind`
/// also follows the links). An absolute path is not relative to it and is never "outside".
pub fn exec_leaves_folder(exec: &str) -> bool {
    use std::path::Component;
    let mut depth = 0usize;
    for part in std::path::Path::new(exec).components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 => depth -= 1,
            Component::ParentDir => return true,
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    false
}

fn lint_handler(h: &RawHandler, out: &mut Sink) {
    if !HANDLER_KINDS.contains(&h.kind.as_str()) {
        out.err(
            "handler_kind_unknown",
            format!(
                "handler.kind {} is not one of {}",
                js_json(&h.kind),
                HANDLER_KINDS.join(", ")
            ),
        );
    }
    if h.kind != "cli" {
        return;
    }
    if h.exec.as_deref().unwrap_or("").is_empty() {
        out.err(
            "handler_exec_missing",
            "a cli handler names its executable (handler.exec)",
        );
    }
    if h.exec.as_deref().is_some_and(exec_leaves_folder) {
        out.err(
            "handler_exec_outside",
            "a relative handler.exec stays in the tool's folder",
        );
    }
    let timeout = h.timeout_ms.unwrap_or(0.0);
    if !(timeout > 0.0 && timeout <= 600_000.0) {
        out.err(
            "handler_timeout_missing",
            "a cli handler needs timeout_ms in 1..600000",
        );
    }
    if let Some(dialect) = h.dialect.as_deref().filter(|d| *d != "incur") {
        out.err(
            "handler_dialect_unknown",
            format!("dialect {} is not incur", js_json(dialect)),
        );
    }
    if !is_digest(h.digest.as_deref().unwrap_or("")) {
        out.err(
            "handler_digest_missing",
            "a cli handler pins its executable: handler.digest = \"sha256:<64 hex>\"",
        );
    }
}

fn lint_capabilities(raw: &Raw<'_>, out: &mut Sink) -> (Vec<String>, Vec<String>) {
    let capabilities = dedupe(raw.capability_set.as_deref().unwrap_or(&[]));
    let unknown: Vec<&String> = capabilities
        .iter()
        .filter(|c| !CAPABILITIES.contains(&c.as_str()))
        .collect();
    if !unknown.is_empty() {
        out.err(
            "capability_unknown",
            format!(
                "capabilities {} are outside {}",
                serde_json::Value::from(unknown.iter().map(|c| c.as_str()).collect::<Vec<_>>()),
                CAPABILITIES.join(", ")
            ),
        );
    }
    let egress = dedupe(raw.egress.as_deref().unwrap_or(&[]));
    if capabilities.iter().any(|c| c == "network") && egress.is_empty() {
        out.err("egress_missing", "a network tool names every egress host");
    }
    for host in egress.iter().filter(|h| !is_host(h)) {
        out.err(
            "egress_invalid",
            format!("egress {} is not a bare host", js_json(host)),
        );
    }
    (capabilities, egress)
}

fn lint_extras(raw: &Raw<'_>, out: &mut Sink) -> Vec<(String, String)> {
    let mut extras = Vec::new();
    for (name, reason) in raw.extra_actions.as_deref().unwrap_or(&[]) {
        match reason.as_deref().filter(|r| !js_trim(r).is_empty()) {
            Some(reason) => extras.push((name.clone(), reason.to_string())),
            None => out.err(
                "extra_action_no_reason",
                format!("extra action {name} gives no reason"),
            ),
        }
    }
    extras
}

fn lint_ops_and_views(name: &str, raw: &RawAction<'_>, out: &mut Sink) {
    if name == "act" && raw.ops.as_ref().is_none_or(|o| o.is_empty()) {
        out.err("ops_missing", "act needs a closed ops list");
    }
    if raw.ops.is_some() && name != "act" {
        out.err("ops_misplaced", format!("ops belong to act, not {name}"));
    }
    if raw.views.is_some() && name != "get" {
        out.err(
            "views_misplaced",
            format!("views belong to get, not {name}"),
        );
    }
    let words = raw.ops.iter().chain(raw.views.iter()).flatten();
    for word in words.filter(|w| !is_code(w)) {
        out.err(
            "op_invalid",
            format!("actions.{name}: {} is not snake_case", js_json(word)),
        );
    }
}

/// (terminal_say.ts `TERMINAL_TEMPLATES_MAX`, `TERMINAL_TEMPLATE_MAX`).
const TERMINAL_TEMPLATES_MAX: usize = 3;
const TERMINAL_TEMPLATE_MAX: usize = 120;

/// Why a say template is refused (terminal_say.ts `terminalTemplateProblem`), or `None`.
fn terminal_template_problem(template: &str) -> Option<String> {
    if js_trim(template).is_empty() || js_len(template) > TERMINAL_TEMPLATE_MAX {
        return Some(format!(
            "a template is 1..{TERMINAL_TEMPLATE_MAX} characters"
        ));
    }
    if template.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}') {
        return Some("a template is plain text, without control characters".to_string());
    }
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after
            .find(['{', '}'])
            .filter(|&i| after.as_bytes()[i] == b'}')
        else {
            rest = after;
            continue;
        };
        let field = &after[..close];
        if !is_arg_name(field) {
            return Some(format!("{{{field}}} is not a snake_case data field"));
        }
        rest = &after[close + 1..];
    }
    None
}

/// `terminal` belongs to act, names only its ops, and gives each 1..3 plain templates (`terminal_invalid`).
fn lint_terminal(name: &str, raw: &RawAction<'_>, out: &mut Sink) {
    let Some(terminal) = &raw.terminal else {
        return;
    };
    let refuse = |out: &mut Sink, why: String| {
        out.err(
            "terminal_invalid",
            format!("actions.{name}.terminal: {why}"),
        );
    };
    if name != "act" {
        return refuse(out, "only act's ops can end a turn".to_string());
    }
    let ops = raw.ops.as_deref().unwrap_or(&[]);
    for (op, templates) in terminal {
        if !ops.contains(op) {
            return refuse(out, format!("{op} is not one of act's ops"));
        }
        if templates.is_empty() || templates.len() > TERMINAL_TEMPLATES_MAX {
            return refuse(
                out,
                format!("{op} needs 1..{TERMINAL_TEMPLATES_MAX} templates"),
            );
        }
        if let Some(problem) = templates.iter().find_map(|t| terminal_template_problem(t)) {
            return refuse(out, format!("{op}: {problem}"));
        }
    }
}

fn enum_arg(values: &[String], required: bool, doc: &str) -> ArgSpec {
    ArgSpec {
        ty: ArgType::Enum {
            values: values.to_vec(),
        },
        required,
        doc: Some(doc.to_string()),
    }
}

/// Put `spec` at `name`, replacing an existing entry in place (a JavaScript object's assignment).
fn assign(args: &mut Vec<(String, ArgSpec)>, name: &str, spec: ArgSpec) {
    match args.iter_mut().find(|(n, _)| n == name) {
        Some(slot) => slot.1 = spec,
        None => args.push((name.to_string(), spec)),
    }
}

struct ActionCtx<'a> {
    extras: &'a [(String, String)],
    writes: bool,
    latency: Option<f64>,
}

/// Lint one action; answer it compiled, or none when a rule refused it outright.
fn lint_action(
    name: &str,
    raw: &RawAction<'_>,
    ctx: &ActionCtx<'_>,
    out: &mut Sink,
) -> Option<ManifestAction> {
    if name == "describe" {
        out.err(
            "action_describe",
            "describe is reserved: pi_tool_search answers it for every tool",
        );
        return None;
    }
    let known = TOOL_V1_ACTIONS.contains(&name);
    let extra = ctx.extras.iter().find(|(n, _)| n == name);
    if !known && extra.is_none() {
        out.err("action_unknown", format!("action {name} is not one of {}; a ninth action needs an extra_actions entry with a reason", TOOL_V1_ACTIONS.join(", ")));
        return None;
    }
    if let (false, Some((_, reason))) = (known, extra) {
        out.warn(
            "extra_action",
            format!("{name} is a ninth action ({reason})"),
        );
    }
    let Some(approval) = Approval::parse(&raw.approval) else {
        out.err(
            "approval_unknown",
            format!(
                "actions.{name}.approval {} is not one of {}",
                js_json(&raw.approval),
                Approval::ALL.join(", ")
            ),
        );
        return None;
    };
    let changes = !known || TOOL_V1_WRITES.contains(&name);
    if ctx.writes && changes && approval == Approval::Free {
        // A stated reason keeps today's free approval visible as a warning, never silent.
        match raw.approval_reason.as_deref().map(js_trim).filter(|r| !r.is_empty()) {
            Some(reason) => out.warn(
                "approval_floor_waived",
                format!("actions.{name} stays free on a write or messaging tool: {reason}"),
            ),
            None => out.err(
                "approval_floor",
                format!(
                    "actions.{name} changes state on a write or messaging tool and cannot be free (or give approval_reason)"
                ),
            ),
        }
    }
    // Only a free read spills past its soft budget; anything else was silently ignored at runtime.
    if let Some(soft) = raw.soft_budget_ms.filter(|s| *s != 0.0) {
        let over = ctx.latency.is_some_and(|b| soft >= b);
        if changes || approval != Approval::Free || soft <= 0.0 || over {
            out.err(
                "soft_budget_invalid",
                format!("actions.{name}.soft_budget_ms needs a free read action and a value above 0 (or 0 to opt out), under latency_budget_ms"),
            );
        }
    }
    if js_trim(&raw.summary).is_empty() || js_len(&raw.summary) > PURPOSE_MAX {
        out.err(
            "summary_invalid",
            format!("actions.{name}.summary must be 1..{PURPOSE_MAX} chars"),
        );
    }
    let mut args = match raw.args {
        Some(t) => lint_args_value(
            &format!("actions.{name}.args"),
            &Value::Table(t.clone()),
            out,
            0,
        ),
        None => Vec::new(),
    };
    lint_ops_and_views(name, raw, out);
    lint_terminal(name, raw, out);
    if let Some(ops) = &raw.ops {
        assign(&mut args, "op", enum_arg(ops, true, "which effect"));
    }
    if let Some(views) = &raw.views {
        assign(&mut args, "what", enum_arg(views, false, "which view"));
    }
    Some(ManifestAction {
        summary: js_trim(&raw.summary).to_string(),
        approval,
        args,
        ops: raw.ops.clone(),
        views: raw.views.clone(),
    })
}

fn lint_actions(
    raw: &Raw<'_>,
    capabilities: &[String],
    out: &mut Sink,
) -> Vec<(String, ManifestAction)> {
    let extras = lint_extras(raw, out);
    if raw.actions.is_empty() {
        out.err("actions_empty", "a tool declares at least one action");
    }
    let writes = capabilities
        .iter()
        .any(|c| c == "write" || c == "messaging");
    let ctx = ActionCtx {
        extras: &extras,
        writes,
        latency: raw.latency_budget_ms,
    };
    raw.actions
        .iter()
        .filter_map(|(name, action)| {
            lint_action(name, action, &ctx, out).map(|a| (name.clone(), a))
        })
        .collect()
}

fn lint_receipt_and_errors(raw: &Raw<'_>, out: &mut Sink) -> (Vec<String>, Vec<String>) {
    let receipt_fields = dedupe(raw.receipt_fields.as_deref().unwrap_or(&[]));
    for field in &receipt_fields {
        if !is_arg_name(field) {
            out.err(
                "receipt_field_invalid",
                format!("receipt field {} is not snake_case", js_json(field)),
            );
        } else if CONTENT_FIELDS.contains(&field.as_str()) {
            out.err("receipt_field_content", format!("receipt field {field} would carry content; a receipt holds counts, ids and closed words"));
        }
    }
    let error_codes = dedupe(raw.error_codes.as_deref().unwrap_or(&[]));
    for code in error_codes.iter().filter(|c| !is_code(c)) {
        out.err(
            "error_code_invalid",
            format!(
                "error code {} is not ^[a-z][a-z0-9_]{{1,47}}$",
                js_json(code)
            ),
        );
    }
    (receipt_fields, error_codes)
}

fn lint_guide(raw: &Raw<'_>, guide: &GuideText, out: &mut Sink) {
    if raw.guide_pinned == Some(true) && raw.guide.is_none() {
        out.err("guide_pinned_without_guide", "guide_pinned names no guide");
    }
    let Some(name) = &raw.guide else { return };
    match guide {
        GuideText::Missing => out.err(
            "guide_missing",
            format!("guide {name} is not in the manifest's folder"),
        ),
        GuideText::Text(text) if text.len() > GUIDE_MAX_BYTES => {
            out.err(
                "guide_too_large",
                format!("guide is over {GUIDE_MAX_BYTES} bytes"),
            );
        }
        _ => {}
    }
}

/// `requires` names only what REQUIRES lists.
fn lint_requires(raw: &Raw<'_>, out: &mut Sink) -> Vec<String> {
    let requires = dedupe(raw.requires.as_deref().unwrap_or(&[]));
    let unknown: Vec<&str> = requires
        .iter()
        .map(String::as_str)
        .filter(|r| !REQUIRES.contains(r))
        .collect();
    if !unknown.is_empty() {
        out.err(
            "requires_unknown",
            format!(
                "requires {} are outside {}",
                serde_json::Value::from(unknown),
                REQUIRES.join(", ")
            ),
        );
    }
    requires
}

fn lint_requires_gateway_feature(raw: &Raw<'_>, out: &mut Sink) -> Vec<String> {
    let Some(items) = raw.requires_gateway_feature.as_deref() else {
        return Vec::new();
    };
    if items.is_empty() {
        out.err(
            "requires_gateway_feature_invalid",
            "requires_gateway_feature must name at least one snake_case feature tag".to_string(),
        );
        return Vec::new();
    }
    let mut deduped = Vec::with_capacity(items.len());
    for tag in items {
        if !is_tool_name(tag) {
            out.err(
                "requires_gateway_feature_invalid",
                format!(
                    "requires_gateway_feature {} is not ^[a-z][a-z0-9_]{{1,63}}$",
                    js_json(tag)
                ),
            );
            continue;
        }
        if !deduped.contains(tag) {
            deduped.push(tag.clone());
        }
    }
    deduped
}

/// `optional_addon` names at least one bare outside program name (`^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$`).
fn lint_optional_addon(raw: &Raw<'_>, out: &mut Sink) -> Vec<String> {
    let Some(items) = raw.optional_addon.as_deref() else {
        return Vec::new();
    };
    if items.is_empty() {
        out.err(
            "optional_addon_invalid",
            "optional_addon must name at least one outside program".to_string(),
        );
        return Vec::new();
    }
    let mut deduped = Vec::with_capacity(items.len());
    for program in items {
        let bytes = program.as_bytes();
        let bare = (1..=64).contains(&bytes.len())
            && bytes[0].is_ascii_alphanumeric()
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if !bare {
            out.err(
                "optional_addon_invalid",
                format!(
                    "optional_addon {} is not a bare program name (^[A-Za-z0-9][A-Za-z0-9._-]{{0,63}}$)",
                    js_json(program)
                ),
            );
            continue;
        }
        if !deduped.contains(program) {
            deduped.push(program.clone());
        }
    }
    deduped
}

/// Lint one parsed manifest. `folder` is the manifest's folder name, when it has one.
pub fn lint_table(table: &Table, folder: Option<&str>, guide: &GuideText) -> Verdict {
    let mut out = Sink::default();
    let raw = match shape(table) {
        Ok(raw) => raw,
        Err(message) => {
            out.err("manifest_shape", message);
            return Verdict {
                manifest: None,
                lint: out.lint,
            };
        }
    };
    lint_identity(&raw, folder, &mut out);
    lint_handler(&raw.handler, &mut out);
    let (capabilities, egress) = lint_capabilities(&raw, &mut out);
    let requires = lint_requires(&raw, &mut out);
    let requires_gateway_feature = lint_requires_gateway_feature(&raw, &mut out);
    let optional_addon = lint_optional_addon(&raw, &mut out);
    let actions = lint_actions(&raw, &capabilities, &mut out);
    let (receipt_fields, error_codes) = lint_receipt_and_errors(&raw, &mut out);
    lint_guide(&raw, guide, &mut out);
    if out.failed() {
        return Verdict {
            manifest: None,
            lint: out.lint,
        };
    }
    let manifest = compile(
        raw,
        Compiled {
            actions,
            capabilities,
            egress,
            requires,
            requires_gateway_feature,
            optional_addon,
            receipt_fields,
            error_codes,
        },
        guide,
    );
    Verdict {
        manifest: Some(manifest),
        lint: out.lint,
    }
}

/// Parse and lint one manifest's text. A TOML syntax error answers the `manifest_shape` rule.
pub fn lint_text(text: &str, folder: Option<&str>, guide: &GuideText) -> Verdict {
    match toml::from_str::<Table>(text) {
        Ok(table) => lint_table(&table, folder, guide),
        Err(error) => {
            let first = error
                .message()
                .lines()
                .next()
                .unwrap_or("invalid")
                .to_string();
            Verdict {
                manifest: None,
                lint: vec![Lint {
                    severity: Severity::Error,
                    rule: "manifest_shape",
                    message: format!("not TOML: {first}"),
                }],
            }
        }
    }
}

struct Compiled {
    actions: Vec<(String, ManifestAction)>,
    capabilities: Vec<String>,
    egress: Vec<String>,
    requires: Vec<String>,
    requires_gateway_feature: Vec<String>,
    optional_addon: Vec<String>,
    receipt_fields: Vec<String>,
    error_codes: Vec<String>,
}

fn compile(raw: Raw<'_>, parts: Compiled, guide: &GuideText) -> ToolManifest {
    let approval = parts
        .actions
        .iter()
        .map(|(_, a)| a.approval)
        .max()
        .unwrap_or(Approval::Free);
    let mut tags = dedupe(raw.tags.as_deref().unwrap_or(&[]));
    tags.sort();
    tags.truncate(8);
    let mut capabilities = parts.capabilities;
    capabilities.sort();
    let mut egress = parts.egress;
    egress.sort();
    let extra_actions = raw
        .extra_actions
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(name, reason)| reason.filter(|r| !js_trim(r).is_empty()).map(|r| (name, r)))
        .collect();
    let h = raw.handler;
    ToolManifest {
        name: raw.name,
        version: raw.version,
        purpose: js_trim(&raw.purpose).to_string(),
        tags,
        latency_budget_ms: raw.latency_budget_ms.unwrap_or_default(),
        guide: match guide {
            GuideText::Text(text) if !text.is_empty() => Some(text.clone()),
            _ => None,
        },
        guide_pinned: raw.guide_pinned == Some(true),
        requires: parts.requires,
        requires_gateway_feature: parts.requires_gateway_feature,
        optional_addon: parts.optional_addon,
        extra_actions,
        handler: Handler {
            kind: h.kind,
            exec: h.exec,
            timeout_ms: h.timeout_ms,
            env: h.env,
            dialect: h.dialect,
            digest: h.digest,
        },
        capabilities,
        egress,
        receipt_fields: parts.receipt_fields,
        error_codes: parts.error_codes,
        actions: parts.actions,
        approval,
    }
}
