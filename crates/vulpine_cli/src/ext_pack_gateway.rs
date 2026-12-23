//! `vulpine pack list | plan | install | enable | disable | update | rollback | remove | refresh | receipts | cancel`
//! (docs/contracts/extension-pack.v1.md): the gateway-backed half of the extension-pack verbs. They are the CLI door onto
//! the same admin socket requests the Admin's Packs page sends
//! (`GetPacks`, `PacksOp`, `GetPackReceipts`), through admin_socket's owner-socket client (the marker check, the byte
//! bound and every response bound), so no new wire exists and the gateway answers a CLI exactly as it answers the
//! Admin.
//!
//! An install, enable, disable, update, rollback or remove is two requests, as in the Admin: a plan (nothing changes),
//! then an apply that carries the `<id>@<version>` the operator typed. Without `--yes` (or `--confirm <id>@<version>`)
//! the verb prints the plan and applies nothing (exit 1); with it the verb applies, waits for the job and prints the
//! receipt. JSON when stdout is not a terminal or `--json`. Exit codes: 0 ok, 1 refused (the gateway's refusal word,
//! `unavailable`, a failed job, or a plan left unconfirmed), 2 I/O (no socket, a bad answer), 64 usage.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use vulpine_protocol::{
    AdminPackAction, AdminPackJob, AdminPackPlan, AdminPackReceipt, AdminPackRow, AdminPacks,
    AdminPacksAnswer, AdminPacksOp, AdminRequest, AdminResponse, PACK_RECEIPTS_MAX,
};

use crate::tool_verbs::Outcome;

/// The verbs this module serves.
pub const VERBS: &[&str] = &[
    "list", "plan", "install", "enable", "disable", "update", "rollback", "remove", "refresh",
    "receipts", "cancel",
];

pub const USAGE: &str = "usage: vulpine pack list [--category <c>] [--installed] [--json]
       vulpine pack plan <id> [--action install|enable|disable|update|rollback|remove] [--version <x.y.z>] [--json]
       vulpine pack install|enable|disable|update|rollback|remove <id> [--version <x.y.z>] [--yes | --confirm <id>@<version>] [--no-wait] [--timeout <s>] [--json]
       vulpine pack refresh | receipts [<id>] [--limit <n>] | cancel <job id>

  These talk to the running gateway over its admin socket (the Admin's own requests; owner-local), and need
  [packs] enabled = true. list shows the built-in core pack, installed packs and, unless --installed, the packs
  available to install. plan asks for the plan card and changes nothing. install, enable, disable, update,
  rollback and remove plan first, then apply: without --yes (or --confirm with the card's exact <id>@<version>)
  the plan is printed and nothing is applied (exit 1). An applied verb waits for the job (default 300 s,
  --timeout <s>; --no-wait returns at once) and prints its receipt. install and enable never bind a hardpoint.
  --admin-dir <dir> reads another Admin socket folder. Exit codes: 0 ok, 1 refused, 2 I/O, 64 usage.";

const ACTIONS: [AdminPackAction; 6] = [
    AdminPackAction::Install,
    AdminPackAction::Enable,
    AdminPackAction::Disable,
    AdminPackAction::Update,
    AdminPackAction::Rollback,
    AdminPackAction::Remove,
];

/// One request to the gateway's admin socket and its answer: the seam the tests fake.
pub trait Link {
    fn call(&self, request: AdminRequest) -> Result<AdminResponse, String>;
}

/// The real link: admin_socket's authenticated owner-socket client on a one-thread runtime.
pub struct SocketLink {
    pub admin_dir: PathBuf,
}

impl Link for SocketLink {
    fn call(&self, request: AdminRequest) -> Result<AdminResponse, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| format!("no async runtime: {e}"))?;
        runtime.block_on(
            admin_markers::client::endpoint::request_authenticated_admin_in(
                &self.admin_dir,
                request,
            ),
        )
    }
}

