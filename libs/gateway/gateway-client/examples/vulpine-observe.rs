//! Follow another live session from a phone shell (
//! observe-session mode). Binds the gateway as kind codec, role
//! ui (text only: nothing captured, nothing played, no session of its own),
//! asks to observe once per bind, and prints the observed session's
//! transcript, reply and dialogs as marked lines (`◦ You`, `◦ Fox`, `◦ ask`).
//!
//! With `--answer-as <client>` a line typed on stdin while a dialog is open
//! answers it as the observed session's owner: the receipt
//! is read from that client's owner file under the vulpine state root (a Rust
//! shell of the same user that persists its owner; the file must be 0600).
//! Without it a typed line is not sent. End of input quits.
//!
//! cargo run -p vulpine-gateway-client --example vulpine-observe -- --gateway ws://127.0.0.1:8780

use std::collections::HashMap;
use std::process::ExitCode;

use tokio::io::{AsyncBufReadExt, BufReader};
use vulpine_client::protocol::ClientOwnerReceipt;
use vulpine_client::{ClientConfig, GatewayClient, ObserveFollow, OwnerStore};

const USAGE: &str = "usage: vulpine-observe [--gateway <ws url>] [--session <id>] [--client <name>] [--answer-as <client>]

Binds the gateway as kind codec, role ui and follows another live session
read-only: its transcript, reply text and dialogs, as marked lines.

  --gateway    the gateway's WebSocket (ws://, or wss:// in a build with the
               rustls-tls feature); default ws://127.0.0.1:8780
  --session    the session id to follow (the Admin's Live sessions card names
               them); default: the sole live session that is not a ui
  --client     the client name the Admin shows (default vulpine-observe-rs)
  --answer-as  answer the observed dialog as the owner kept in
               ~/.local/state/vulpine/clients/<client>/owner.json (0600):
               a line typed while a dialog is open is the answer";

struct Args {
    gateway: String,
    session: Option<String>,
    client: String,
    answer_as: Option<String>,
}

fn parse_args(argv: &[String]) -> Result<Option<Args>, String> {
    let mut values: HashMap<&str, String> = HashMap::new();
    let mut index = 0;
    while index < argv.len() {
        let arg = argv[index].as_str();
        if arg == "--help" || arg == "-h" {
            return Ok(None);
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (arg, None),
        };
        let key = match name {
            "--gateway" => "gateway",
            "--session" => "session",
            "--client" => "client",
            "--answer-as" => "answer_as",
            _ => return Err(format!("unknown argument: {arg}")),
        };
        let value = match inline {
            Some(value) => value,
            None => {
                index += 1;
                argv.get(index).cloned().unwrap_or_default()
            }
        };
        if value.is_empty() {
            return Err(format!("{name} needs a value"));
        }
        values.insert(key, value);
        index += 1;
    }
    if values.get("session").is_some_and(|id| id.len() > 64) {
        return Err("--session: 1 to 64 characters".into());
    }
    Ok(Some(Args {
        gateway: values
            .remove("gateway")
            .unwrap_or_else(|| "ws://127.0.0.1:8780".into()),
        session: values.remove("session"),
        client: values
            .remove("client")
            .unwrap_or_else(|| "vulpine-observe-rs".into()),
        answer_as: values.remove("answer_as"),
    }))
}

/// The observed session's owner, from another client's owner file.
fn answer_owner(client: &str, gateway: &str) -> Result<ClientOwnerReceipt, String> {
    let store = OwnerStore::for_client(client).map_err(|why| why.to_string())?;
    store
        .load(gateway)
        .map_err(|why| why.to_string())?
        .ok_or_else(|| format!("no owner receipt for {gateway} in {client}'s owner file"))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse_args(&argv) {
        Ok(Some(args)) => args,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(why) => {
            eprintln!("{why}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let owner = match args.answer_as.as_deref() {
        None => None,
        Some(client) => match answer_owner(client, &args.gateway) {
            Ok(owner) => Some(owner),
            Err(why) => {
                eprintln!("--answer-as {client}: {why}");
                return ExitCode::from(2);
            }
        },
    };
    let config = ClientConfig::ui(&args.gateway, &args.client);
    let (client, mut streams) = match GatewayClient::spawn(config) {
        Ok(started) => started,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(2);
        }
    };
    println!(
        "vulpine-observe · {} · vigil/ui · observing {}{}",
        args.gateway,
        args.session.as_deref().unwrap_or("the voice session"),
        if owner.is_some() { " · answering" } else { "" }
    );
    let mut follow = ObserveFollow::new(args.session.clone());
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let mut input_open = true;
    loop {
        tokio::select! {
            event = streams.events.recv() => {
                let Some(event) = event else { break };
                let step = follow.on_event(&event);
                for line in step.lines {
                    println!("{line}");
                }
                if let Some(wanted) = step.ask {
                    if let Err(why) = client.observe(wanted) {
                        println!("observe: not sent ({why})");
                    }
                }
            }
            _ = streams.renders.recv() => {}
            _ = streams.pcm.recv() => {}
            line = stdin.next_line(), if input_open => match line {
                Ok(Some(line)) => {
                    let text = line.trim();
                    match (follow.answer_target(), owner.as_ref()) {
                        _ if text.is_empty() => {}
                        (Some(session), Some(owner)) => {
                            if let Err(why) = client.answer_observed(session, text, owner) {
                                println!("answer: not sent ({why})");
                            }
                        }
                        (_, None) => println!("answer: not sent (run with --answer-as <client>)"),
                        (None, _) => println!("answer: no dialog is open on the observed session"),
                    }
                }
                _ => {
                    input_open = false;
                    let _ = client.shutdown();
                }
            },
        }
    }
    ExitCode::SUCCESS
}
