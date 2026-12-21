//! The additive client controls and members, and the wire constants every client reads, defined
//! once here and generated into TypeScript.
//!
//! / (ledgers 613, 632): an additive control is a client frame newer than protocol 5's core, sent only to a
//! gateway whose hello offers its feature: an older gateway would refuse it as an invalid control (`invalid_json`).
//! an additive MEMBER of a control is dropped by an older gateway, so a client sets it
//! only when its feature is offered. The Rust client (`vulpine_client`) and the TypeScript Client Core
//! (`libs/gateway/gateway-client-ts/src/offeredControls.ts`) both read these tables; neither keeps its own copy.
//!
//! [`render_wire_ts`] writes `libs/gateway/gateway-protocol-ts/src/wire.ts` (the versions and both tables), held equal by
//! `cargo test -p vulpine-protocol --test wire_ts_in_sync`; `VULPINE_BLESS_WIRE_TS=1` rewrites it. A new additive
//! control is one row here, then the bless.

use std::fmt::Write as _;

use crate::{ADMIN_PROTOCOL_VERSION, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION};

/// `(control type, gateway feature)` for every additive client control, in the order they were added.
pub const OFFERED_CONTROLS: &[(&str, &str)] = &[
    // what the skin did with a render.
    ("render_receipt", "render_receipt"),
    // one typed avatar action (`vulpine-glyphctl avatar`).
    ("avatar_action", "avatar_action"),
    // what the avatar rig draws now.
    ("rig_report", "rig_report"),
    // follow another session read-only.
    ("observe_session", "observe_session"),
    // the Glyph's own memory footprint.
    ("footprint_report", "footprint_report"),
    // what the skin did with one sent avatar action.
    ("avatar_receipt", "avatar_receipt"),
    // the rig's names, re-declared after bind.
    ("avatar_redeclare", "avatar_redeclare"),
    // an observer answers the observed session's dialog.
    // the lint found it unclassed; the gateway now offers it.
    ("observed_answer", "observed_answer"),
    // the live sessions as one event, for any bound role.
    ("list_sessions", "list_sessions"),
    // the sidecar window's health, for the Admin's Live sessions row.
    ("sidecar_report", "sidecar_report"),
    // each media route's generation and lifecycle, for the Admin's Live sessions row.
    ("media_route_report", "media_route_report"),
    // the ScreenContext presence feed (the front app), attached to each brain turn.
    ("screen_context_report", "screen_context_report"),
    // the skin's motion-plan switch (the decision model's face or gesture per reply).
    ("motion_plan_switch", "motion_plan_switch"),
    // a resumed satellite asks for the reply it missed.
    ("resume_playback", "resume_playback"),
    // the phone holds the reply so far; the ring keeps only what a wake would bring back.
    ("playback_received", "playback_received"),
    // (docs/contracts/file.v1.md): a shown file's bytes by its hash (the conversation window's file pane).
    ("file_fetch", "file_fetch"),
    // a frontend's scanner names the operator's room (the puck's BLE, read by its bridge).
    ("presence_observation", "presence_observation"),
    // a tapped chip (the missed-address offer runs its kept words as a turn).
    ("chip_tap", "chip_tap"),
    // the phone's Push to Talk wake token, for the held-reply wake.
    ("wake_token", "wake_token"),
    // the phone's answer to a live-link announce (`announce_ready`).
    ("announce_taken", "announce_link"),
    // a tapped answer to a Needs-you row (`needs_you`).
    ("needs_you_answer", "needs_you"),
    // a phone's signed registration for the wake relay, for the gateway to carry.
    ("wake_relay", "wake_relay"),
    // the frontend's audio device (class, path, voice processing), for its device profile.
    ("device_audio_report", "device_audio_report"),
    // the Glyph's Control+fn talk hold (arm on press, commit on release).
    ("talk_hold", "talk_hold"),
    // a message for another paired device, and the recipient's ack of one.
    ("peer_message_send", "peer_messages"),
    ("peer_message_ack", "peer_messages"),
    // client-owned STT transcript when STT slot ownership was negotiated at hello.
    ("client_stt", "client_speech_slots"),
    // queue a message for the running brain turn, and clear the queue.
    ("queue_steer", "steer_queue"),
    ("queue_clear", "steer_queue"),
];