/// What the verbs read from the process.
pub struct GatewayEnv {
    pub tty: bool,
    /// The Admin socket's folder (`<state>/admin`).
    pub admin_dir: PathBuf,
    /// How long a waiting verb sleeps between job reads.
    pub poll: Duration,
}

fn usage(message: &str) -> Outcome {
    Outcome {
        code: 64,
        stdout: String::new(),
        stderr: format!("{message}\n{USAGE}\n"),
    }
}

fn io_error(verb: &str, message: &str) -> Outcome {
    Outcome {
        code: 2,
        stdout: String::new(),
        stderr: format!("vulpine pack {verb}: {message}\n"),
    }
}

fn printed(code: u8, json: bool, value: &Value, text: String) -> Outcome {
    Outcome {
        code,
        stdout: if json { format!("{value}\n") } else { text },
        stderr: String::new(),
    }
}

/// The parsed words after the verb.
#[derive(Default)]
struct Args {
    positional: Vec<String>,
    json: bool,
    yes: bool,
    installed: bool,
    no_wait: bool,
    category: Option<String>,
    version: Option<String>,
    action: Option<String>,
    confirm: Option<String>,
    limit: Option<String>,
    timeout: Option<String>,
}

fn parse(rest: &[String], default_json: bool) -> Result<Args, String> {
    let mut args = Args {
        json: default_json,
        ..Args::default()
    };
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "--json" => args.json = true,
            "--yes" => args.yes = true,
            "--installed" => args.installed = true,
            "--no-wait" => args.no_wait = true,
            "--category" => args.category = Some(value("--category")?),
            "--version" => args.version = Some(value("--version")?),
            "--action" => args.action = Some(value("--action")?),
            "--confirm" => args.confirm = Some(value("--confirm")?),
            "--limit" => args.limit = Some(value("--limit")?),
            "--timeout" => args.timeout = Some(value("--timeout")?),
            "--admin-dir" => {
                // Read by the caller, which builds the link; accepted here so the word is not unknown.
                value("--admin-dir")?;
            }
            // Everything after it is a name, never a flag.
            "--" => args.positional.extend(it.by_ref().cloned()),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            word => args.positional.push(word.to_string()),
        }
    }
    Ok(args)
}

/// The Admin's own answer, held to its bounds, or the failure's outcome.
fn ask(link: &dyn Link, verb: &str, request: AdminRequest) -> Result<AdminPacks, Outcome> {
    let response = link
        .call(request)
        .map_err(|message| io_error(verb, &message))?;
    admin_markers::client::packs::packs_from_response(response).map_err(|message| Outcome {
        code: 1,
        stdout: String::new(),
        stderr: format!("vulpine pack {verb}: {message}\n"),
    })
}

/// `unavailable` and `refused` answers, which every verb reports the same way (exit 1).
fn stopped(verb: &str, answer: &AdminPacksAnswer, json: bool) -> Option<Outcome> {
    let (kind, reason, hint) = match answer {
        AdminPacksAnswer::Unavailable { reason } => (
            "unavailable",
            reason,
            if reason == "packs_off" {
                " (set [packs] enabled = true in the gateway's config and restart it)"
            } else {
                ""
            },
        ),
        AdminPacksAnswer::Refused { reason } => ("refused", reason, ""),
        _ => return None,
    };
    Some(printed(
        1,
        json,
        &json!({"schema": schema(verb), "ok": false, "answer": kind, "reason": reason}),
        format!("{verb}: {kind}: {reason}{hint}\n"),
    ))
}

fn schema(verb: &str) -> String {
    format!("vulpine.extension-pack-{verb}.v1")
}

fn unexpected(verb: &str) -> Outcome {
    io_error(
        verb,
        "the gateway answered with a kind this verb did not ask for",
    )
}

