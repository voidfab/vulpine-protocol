//! `vulpine`: the vulpine CLI; its first family is `tool`, whose `check` is the tool.v1 conformance kit.
//!
//! Usage:
//!
//! ```text
//! vulpine tool check <dir> [--net] [--json] [--against <old tool.toml>]
//! vulpine tool list | why <name> | describe <name> | doctor | index --write <path>   (tool_verbs.rs)
//! vulpine tool run <name> <action> [--args '{…}']                                    (tool_run.rs)
//! vulpine tool enable|disable <name>                                                (tool_policy.rs)
//! vulpine tool adopt <program> | check --helper <program>                          (adopt.rs)
//! vulpine tool prune [--unused <window>] [--apply]                                   (tool_prune.rs)
//! vulpine tool pack <dir> | verify <archive> [--index … --sig … --allowed-signers …]  (pack_verbs.rs)
//! vulpine models list | verify | path <name> | fetch [<group|id>…]                  (models_verbs.rs)
//! vulpine voice validate | cache-key | upgrade-persona                             (voice_identity_verbs.rs)
//! vulpine audio spectrogram | cues | nle-export                                    (audio_verbs.rs)
//! vulpine setup | cutoff | voice serve            a Vulpine Gateway install's verbs: exit 69 here (gateway_verbs)
//! vulpine pack check <dir> | build <dir> [--out <folder>]                          (ext_pack_verbs.rs)
//! vulpine pack list [--installed] | plan <id> [--action …] | refresh | receipts [<id>] | cancel <job>   (ext_pack_gateway.rs)
//! vulpine pack install|enable|disable|update|rollback|remove <id> [--yes] [--no-wait]                (through the gateway's admin socket)
//! vulpine messages list | bind <label> [--device <id>] | unbind <label> | grant|revoke <a> <b>   (messages_verbs.rs)
//! vulpine messages send <label> <text> | inbox                                     (messages_client.rs: as a device)
//! vulpine version | --version                          this build's version (dispatch.rs)
//! vulpine help                                         the built-ins and the extensions found (dispatch.rs)
//! vulpine <word> [args…]     the extension vulpine-<word>: beside vulpine, the state root's bin, PATH
//! ```
//!
//! Exit codes: 0 pass, 1 findings, 64 usage, 2 I/O. An extension's code is its own; 126 an extension that did not
//! start, 127 a first-party command not installed here (or an extension's #! interpreter not there).

use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;

use vulpine_cli::check::{check, CheckOptions};
use vulpine_cli::{
    adopt, audio_verbs, best_effort, dispatch, env_help, ext_pack_gateway, ext_pack_verbs,
    gateway_verbs, mcp_serve, messages_client, messages_verbs, models_verbs, pack_verbs,
    tool_policy, tool_prune, tool_run, tool_verbs, voice_identity_verbs,
};

const USAGE: &str = "usage: vulpine tool check <dir> [--net] [--json] [--against <old tool.toml>]

  The tool.v1 conformance kit: the manifest's lint, its golden calls through the
  real handler, the slim declaration's and the guide's price, and with --against the semver bump
  the change needs. --json prints one report object.
  check runs the folder's own code, as you and not sandboxed: a cli tool's program, a pi_extension
  tool's module. Do not point it at a folder you have not read; vulpine tool verify <archive>
  checks a pack and runs nothing. Without --net a tool that declares the network skips its
  recorded calls; nothing stops one that does not declare it.
  A pi_extension tool runs through bun (VULPINE_BUN, else bun on PATH), with the TypeScript runner
  in the tool folder or in the repository around it; VULPINE_REPO names another checkout.
  Exit codes: 0 pass, 1 findings, 64 usage, 2 I/O.";

struct Args {
    dir: PathBuf,
    net: bool,
    json: bool,
    against: Option<PathBuf>,
}

fn parse(argv: &[String]) -> Result<Args, String> {
    let rest = match argv {
        [family, verb, rest @ ..] if family == "tool" && verb == "check" => rest,
        [family, ..] if family == "tool" => {
            return Err(
                "vulpine tool: the verbs are check, list, why, describe, doctor, index, run, enable, disable, adopt, prune, pack and verify"
                    .into(),
            )
        }
        _ => return Err("vulpine: name a command (vulpine help lists them)".into()),
    };
    let (mut dir, mut net, mut json, mut against) = (None, false, false, None);
    let mut only_paths = false;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            // After `--` every word is a path.
            path if only_paths => {
                if dir.replace(PathBuf::from(path)).is_some() {
                    return Err("one tool folder at a time".into());
                }
            }
            "--net" => net = true,
            "--json" => json = true,
            "--against" => {
                against = Some(PathBuf::from(
                    it.next().ok_or("--against needs a tool.toml")?,
                ))
            }
            "--" => only_paths = true,
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            path if dir.is_none() => dir = Some(PathBuf::from(path)),
            _ => return Err("one tool folder at a time".into()),
        }
    }
    let dir = dir.ok_or("name the tool folder")?;
    Ok(Args {
        dir,
        net,
        json,
        against,
    })
}

