//! The live sessions with their role and kind, so a phone (a role `ui` client) picks a session id for `--observe=<id>`
//! when two voice sessions are live (the gateway's `observe_ambiguous` refusal). A projection of the presentation
//! snapshot: one row per connection that bound a session, the observable ones (a session whose frontend is not a `ui`)
//! first. Words and ids only.
//!
//! One decision, two readers: the Admin's "Live sessions" card (over the owner socket) and the gateway's
//! `live_sessions` door verb (`vulpine-glyphctl sessions`, over a frontend's ws), so the list a phone reads and the one
//! the Admin shows never disagree.

use vulpine_protocol::{AdminPresentationPhase, AdminPresentationSnapshot, FrontendRole};

pub use vulpine_protocol::AdminVoiceLiveSession as LiveSession;

/// The rows, observable sessions first, each group by session id.
pub fn live_sessions(snapshot: &AdminPresentationSnapshot) -> Vec<LiveSession> {
    let mut rows: Vec<LiveSession> = snapshot
        .sessions
        .iter()
        .filter(|s| s.phase != AdminPresentationPhase::Disconnected)
        .filter_map(|s| {
            let session_id = s.session_id.clone().filter(|id| !id.is_empty())?;
            Some(LiveSession {
                session_id,
                connection_id: s.connection_id.clone(),
                role: s.role,
                kind: s.kind,
                text_only: s.text_only.unwrap_or(false),
                observing: s.observing.clone(),
                phase: s.phase,
                observable: s.role != Some(FrontendRole::Ui),
                // A word newer than this build reads `other`.
                client: s.client.as_deref().map(|word| {
                    crate::bounds::caps::presentation::known_client_word(word).to_string()
                }),
                room: s.room.clone(),
                started_at_ms: s.started_at_ms,
                observe_refusals: s.observe_refusals.clone(),
                sidecar: s.sidecar.clone(),
                media_routes: s.media_routes.clone(),
                device_audio: s.device_audio.clone(),
                screen_context: s.screen_context.clone(),
                capture: s.capture.clone(),
                link: s.link.clone(),
                model: s.model.clone(),
                reach: s.reach.clone(),
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        (!a.observable, &a.session_id, &a.connection_id).cmp(&(
            !b.observable,
            &b.session_id,
            &b.connection_id,
        ))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vulpine_protocol::{AdminScreenContext, FrontendKind};

    fn session(
        id: Option<&str>,
        connection: &str,
        role: Option<&str>,
        phase: &str,
    ) -> serde_json::Value {
        json!({
            "interaction_mode": null, "connection_id": connection, "session_id": id,
            "observation_generation": "1", "agent_id": null, "persona_id": null,
            "voice_profile_id": null, "voice_profile_label": null, "voice_source": null,
            "voice_selection_locked": null, "visual_theme": null, "speech_owner": "none",
            "phase": phase, "input_active": null, "output_active": null,
            "avatar_actions": [], "reduced_motion": null, "listener_state": "unknown",
            "persistent_error": null, "role": role, "kind": role.map(|_| "overlay"),
            "text_only": role.map(|r| r == "ui"),
        })
    }

    /// The row carries the hello's reach as the gateway kept it; an older gateway's row has
    /// none.
    #[test]
    fn a_row_carries_the_reach_the_hello_named() {
        let mut laptop = session(Some("s-laptop"), "c1", Some("full"), "idle");
        laptop["reach"] =
            json!({"route": "iroh", "via": "direct", "rtt_ms": 41, "from": "the desk Mac"});
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": [laptop, session(Some("s-old"), "c2", Some("full"), "idle")],
        }))
        .unwrap();
        let rows = live_sessions(&snapshot);
        let reach = rows[0].reach.as_ref().expect("reach");
        assert_eq!(
            (reach.route.as_str(), reach.via.as_deref(), reach.rtt_ms),
            ("iroh", Some("direct"), Some(41))
        );
        assert_eq!(reach.from.as_deref(), Some("the desk Mac"));
        assert_eq!(rows[1].reach, None);
        assert!(serde_json::to_value(&rows[1])
            .unwrap()
            .get("reach")
            .is_none());
    }

    #[test]
    fn the_list_names_observable_sessions_first_with_role_and_kind() {
        let mut phone = session(Some("s-phone"), "c3", Some("ui"), "idle");
        phone["observing"] = json!("s-glyph");
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": [
                phone,
                session(Some("s-glyph"), "c1", Some("full"), "listening"),
                session(Some("s-codec"), "c2", None, "idle"),
                session(None, "c4", Some("full"), "idle"),
                session(Some("s-gone"), "c5", Some("full"), "disconnected"),
            ],
        }))
        .unwrap();
        let rows = live_sessions(&snapshot);
        let ids: Vec<&str> = rows.iter().map(|r| r.session_id.as_str()).collect();
        assert_eq!(ids, ["s-codec", "s-glyph", "s-phone"]);
        assert!(rows[0].observable && rows[1].observable && !rows[2].observable);
        assert_eq!(rows[1].role, Some(FrontendRole::Full));
        assert_eq!(rows[1].kind, Some(FrontendKind::Overlay));
        assert_eq!(rows[2].observing.as_deref(), Some("s-glyph"));
        assert!(rows[2].text_only);
        let wire = serde_json::to_value(&rows[2]).unwrap();
        assert_eq!(wire["role"], "ui");
        assert_eq!(wire["phase"], "idle");
        // The door verb's rows read back as the same type (vulpine-glyphctl and a phone parse them).
        let back: LiveSession = serde_json::from_value(wire).unwrap();
        assert_eq!(back, rows[2]);
    }

    /// A row carries the client word, the room, the start and an observer's
    /// refused asks; an older gateway's row (none of them) still reads, and writes none.
    #[test]
    fn a_row_carries_the_client_room_start_and_observe_refusals() {
        let mut glyph = session(Some("s-glyph"), "c1", Some("full"), "listening");
        glyph["client"] = json!("glyph");
        glyph["room"] = json!("office");
        glyph["started_at_ms"] = json!(1_792_300_000_000_u64);
        let mut window = session(Some("s-window"), "c2", Some("ui"), "idle");
        window["client"] = json!("convo");
        window["observe_refusals"] =
            json!({"count": 55, "last_code": "observe_ambiguous", "last_at_ms": 7});
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": [glyph, window],
        }))
        .unwrap();
        let rows = live_sessions(&snapshot);
        assert_eq!(rows[0].client.as_deref(), Some("glyph"));
        assert_eq!(rows[0].room.as_deref(), Some("office"));
        assert_eq!(rows[0].started_at_ms, Some(1_792_300_000_000));
        assert_eq!(rows[0].observe_refusals, None);
        let refusals = rows[1].observe_refusals.as_ref().expect("counted");
        assert_eq!(
            (refusals.count, refusals.last_code.as_str()),
            (55, "observe_ambiguous")
        );
        let old: LiveSession = serde_json::from_value(json!({
            "session_id": "s", "connection_id": "c", "role": "full", "kind": "overlay",
            "text_only": false, "observing": null, "phase": "idle", "observable": true,
        }))
        .unwrap();
        assert_eq!(
            (old.client, old.room, old.started_at_ms),
            (None, None, None)
        );
        let wire = serde_json::to_value(&rows[0]).unwrap();
        assert!(wire.get("observe_refusals").is_none(), "{wire}");
    }

    /// A conversation window's row names its
    /// toolkit. `convo-gpui` reads back `convo-gpui` and the frozen freya fallback `convo-freya`
    /// (the owner can tell which one observes); any other conversation-window name stays `convo`. The
    /// Admin's validator takes all three, and the row carries the word as the gateway wrote it.
    #[test]
    fn a_conversation_window_row_names_its_toolkit() {
        use crate::bounds::caps::presentation::{client_word, CLIENT_WORDS};
        use vulpine_protocol::AdminResponse;
        let mut rows = vec![session(Some("s-glyph"), "c1", Some("full"), "listening")];
        rows[0]["client"] = json!(client_word("classic-glyph"));
        for (n, hello) in ["convo-gpui", "convo-freya", "vulpine-convo-probe"]
            .iter()
            .enumerate()
        {
            let mut window = session(
                Some(&format!("s-w{n}")),
                &format!("c{n}w"),
                Some("ui"),
                "idle",
            );
            window["observing"] = json!("s-glyph");
            window["client"] = json!(client_word(hello));
            rows.push(window);
        }
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": rows,
        }))
        .unwrap();
        crate::bounds::validate_admin_response(&AdminResponse::Presentation {
            presentation: snapshot.clone(),
        })
        .expect("the Admin takes the conversation windows' words");
        let listed = live_sessions(&snapshot);
        let words: Vec<Option<&str>> = listed.iter().map(|row| row.client.as_deref()).collect();
        assert_eq!(
            words,
            [
                Some("glyph"),
                Some("convo-gpui"),
                Some("convo-freya"),
                Some("convo")
            ]
        );
        for word in ["convo-gpui", "convo-freya", "convo"] {
            assert!(CLIENT_WORDS.contains(&word), "{word}");
        }
    }

    /// A client word newer than this build keeps the
    /// snapshot and reads `other`, so a new word no longer makes the gateway and the Admin roll
    /// together. A value that is not a word (capitals, spaces, over 32 bytes) still refuses it.
    #[test]
    fn a_newer_client_word_reads_other_and_the_snapshot_is_kept() {
        use vulpine_protocol::AdminResponse;
        let mut window = session(Some("s-window"), "c2", Some("ui"), "idle");
        window["client"] = json!("convo-skia");
        let mut glyph = session(Some("s-glyph"), "c1", Some("full"), "listening");
        glyph["client"] = json!("glyph");
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": [glyph, window],
        }))
        .unwrap();
        let response = |presentation| AdminResponse::Presentation { presentation };
        crate::bounds::validate_admin_response(&response(snapshot.clone()))
            .expect("a newer client word keeps the snapshot");
        let words: Vec<Option<String>> = live_sessions(&snapshot)
            .into_iter()
            .map(|row| row.client)
            .collect();
        assert_eq!(words, [Some("glyph".into()), Some("other".into())]);
        for odd in ["Convo Skia", "convo/skia", "", &"x".repeat(33)] {
            let mut bad = snapshot.clone();
            bad.sessions[1].client = Some(odd.to_string());
            assert!(
                crate::bounds::validate_admin_response(&response(bad)).is_err(),
                "{odd:?}"
            );
        }
    }

    /// The Glyph's row carries its conversation window's health as the
    /// Glyph last reported it (`gave_up`: the Admin's "conversation window stopped"); the
    /// validator takes it, a state word newer than this build keeps the snapshot, and a name
    /// that is not a word or restarts past the limit refuse it. An older gateway's row has none.
    #[test]
    fn the_glyph_row_carries_its_sidecar_and_a_newer_state_keeps_the_snapshot() {
        use vulpine_protocol::{AdminResponse, AdminSidecarState};
        let mut glyph = session(Some("s-glyph"), "c1", Some("full"), "listening");
        glyph["client"] = json!("glyph");
        glyph["sidecar"] = json!({"name": "convo-gpui", "state": "gave_up", "restarts": 2,
            "restart_limit": 2, "reported_at_ms": 1_792_300_000_000_u64});
        let mut window = session(Some("s-window"), "c2", Some("ui"), "idle");
        window["observing"] = json!("s-glyph");
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": [glyph, window],
        }))
        .unwrap();
        let response = |presentation| AdminResponse::Presentation { presentation };
        crate::bounds::validate_admin_response(&response(snapshot.clone()))
            .expect("the Admin takes the sidecar");
        let rows = live_sessions(&snapshot);
        let sidecar = rows[0].sidecar.as_ref().expect("the Glyph's window");
        assert_eq!(
            (sidecar.name.as_str(), sidecar.state, sidecar.restarts),
            ("convo-gpui", AdminSidecarState::GaveUp, 2)
        );
        assert_eq!(rows[1].sidecar, None);
        let wire = serde_json::to_value(&rows[0]).unwrap();
        assert_eq!(wire["sidecar"]["state"], "gave_up");
        assert!(serde_json::to_value(&rows[1])
            .unwrap()
            .get("sidecar")
            .is_none());

        let mut newer = serde_json::to_value(&snapshot).unwrap();
        newer["sessions"][0]["sidecar"]["state"] = json!("paused");
        let newer: AdminPresentationSnapshot = serde_json::from_value(newer).unwrap();
        crate::bounds::validate_admin_response(&response(newer.clone()))
            .expect("a newer sidecar state keeps the snapshot");
        assert_eq!(
            live_sessions(&newer)[0].sidecar.as_ref().unwrap().state,
            AdminSidecarState::Unknown
        );

        for (name, restarts, limit) in [
            ("Convo GPUI", 0, 2),
            ("convo-gpui", 3, 2),
            ("convo-gpui", 0, 17),
        ] {
            let mut bad = snapshot.clone();
            let sidecar = bad.sessions[0].sidecar.as_mut().unwrap();
            sidecar.name = name.to_string();
            sidecar.restarts = restarts;
            sidecar.restart_limit = limit;
            assert!(
                crate::bounds::validate_admin_response(&response(bad)).is_err(),
                "{name:?} {restarts} {limit}"
            );
        }
    }

    /// The Glyph's row carries its microphone's generation and lifecycle state
    /// as the Glyph last reported it; the validator takes it, a word newer than this build keeps
    /// the snapshot, and a generation of 0, an empty list, a route twice or too many refuse it.
    #[test]
    fn the_glyph_row_carries_its_media_routes_and_a_newer_word_keeps_the_snapshot() {
        use vulpine_protocol::{AdminMediaRouteKind, AdminMediaRouteState, AdminResponse};
        let mut glyph = session(Some("s-glyph"), "c1", Some("full"), "listening");
        glyph["client"] = json!("glyph");
        glyph["media_routes"] = json!([{"route": "microphone", "generation": 3,
            "state": "active", "selection": "chosen", "reported_at_ms": 1_792_300_000_000_u64}]);
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": [glyph, session(Some("s-codec"), "c2", Some("full"), "idle")],
        }))
        .unwrap();
        let response = |presentation| AdminResponse::Presentation { presentation };
        crate::bounds::validate_admin_response(&response(snapshot.clone()))
            .expect("the Admin takes the media routes");
        let rows = live_sessions(&snapshot);
        let glyph_row = rows.iter().find(|row| row.session_id == "s-glyph").unwrap();
        let routes = glyph_row.media_routes.as_ref().expect("the Glyph's routes");
        assert_eq!(
            (routes[0].route, routes[0].generation, routes[0].state),
            (
                AdminMediaRouteKind::Microphone,
                3,
                AdminMediaRouteState::Active
            )
        );
        let codec = rows.iter().find(|row| row.session_id == "s-codec").unwrap();
        assert_eq!(codec.media_routes, None);
        assert!(serde_json::to_value(codec)
            .unwrap()
            .get("media_routes")
            .is_none());

        let mut newer = serde_json::to_value(&snapshot).unwrap();
        newer["sessions"][0]["media_routes"][0]["state"] = json!("muted");
        newer["sessions"][0]["media_routes"]
            .as_array_mut()
            .unwrap()
            .push(
                json!({"route": "camera", "generation": 1, "state": "active",
                "selection": "default", "reported_at_ms": 9}),
            );
        let newer: AdminPresentationSnapshot = serde_json::from_value(newer).unwrap();
        crate::bounds::validate_admin_response(&response(newer))
            .expect("a newer route or state word keeps the snapshot");

        let route = snapshot.sessions[0].media_routes.as_ref().unwrap()[0].clone();
        let bad_lists: [Vec<vulpine_protocol::AdminMediaRoute>; 5] = [
            vec![],
            vec![vulpine_protocol::AdminMediaRoute {
                generation: 0,
                ..route.clone()
            }],
            vec![vulpine_protocol::AdminMediaRoute {
                reported_at_ms: 0,
                ..route.clone()
            }],
            vec![route.clone(), route.clone()],
            vec![
                vulpine_protocol::AdminMediaRoute {
                    route: AdminMediaRouteKind::Unknown,
                    ..route.clone()
                };
                5
            ],
        ];
        for routes in bad_lists {
            let mut bad = snapshot.clone();
            bad.sessions[0].media_routes = Some(routes.clone());
            assert!(
                crate::bounds::validate_admin_response(&response(bad)).is_err(),
                "{routes:?}"
            );
        }
    }

    /// The Glyph's row carries the front app its last
    /// brain turn was told (the presence feed); the validator takes it, a
    /// category newer than this build keeps the snapshot, and a bundle id
    /// that is not reverse-DNS (a title), an idle past 30 days or a zero
    /// time refuse it.
    #[test]
    fn the_glyph_row_carries_its_last_attached_screen_context() {
        use vulpine_protocol::{AdminResponse, AdminScreenCategory};
        let mut glyph = session(Some("s-glyph"), "c1", Some("full"), "listening");
        glyph["client"] = json!("glyph");
        glyph["screen_context"] = json!({"bundle_id": "com.mitchellh.ghostty",
            "category": "terminal", "idle_s": 4, "attached_at_ms": 1_792_300_000_000_u64});
        let snapshot: AdminPresentationSnapshot = serde_json::from_value(json!({
            "protocol_version": vulpine_protocol::ADMIN_PROTOCOL_VERSION,
            "observation_generation": "4",
            "omitted_connections": "0",
            "sessions": [glyph, session(Some("s-codec"), "c2", Some("full"), "idle")],
        }))
        .unwrap();
        let response = |presentation| AdminResponse::Presentation { presentation };
        crate::bounds::validate_admin_response(&response(snapshot.clone()))
            .expect("the Admin takes the screen context");
        let rows = live_sessions(&snapshot);
        let glyph_row = rows.iter().find(|row| row.session_id == "s-glyph").unwrap();
        let context = glyph_row
            .screen_context
            .as_ref()
            .expect("the Glyph's context");
        assert_eq!(
            (
                context.bundle_id.as_deref(),
                context.category,
                context.idle_s
            ),
            (
                Some("com.mitchellh.ghostty"),
                AdminScreenCategory::Terminal,
                4
            )
        );
        let codec = rows.iter().find(|row| row.session_id == "s-codec").unwrap();
        assert!(serde_json::to_value(codec)
            .unwrap()
            .get("screen_context")
            .is_none());

        let mut newer = serde_json::to_value(&snapshot).unwrap();
        newer["sessions"][0]["screen_context"]["category"] = json!("design");
        let newer: AdminPresentationSnapshot = serde_json::from_value(newer).unwrap();
        crate::bounds::validate_admin_response(&response(newer))
            .expect("a newer category word keeps the snapshot");

        let kept = snapshot.sessions[0].screen_context.clone().unwrap();
        for bad_context in [
            AdminScreenContext {
                bundle_id: Some("Inbox — Mail".into()),
                ..kept.clone()
            },
            AdminScreenContext {
                bundle_id: Some(String::new()),
                ..kept.clone()
            },
            AdminScreenContext {
                idle_s: 31 * 24 * 3600,
                ..kept.clone()
            },
            AdminScreenContext {
                attached_at_ms: 0,
                ..kept.clone()
            },
        ] {
            let mut bad = snapshot.clone();
            bad.sessions[0].screen_context = Some(bad_context.clone());
            assert!(
                crate::bounds::validate_admin_response(&response(bad)).is_err(),
                "{bad_context:?}"
            );
        }
    }

    #[test]
    fn a_client_that_only_holds_the_letters_of_a_word_is_other() {
        use crate::bounds::caps::presentation::client_word;
        for (client, word) in [
            ("vulpine-tui", "tui"),
            ("vulpine_tui 0.3", "tui"),
            ("TUI", "tui"),
            ("intuition", "other"),
            ("opus-codecs-lab", "other"),
        ] {
            assert_eq!(client_word(client), word, "{client}");
        }
    }
}