/// Run one gateway-backed verb (`verb` is one of [`VERBS`], `rest` the words after it).
pub fn run(verb: &str, rest: &[String], env: &GatewayEnv, link: &dyn Link) -> Outcome {
    let args = match parse(rest, !env.tty) {
        Ok(args) => args,
        Err(message) => return usage(&format!("vulpine pack {verb}: {message}")),
    };
    let action = ACTIONS.iter().copied().find(|a| a.word() == verb);
    match (verb, action) {
        ("list", _) => list(&args, link),
        ("plan", _) => plan_only(&args, link),
        ("refresh", _) => refresh(&args, link),
        ("receipts", _) => receipts(&args, link),
        ("cancel", _) => cancel(&args, link),
        (_, Some(action)) => lifecycle(action, &args, env, link),
        _ => usage(&format!("vulpine pack {verb}: not a gateway verb")),
    }
}

/// The one pack id a verb names.
fn one_id<'a>(verb: &str, args: &'a Args) -> Result<&'a str, Outcome> {
    match args.positional.as_slice() {
        [id] => Ok(id),
        _ => Err(usage(&format!("vulpine pack {verb}: name one pack id"))),
    }
}

fn list(args: &Args, link: &dyn Link) -> Outcome {
    if !args.positional.is_empty() {
        return usage("vulpine pack list: takes no pack id");
    }
    let answer = match ask(
        link,
        "list",
        AdminRequest::GetPacks {
            category: args.category.clone(),
            include_available: !args.installed,
        },
    ) {
        Ok(packs) => packs.answer,
        Err(out) => return out,
    };
    if let Some(out) = stopped("list", &answer, args.json) {
        return out;
    }
    let AdminPacksAnswer::View { packs, index, jobs } = answer else {
        return unexpected("list");
    };
    let mut text = String::new();
    for row in &packs {
        text.push_str(&row_line(row));
    }
    if packs.is_empty() {
        text.push_str("no packs\n");
    }
    for job in &jobs {
        text.push_str(&format!("job      {}\n", job_line(job)));
    }
    let value = json!({
        "schema": schema("list"), "ok": true,
        "packs": packs, "index": index, "jobs": jobs,
    });
    printed(0, args.json, &value, text)
}

fn row_line(row: &AdminPackRow) -> String {
    let version = row
        .installed_version
        .as_deref()
        .or(row.available_version.as_deref())
        .unwrap_or("-");
    let update = match (&row.installed_version, &row.available_version) {
        (Some(_), Some(new)) => format!("  (update to {new})"),
        _ => String::new(),
    };
    format!(
        "{:<24} {:<8} {:<16} {}{update}\n",
        row.id, version, row.state, row.title
    )
}

fn job_line(job: &AdminPackJob) -> String {
    let what = match (&job.pack, job.action) {
        (Some(pack), Some(action)) => format!("{} {pack}", action.word()),
        _ => "refresh".to_string(),
    };
    let reason = job
        .reason
        .as_deref()
        .map_or(String::new(), |r| format!(" ({r})"));
    format!("{} {what}: {}{reason}", job.job_id, job.phase)
}

fn plan_for(
    verb: &str,
    id: &str,
    action: AdminPackAction,
    args: &Args,
    link: &dyn Link,
) -> Result<Result<AdminPackPlan, Outcome>, Outcome> {
    let answer = ask(
        link,
        verb,
        AdminRequest::PacksOp {
            op: AdminPacksOp::Plan {
                id: id.to_string(),
                version: args.version.clone(),
                action,
            },
        },
    )?
    .answer;
    if let Some(out) = stopped(verb, &answer, args.json) {
        return Ok(Err(out));
    }
    match answer {
        AdminPacksAnswer::Plan { plan } => Ok(Ok(*plan)),
        _ => Err(unexpected(verb)),
    }
}