/// The words before `--`: what follows it is a text or a name, never a flag.
fn flags(argv: &[String]) -> impl Iterator<Item = &str> {
    argv.iter().map(String::as_str).take_while(|a| *a != "--")
}

fn asks_for_help(argv: &[String]) -> bool {
    flags(argv).any(|a| a == "--help" || a == "-h")
}

/// The kit's options from the process (`VULPINE_BUN`, `VULPINE_REPO`), shared by `check` and `pack`.
fn check_options() -> CheckOptions {
    CheckOptions {
        net: false,
        against: None,
        bun: std::env::var_os("VULPINE_BUN").map_or_else(|| PathBuf::from("bun"), PathBuf::from),
        repo_root: std::env::var_os("VULPINE_REPO").map(PathBuf::from),
    }
}

/// `vulpine <word>` for a word that is not a built-in becomes the extension
/// `vulpine-<word>`, with the rest of the words and the environment unchanged; its exit code is vulpine's.
fn dispatch_word(word: &str, rest: &[OsString], path_var: Option<OsString>) -> ExitCode {
    use std::os::unix::process::CommandExt;

    let search = dispatch::Search::from_process(path_var);
    match dispatch::resolve(word, &search) {
        dispatch::Resolved::Run(found) => {
            let error = std::process::Command::new(&found.program).args(rest).exec();
            let (text, code) = dispatch::exec_failure(&found.program, &error);
            eprintln!("{text}");
            ExitCode::from(code)
        }
        other => {
            let Some((text, code)) = dispatch::refusal(word, &other, &search) else {
                return ExitCode::from(64);
            };
            eprintln!("{text}");
            ExitCode::from(code)
        }
    }
}

/// The words that are answered before any family: the version, no words at all (the list of commands, as a usage
/// error), an unknown flag, and `vulpine audio` alone where no `vulpine-audio` is installed.
fn first_words(argv: &[String], search: impl Fn() -> dispatch::Search) -> Option<ExitCode> {
    let words: Vec<&str> = argv.iter().map(String::as_str).collect();
    let code = match words.as_slice() {
        ["--version" | "-V" | "version"] => best_effort::report(dispatch::VERSION, "", 0),
        ["version", ..] => best_effort::report("", "vulpine version takes no words\n", 64),
        [] => best_effort::report("", &dispatch::help_text(&search()), 64),
        ["audio"] if dispatch::resolve("audio", &search()) == dispatch::Resolved::NotInstalled => {
            best_effort::report("", &format!("{}\n", audio_verbs::USAGE), 64)
        }
        [flag, ..] if flag.starts_with('-') && !asks_for_help(argv) => {
            let text = format!("vulpine: unknown flag {flag}\nvulpine help lists the commands.\n");
            best_effort::report("", &text, 64)
        }
        _ => return None,
    };
    Some(ExitCode::from(code))
}