/// `(control type.member, gateway feature)` for every additive member of a control, in the order they were added.
pub const OFFERED_FIELDS: &[(&str, &str)] = &[
    // the ask's id, echoed on `live_sessions`.
    ("list_sessions.request_id", "list_sessions_request_id"),
    // (docs/contracts/capture.v1.md): a capture on a typed turn.
    ("text_utterance.capture", "capture_attachment"),
];

/// Where [`render_wire_ts`]'s output is checked in, relative to this crate's folder: the TypeScript twin sits beside
/// it in libs/gateway, the same way the bindings' `TS_RS_EXPORT_DIR` is spelled.
pub const WIRE_TS_PATH: &str = "../gateway-protocol-ts/src/wire.ts";

/// A TypeScript object key: bare when it is an identifier, else single-quoted.
fn ts_key(key: &str) -> String {
    let identifier = key
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if identifier {
        key.to_owned()
    } else {
        format!("'{key}'")
    }
}

fn ts_table(out: &mut String, name: &str, rows: &[(&str, &str)]) {
    let _infallible = writeln!(
        out,
        "export const {name}: Readonly<Record<string, string>> = Object.freeze({{"
    );
    for (key, feature) in rows {
        let _infallible = writeln!(out, "  {}: '{feature}',", ts_key(key));
    }
    out.push_str("});\n");
}

/// `libs/gateway/gateway-protocol-ts/src/wire.ts`'s bytes: the protocol versions and the offered tables, as TypeScript values.
pub fn render_wire_ts() -> String {
    let mut out = String::new();
    out.push_str(
        "// Generated from libs/gateway/gateway-protocol/src/offered.rs (DX7). Never hand-edited: change the Rust, then\n\
         // VULPINE_BLESS_WIRE_TS=1 cargo test -p vulpine-protocol --test wire_ts_in_sync\n\
         // It imports nothing, so plain Node (the satellite bridge) loads it as well as a bundler.\n\n",
    );
    let _infallible = writeln!(
        out,
        "/** Protocol {PROTOCOL_VERSION} retains optional features and requires owner/mode receipts. */\n\
         export const PROTOCOL_VERSION = {PROTOCOL_VERSION} as const;\n\
         /** Feature negotiation cannot waive mandatory protocol-{MIN_PROTOCOL_VERSION} owner/mode validation. */\n\
         export const MIN_PROTOCOL_VERSION = {MIN_PROTOCOL_VERSION} as const;\n\
         /** The Admin socket's own version (owner-only). */\n\
         export const ADMIN_PROTOCOL_VERSION = {ADMIN_PROTOCOL_VERSION} as const;\n"
    );
    out.push_str(
        "/** The additive client controls and the gateway feature (in its hello's `features`) that says it reads each:\n \
         * to a gateway that did not offer the feature the control is never sent. */\n",
    );
    ts_table(&mut out, "OFFERED_CONTROLS", OFFERED_CONTROLS);
    out.push_str(
        "\n/** The additive members of a control, keyed `control.member`, and the gateway feature that says it reads\n \
         * each: an older gateway drops the member, so it is set only when the feature is offered. */\n",
    );
    ts_table(&mut out, "OFFERED_FIELDS", OFFERED_FIELDS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_names_a_snake_case_control_and_feature_once() {
        let snake =
            |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c == '_');
        let mut seen = std::collections::BTreeSet::new();
        for (control, feature) in OFFERED_CONTROLS {
            assert!(snake(control) && snake(feature), "{control}");
            assert!(seen.insert(*control), "{control} twice");
        }
        for (field, feature) in OFFERED_FIELDS {
            let (owner, member) = field.split_once('.').expect("control.member");
            assert!(snake(owner) && snake(member) && snake(feature), "{field}");
            assert!(seen.insert(*field), "{field} twice");
        }
    }

    #[test]
    fn the_typescript_quotes_only_keys_that_need_it() {
        assert_eq!(ts_key("chip_tap"), "chip_tap");
        assert_eq!(ts_key("text_utterance.capture"), "'text_utterance.capture'");
        let ts = render_wire_ts();
        assert!(ts.contains("export const PROTOCOL_VERSION = 5 as const;"));
        assert!(ts.contains("  'list_sessions.request_id': 'list_sessions_request_id',\n"));
        assert!(ts.contains("  chip_tap: 'chip_tap',\n"));
        assert!(!ts.contains("import "));
    }
}