fn plan_text(plan: &AdminPackPlan) -> String {
    let join = |words: &[String]| {
        if words.is_empty() {
            "none".to_string()
        } else {
            words.join(" ")
        }
    };
    let mut out = format!(
        "plan: {} {}@{} (confirm with {})\n",
        plan.action.word(),
        plan.pack,
        plan.version,
        plan.confirm
    );
    out.push_str(&format!("  steps     {}\n", join(&plan.steps)));
    out.push_str(&format!(
        "  size      {} bytes in {} files\n",
        plan.bytes.get(),
        plan.files
    ));
    out.push_str(&format!(
        "  adds      capabilities {}; egress {}\n",
        join(&plan.capabilities_added),
        join(&plan.egress_added)
    ));
    out.push_str(&format!("  approval  {}\n", plan.approval));
    out.push_str(&format!("  requires  {}\n", join(&plan.requires)));
    for dep in &plan.depends {
        out.push_str(&format!("  depends   {}@{}\n", dep.id, dep.version));
    }
    for held in &plan.held {
        out.push_str(&format!(
            "  held      {}: {}\n",
            held.component, held.reason
        ));
    }
    if !plan.binds_affected.is_empty() {
        out.push_str(&format!("  binds     {}\n", join(&plan.binds_affected)));
    }
    if plan.needs_idle {
        out.push_str("  waits for an idle gateway\n");
    }
    out
}

fn plan_only(args: &Args, link: &dyn Link) -> Outcome {
    let id = match one_id("plan", args) {
        Ok(id) => id,
        Err(out) => return out,
    };
    let action = match args.action.as_deref() {
        None => AdminPackAction::Install,
        Some(word) => match ACTIONS.iter().find(|a| a.word() == word) {
            Some(action) => *action,
            None => return usage(&format!("vulpine pack plan: {word} is not an action")),
        },
    };
    match plan_for("plan", id, action, args, link) {
        Ok(Ok(plan)) => printed(
            0,
            args.json,
            &json!({"schema": schema("plan"), "ok": true, "plan": plan}),
            plan_text(&plan),
        ),
        Ok(Err(out)) | Err(out) => out,
    }
}