fn main() -> ExitCode {
    // A login item whose app was dragged to the Trash removes its registrations and exits.
    vulpine_trashed_bundle::reap_if_trashed();
    // The words as given (an extension gets them byte for byte) and as text for the built-ins.
    let raw: Vec<OsString> = std::env::args_os().skip(1).collect();
    let argv: Vec<String> = raw
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let path_var = std::env::var_os("PATH");
    if let Some(code) = first_words(&argv, || dispatch::Search::from_process(path_var.clone())) {
        return code;
    }
    // The stdio MCP door, gated behind --enable or VULPINE_MCP_DOOR=1.
    if argv.first().is_some_and(|f| f == "mcp") {
        let env = mcp_serve::McpEnv {
            path_var,
            tty: std::io::stdout().is_terminal(),
            policy: Some(tool_policy::default_policy_path()),
            mcp_door: std::env::var(mcp_serve::MCP_DOOR_ENV).ok(),
        };
        let out = mcp_serve::run(&argv[1..], &env);
        return ExitCode::from(best_effort::report(&out.stdout, &out.stderr, out.code));
    }
    // `vulpine audio spectrogram|cues|nle-export` over audio_views (device verbs stay on vulpine-audio).
    if argv.first().is_some_and(|f| f == "audio")
        && argv.get(1).is_some_and(|v| audio_verbs::is_verb(v))
    {
        let out = audio_verbs::run(&argv[1..]);
        return ExitCode::from(best_effort::report(&out.stdout, &out.stderr, out.code));
    }
    if let Some(word) = argv
        .first()
        .filter(|w| !w.starts_with('-') && !dispatch::is_builtin(w))
    {
        return dispatch_word(word, &raw[1..], path_var);
    }
    if argv.first().is_some_and(|f| f == "help") {
        print!(
            "{}",
            dispatch::help_text(&dispatch::Search::from_process(path_var))
        );
        return ExitCode::SUCCESS;
    }
    if asks_for_help(&argv) {
        println!(
            "{}\n{USAGE}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}\n\n{}",
            dispatch::help_text(&dispatch::Search::from_process(path_var)),
            tool_verbs::USAGE,
            tool_run::USAGE,
            mcp_serve::USAGE,
            tool_policy::USAGE,
            adopt::USAGE,
            tool_prune::USAGE,
            pack_verbs::USAGE,
            models_verbs::USAGE,
            gateway_verbs::VOICE_USAGE,
            voice_identity_verbs::USAGE,
            audio_verbs::USAGE,
            gateway_verbs::SETUP_USAGE,
            ext_pack_verbs::USAGE,
            ext_pack_gateway::USAGE,
            messages_verbs::USAGE,
            messages_client::USAGE,
            dispatch::USAGE,
            env_help::USAGE
        );
        return ExitCode::SUCCESS;
    }
    if argv.first().is_some_and(|f| f == "pack") {
        let env = ext_pack_verbs::PackEnv {
            tty: std::io::stdout().is_terminal(),
            // VULPINE_REPO, read once by check_options.
            repo: check_options().repo_root,
            admin_dir: None,
        };
        let out = ext_pack_verbs::run(&argv[1..], &env);
        return ExitCode::from(best_effort::report(&out.stdout, &out.stderr, out.code));
    }
    // The operator's message book, through the gateway's admin socket.
    if argv.first().is_some_and(|f| f == "messages") {
        // Send and inbox are this machine as a device, over the gateway's WebSocket.
        // `send ... --wav <file>` (or `--admin-dir`) sends as the gateway over the Admin socket.
        let tty = std::io::stdout().is_terminal();
        let admin_send = argv.get(1).is_some_and(|v| v == "send")
            && flags(&argv).any(|a| a == "--wav" || a == "--admin-dir");
        let out = if !admin_send
            && argv
                .get(1)
                .is_some_and(|verb| messages_client::is_client_verb(verb))
        {
            messages_client::run(&argv[1..], tty)
        } else {
            messages_verbs::run(&argv[1..], tty)
        };
        return ExitCode::from(best_effort::report(&out.stdout, &out.stderr, out.code));
    }
    // setup, cutoff and voice serve come with a Vulpine Gateway install: here they say so and exit 69.
    if argv.first().is_some_and(|f| f == "setup") {
        return gateway_verbs::setup(&argv[1..]);
    }
    if argv.first().is_some_and(|f| f == "cutoff") {
        return gateway_verbs::cutoff(&argv[1..]);
    }
    // `vulpine voice validate | cache-key | upgrade-persona` run here; `voice serve` is a gateway verb.
    if argv.first().is_some_and(|f| f == "voice") {
        if argv
            .get(1)
            .is_some_and(|v| voice_identity_verbs::is_verb(v))
        {
            let out = voice_identity_verbs::run(&argv[1..]);
            return ExitCode::from(best_effort::report(&out.stdout, &out.stderr, out.code));
        }
        return gateway_verbs::voice_serve(&argv[1..]);
    }
    if argv.first().is_some_and(|f| f == "models") {
        let env = models_verbs::ModelsEnv::from_process(
            std::io::stdout().is_terminal(),
            std::io::stderr().is_terminal(),
        );
        // Progress goes to stderr as it happens; the report after the run.
        let mut progress = best_effort::progress;
        let out = models_verbs::run(&argv[1..], &env, &mut progress);
        return ExitCode::from(best_effort::report(&out.stdout, &out.stderr, out.code));
    }
    if let [family, verb, ..] = argv.as_slice() {
        // `check --helper` asks a helper for its manifests instead of reading a tool folder.
        let helper = verb == "check" && flags(&argv).any(|a| a == "--helper");
        if family == "tool" && (verb != "check" || helper) {
            let env = tool_verbs::Env {
                path_var: path_var.clone(),
                tty: std::io::stdout().is_terminal(),
                policy: Some(tool_policy::default_policy_path()),
            };
            let out = if helper {
                adopt::check_helper_verb(&argv[2..], &env)
            } else if verb == "adopt" {
                adopt::adopt_verb(&argv[2..], &env)
            } else if verb == "prune" {
                tool_prune::prune_verb(&argv[2..], &env)
            } else if verb == "run" {
                tool_run::run_verb(&argv[2..], &env)
            } else if verb == "enable" || verb == "disable" {
                tool_policy::policy_verb(verb, &argv[2..], &env)
            } else if verb == "pack" || verb == "verify" {
                pack_verbs::run(verb, &argv[2..], &env, check_options())
            } else {
                tool_verbs::run(&argv[1..], &env)
            };
            // A closed pipe (`| head`) is not an error worth a panic.
            return ExitCode::from(best_effort::report(&out.stdout, &out.stderr, out.code));
        }
    }
    let args = match parse(&argv) {
        Ok(args) => args,
        Err(message) => {
            // `vulpine tool` alone is asking for the verbs, not for check's own flags.
            let usage = if argv.len() == 1 {
                tool_verbs::USAGE
            } else {
                USAGE
            };
            eprintln!("{message}\n{usage}");
            return ExitCode::from(64);
        }
    };
    let opts = CheckOptions {
        net: args.net,
        against: args.against,
        ..check_options()
    };
    match check(&args.dir, &opts) {
        Ok(report) => {
            if args.json {
                println!("{}", report.to_json());
            } else {
                print!("{}", report.to_text());
            }
            if report.ok() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("vulpine tool check: {}", e.0);
            ExitCode::from(2)
        }
    }
}
