//! The TUI's Rust twin: binds the gateway as kind codec, role
//! ui (text only: nothing captured, nothing played), prints the state rows
//! and the transcript as plain lines, and sends each line typed on stdin as a
//! turn. End of input quits. The owner receipt is kept under the vulpine
//! state root, so a restarted run resumes its owner.
//!
//! cargo run -p vulpine-gateway-client --example vulpine-client -- --gateway ws://127.0.0.1:8780

use std::collections::HashMap;
use std::process::ExitCode;

use tokio::io::{AsyncBufReadExt, BufReader};
use vulpine_client::protocol::ServerEvent;
use vulpine_client::{ClientConfig, ClientEvent, GatewayClient, SessionRequest};

const USAGE: &str = "usage: vulpine-client [--gateway <ws url>] [--agent <id>] [--workspace <path>] [--loadout <id>] [--persona <id>] [--client <name>]

Binds the gateway as kind codec, role ui and prints the state rows and the
transcript; each line typed on stdin is sent as a turn. End of input quits.

  --gateway   the gateway's WebSocket (ws://, or wss:// in a build with the
              rustls-tls feature); default ws://127.0.0.1:8780
              (the relay hop on this machine)
  --agent     the agent to bind (default operator)
  --workspace the Brain workspace on the gateway's host (default: none
              named, so the gateway's [frontend] default_workspace applies)
  --loadout   the loadout to bind (default: default)
  --persona   the persona to ask for (default: the gateway's)
  --client    the client name the Admin shows (default vulpine-client-rs);
              the owner receipt is kept in
              ~/.local/state/vulpine/clients/<client>/owner.json (0600)";

struct Args {
    gateway: String,
    agent: String,
    workspace: Option<String>,
    loadout: String,
    persona: Option<String>,
    client: String,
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
            "--agent" => "agent",
            "--workspace" => "workspace",
            "--loadout" => "loadout",
            "--persona" => "persona",
            "--client" => "client",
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
    let gateway = values
        .remove("gateway")
        .unwrap_or_else(|| "ws://127.0.0.1:8780".into());
    Ok(Some(Args {
        gateway,
        agent: values.remove("agent").unwrap_or_else(|| "operator".into()),
        workspace: values.remove("workspace"),
        loadout: values.remove("loadout").unwrap_or_else(|| "default".into()),
        persona: values.remove("persona"),
        client: values
            .remove("client")
            .unwrap_or_else(|| "vulpine-client-rs".into()),
    }))
}

fn word<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        Ok(other) => other.to_string(),
        Err(_) => "?".into(),
    }
}

/// One printed line per row the TUI shows; assistant text is held per turn
/// and printed whole when the turn completes.
fn print_event(event: ServerEvent, replies: &mut HashMap<String, String>) {
    match event {
        ServerEvent::SessionStarted {
            session_id,
            model,
            tools_bound,
            ..
        } => println!(
            "session: {session_id} model {} tools {}",
            model.unwrap_or_else(|| "-".into()),
            tools_bound.map_or("-".into(), |count| count.to_string())
        ),
        ServerEvent::SessionEnded => println!("session: ended"),
        ServerEvent::Phase { phase } => println!("phase: {}", word(&phase)),
        ServerEvent::Readiness {
            owner,
            state,
            reason,
            ..
        } => println!(
            "readiness: {} {}{}",
            word(&owner),
            word(&state),
            reason.map_or(String::new(), |reason| format!(" ({})", word(&reason)))
        ),
        ServerEvent::Presence {
            phase, brain_tool, ..
        } => println!(
            "presence: {}{}",
            word(&phase),
            brain_tool.map_or(String::new(), |tool| format!(" tool {tool}"))
        ),
        ServerEvent::State {
            presence,
            chips,
            mood_current,
            features,
            ..
        } => println!(
            "state: {} chips {} mood {} features {}",
            presence.map_or("off".into(), |presence| word(&presence.phase)),
            chips.len(),
            mood_current.unwrap_or_else(|| "-".into()),
            features.join(",")
        ),
        ServerEvent::UserTranscript {
            text, final_: true, ..
        } => println!("You: {text}"),
        ServerEvent::AssistantDelta { turn_id, delta } => {
            replies.entry(turn_id).or_default().push_str(&delta);
        }
        ServerEvent::TurnCompleted { turn_id } => {
            if let Some(text) = replies.remove(&turn_id) {
                println!("Fox: {}", text.trim());
            }
        }
        ServerEvent::BrainUiRequest {
            method,
            title,
            options,
            ..
        } => println!("ask ({method}): {title} [{}]", options.join(" | ")),
        ServerEvent::Error { code, message, .. } => println!("error: {code}: {message}"),
        _ => {}
    }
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
    let mut config = ClientConfig::ui(&args.gateway, &args.client);
    let mut session = SessionRequest::agent(&args.agent);
    session.workspace = args.workspace.clone();
    session.loadout = Some(args.loadout.clone());
    session.persona = args.persona.clone();
    config.session = Some(session);
    let config = match config.clone().persist_owner() {
        Ok(persisted) => persisted,
        Err(why) => {
            eprintln!("owner receipt kept in memory only: {why}");
            config
        }
    };
    let (client, mut streams) = match GatewayClient::spawn(config) {
        Ok(started) => started,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(2);
        }
    };
    println!("vulpine-client · {} · vigil/ui · text only", args.gateway);
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    let mut replies: HashMap<String, String> = HashMap::new();
    let mut input_open = true;
    loop {
        tokio::select! {
            event = streams.events.recv() => match event {
                None => break,
                Some(ClientEvent::Bound { resumed, features, .. }) => {
                    println!("bound ({}) features {}", if resumed { "resumed" } else { "fresh" }, features.join(","));
                    let _ = client.get_state();
                }
                Some(ClientEvent::Server(event)) => print_event(*event, &mut replies),
                Some(ClientEvent::Disconnected { reason }) => println!("disconnected: {reason:?}"),
                Some(ClientEvent::ReconnectScheduled { delay }) => println!("reconnecting in {:.1} s", delay.as_secs_f64()),
                Some(ClientEvent::OwnerResumeRefused { code }) => println!("resume refused ({code}); binding fresh"),
                Some(ClientEvent::OwnerHeld { code }) => println!("held: {code}"),
                Some(ClientEvent::Unreached { silent }) => println!("stopped dialing: nothing connected for {:.0} s", silent.as_secs_f64()),
                Some(ClientEvent::OwnerStoreFailed { error }) => println!("owner file: {error}"),
                Some(ClientEvent::Unknown { event_type, .. }) => println!("unknown event: {event_type}"),
                Some(ClientEvent::RouteWon { route_index, url_kind, .. }) => println!("route {route_index} won ({})", url_kind.as_str()),
                Some(ClientEvent::Connecting { .. } | ClientEvent::Probe { .. }) => {}
            },
            render = streams.renders.recv() => {
                if let Some(render) = render {
                    println!("render: {} {} {}", word(&render.kind), render.render_id, word(&render.status));
                }
            }
            _ = streams.pcm.recv() => {}
            line = stdin.next_line(), if input_open => match line {
                Ok(Some(line)) => {
                    let text = line.trim();
                    if !text.is_empty() {
                        if let Err(why) = client.say(text) {
                            println!("not sent: {why}");
                        }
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