fn lifecycle(action: AdminPackAction, args: &Args, env: &GatewayEnv, link: &dyn Link) -> Outcome {
    let verb = action.word();
    let id = match one_id(verb, args) {
        Ok(id) => id,
        Err(out) => return out,
    };
    let timeout = match args.timeout.as_deref().map(str::parse::<u64>) {
        None => 300,
        Some(Ok(seconds)) if seconds > 0 => seconds,
        Some(_) => {
            return usage(&format!(
                "vulpine pack {verb}: --timeout is a whole number of seconds"
            ))
        }
    };
    let plan = match plan_for(verb, id, action, args, link) {
        Ok(Ok(plan)) => plan,
        Ok(Err(out)) | Err(out) => return out,
    };
    let confirm = match (&args.confirm, args.yes) {
        (Some(typed), _) if *typed != plan.confirm => {
            return printed(
                1,
                args.json,
                &json!({"schema": schema(verb), "ok": false, "applied": false,
                    "reason": "confirm_mismatch", "plan": plan}),
                format!(
                    "{}not applied: confirm_mismatch (the plan asks for {})\n",
                    plan_text(&plan),
                    plan.confirm
                ),
            )
        }
        (Some(typed), _) => typed.clone(),
        (None, true) => plan.confirm.clone(),
        (None, false) => {
            return printed(
                1,
                args.json,
                &json!({"schema": schema(verb), "ok": false, "applied": false,
                    "reason": "unconfirmed", "plan": plan}),
                format!(
                    "{}not applied: rerun with --yes to apply this plan\n",
                    plan_text(&plan)
                ),
            )
        }
    };
    let answer = match ask(
        link,
        verb,
        AdminRequest::PacksOp {
            op: AdminPacksOp::Apply {
                plan_id: plan.plan_id.clone(),
                confirm,
            },
        },
    ) {
        Ok(packs) => packs,
        Err(out) => return out,
    };
    let (applied_at, answer) = (answer.observed_at_ms.get(), answer.answer);
    if let Some(out) = stopped(verb, &answer, args.json) {
        return out;
    }
    let AdminPacksAnswer::Job { job } = answer else {
        return unexpected(verb);
    };
    let (mut job, vanished) = if args.no_wait {
        (job, false)
    } else {
        match wait(verb, &job, link, env.poll, Duration::from_secs(timeout)) {
            Ok(ended) => ended,
            Err(out) => return out,
        }
    };
    let finished = vanished || matches!(job.phase.as_str(), "done" | "failed" | "cancelled");
    let receipt = if finished {
        match latest_receipt(verb, &plan.pack, link) {
            Ok(receipt) => receipt,
            Err(out) => return out,
        }
    } else {
        None
    };
    // A job that left the view says nothing itself; the newest receipt of its pack does, when it is for this operation.
    let receipt = receipt.filter(|r| !vanished || is_receipt_of(r, &plan, applied_at));
    if vanished {
        let went_well = receipt.as_ref().is_some_and(|r| r.outcome == "ok");
        job.phase = if went_well { "done" } else { "unknown" }.to_string();
    }
    let ok = job.phase == "done" || (!finished && args.no_wait);
    let mut text = plan_text(&plan);
    text.push_str(&format!("job: {}\n", job_line(&job)));
    if vanished && receipt.is_none() {
        text.push_str(
            "the gateway no longer lists this job and has no receipt for it; read `vulpine pack receipts`\n",
        );
    }
    if let Some(receipt) = &receipt {
        text.push_str(&receipt_text(receipt));
    }
    if !finished && !args.no_wait {
        text.push_str(&format!(
            "still running after {timeout} s; read it with `vulpine pack list`\n"
        ));
    }
    let value = json!({
        "schema": schema(verb), "ok": ok, "applied": true,
        "plan": plan, "job": job, "receipt": receipt,
    });
    printed(u8::from(!ok), args.json, &value, text)
}

/// Read the job until it ends or `limit` passes. The view lists the newest eight jobs, and none from before the gateway
/// started: `true` beside the job as last seen means it left the view first, and only its receipt says how it ended.
fn wait(
    verb: &str,
    first: &AdminPackJob,
    link: &dyn Link,
    poll: Duration,
    limit: Duration,
) -> Result<(AdminPackJob, bool), Outcome> {
    let started = Instant::now();
    let mut job = first.clone();
    loop {
        if matches!(job.phase.as_str(), "done" | "failed" | "cancelled")
            || started.elapsed() >= limit
        {
            return Ok((job, false));
        }
        std::thread::sleep(poll);
        let answer = ask(
            link,
            verb,
            AdminRequest::GetPacks {
                category: None,
                include_available: false,
            },
        )?
        .answer;
        let AdminPacksAnswer::View { jobs, .. } = answer else {
            return Err(unexpected(verb));
        };
        match jobs.into_iter().find(|j| j.job_id == first.job_id) {
            Some(seen) => job = seen,
            None => return Ok((job, true)),
        }
    }
}

/// Whether `receipt` is of the operation `plan` described: the same pack and action, written since the gateway took it
/// (both times are the gateway's own clock).
fn is_receipt_of(receipt: &AdminPackReceipt, plan: &AdminPackPlan, applied_at: u64) -> bool {
    receipt.pack == plan.pack && receipt.action == plan.action && receipt.at_ms.get() >= applied_at
}

fn latest_receipt(
    verb: &str,
    pack: &str,
    link: &dyn Link,
) -> Result<Option<AdminPackReceipt>, Outcome> {
    let answer = ask(
        link,
        verb,
        AdminRequest::GetPackReceipts {
            id: Some(pack.to_string()),
            limit: 1,
        },
    )?
    .answer;
    match answer {
        AdminPacksAnswer::Receipts { receipts } => Ok(receipts.into_iter().next()),
        _ => Ok(None),
    }
}

fn receipt_text(receipt: &AdminPackReceipt) -> String {
    let mut out = format!(
        "receipt: {} {} {} -> {} ({}, door {})\n",
        receipt.receipt_id,
        receipt.action.word(),
        receipt.from_version.as_deref().unwrap_or("-"),
        receipt.to_version.as_deref().unwrap_or("-"),
        receipt.outcome,
        receipt.door
    );
    for step in &receipt.steps {
        let reason = step
            .reason
            .as_deref()
            .map_or(String::new(), |r| format!(" ({r})"));
        out.push_str(&format!(
            "  {:<18} {}{reason} {} ms\n",
            step.step, step.outcome, step.ms
        ));
    }
    for held in &receipt.held {
        out.push_str(&format!("  held {}: {}\n", held.component, held.reason));
    }
    out
}

fn refresh(args: &Args, link: &dyn Link) -> Outcome {
    if !args.positional.is_empty() {
        return usage("vulpine pack refresh: takes no arguments");
    }
    let answer = match ask(
        link,
        "refresh",
        AdminRequest::PacksOp {
            op: AdminPacksOp::Refresh,
        },
    ) {
        Ok(packs) => packs.answer,
        Err(out) => return out,
    };
    if let Some(out) = stopped("refresh", &answer, args.json) {
        return out;
    }
    match answer {
        AdminPacksAnswer::Job { job } => printed(
            0,
            args.json,
            &json!({"schema": schema("refresh"), "ok": true, "job": job}),
            format!("job: {}\n", job_line(&job)),
        ),
        _ => unexpected("refresh"),
    }
}

fn receipts(args: &Args, link: &dyn Link) -> Outcome {
    let id = match args.positional.as_slice() {
        [] => None,
        [id] => Some(id.clone()),
        _ => return usage("vulpine pack receipts: name at most one pack id"),
    };
    let limit = match args.limit.as_deref().map(str::parse::<u32>) {
        None => 10,
        Some(Ok(n)) if (1..=PACK_RECEIPTS_MAX as u32).contains(&n) => n,
        Some(_) => {
            return usage(&format!(
                "vulpine pack receipts: --limit is 1 to {PACK_RECEIPTS_MAX}"
            ))
        }
    };
    let answer = match ask(
        link,
        "receipts",
        AdminRequest::GetPackReceipts { id, limit },
    ) {
        Ok(packs) => packs.answer,
        Err(out) => return out,
    };
    if let Some(out) = stopped("receipts", &answer, args.json) {
        return out;
    }
    match answer {
        AdminPacksAnswer::Receipts { receipts } => {
            let mut text = String::new();
            for receipt in &receipts {
                text.push_str(&receipt_text(receipt));
            }
            if receipts.is_empty() {
                text.push_str("no receipts\n");
            }
            printed(
                0,
                args.json,
                &json!({"schema": schema("receipts"), "ok": true, "receipts": receipts}),
                text,
            )
        }
        _ => unexpected("receipts"),
    }
}

fn cancel(args: &Args, link: &dyn Link) -> Outcome {
    let [job_id] = args.positional.as_slice() else {
        return usage("vulpine pack cancel: name one job id");
    };
    let answer = match ask(
        link,
        "cancel",
        AdminRequest::PacksOp {
            op: AdminPacksOp::Cancel {
                job_id: job_id.clone(),
            },
        },
    ) {
        Ok(packs) => packs.answer,
        Err(out) => return out,
    };
    if let Some(out) = stopped("cancel", &answer, args.json) {
        return out;
    }
    match answer {
        AdminPacksAnswer::Job { job } => printed(
            0,
            args.json,
            &json!({"schema": schema("cancel"), "ok": true, "job": job}),
            format!("job: {}\n", job_line(&job)),
        ),
        _ => unexpected("cancel"),
    }
}
