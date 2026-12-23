//! The plain caps the validator reads, one inline module per gateway module that shares them.

pub mod background_work {
    /// A continuity id: 1 to 200 bytes, no surrounding space, no control character (the
    /// gateway's `validate_continuity_id` and the Admin memo target's rule).
    pub fn continuity_id_is_valid(continuity_id: &str) -> bool {
        !(continuity_id.is_empty()
            || continuity_id.len() > 200
            || continuity_id.trim() != continuity_id
            || continuity_id.chars().any(char::is_control))
    }
}

pub mod presentation {
    /// A client's `stt_source` is one closed word (1–32 bytes of
    /// `a-z`, `0-9`, `_`, `-`; `browser` today). The gateway records any other
    /// value as its `OTHER_STT_SOURCE` so client text never reaches a trace row or
    /// the Admin wire, and the Admin validator refuses a row that breaks the rule.
    pub fn is_closed_stt_source(source: &str) -> bool {
        is_word_shape(source)
    }

    /// The shape every closed gateway word keeps, 1 to 32 bytes of `a-z`,
    /// `0-9`, `_` and `-`. A value of this shape carries no prose and no path, so a reader may
    /// keep one newer than its build (and read it as `other`); anything else is refused.
    pub fn is_word_shape(word: &str) -> bool {
        (1..=32).contains(&word.len())
            && word
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    }

    // Four health components per row plus Gateway-owned components fit the
    // health bound (`health::MAX_HEALTH_COMPONENTS`, 96). Overflow is explicit, never eviction.
    pub const MAX_PRESENTATION_CONNECTIONS: usize = 12;

    /// The closed words a frontend's hello `client` becomes on
    /// its Admin row and in an observe refusal's candidates. The hello's string is
    /// the client's own text, so it never reaches the wire as sent. The
    /// conversation window names its toolkit, `convo-gpui` or `convo-freya`. A reader keeps a
    /// word newer than its build and reads it as `other` ([`known_client_word`]), so a
    /// new word no longer makes the gateway and the Admin roll together.
    pub const CLIENT_WORDS: [&str; 8] = [
        "glyph",
        "vigil",
        "convo-gpui",
        "convo-freya",
        "convo",
        "satellite",
        "tui",
        "other",
    ];

    /// Legacy-id: Vigil's pre-rename name, read for one release.
    const LEGACY_VIGIL: &str = "codec";

    /// The hello's `client` as one closed word: `classic-glyph` is the Glyph,
    /// `vulpine-vigil-ui` is Vigil, a
    /// name with `vigil`, `convo`, `satellite` / `stackchan` in it or with `tui` as a
    /// word of it is that one, and anything else is `other`. A `convo` name with `gpui` or
    /// `freya` in it is `convo-gpui` or `convo-freya`; any other stays `convo`.
    /// A name with Vigil's pre-rename word as a word of it (a build from
    /// before the rename) is `vigil` too, for one release.
    pub fn client_word(client: &str) -> &'static str {
        let client = client.to_ascii_lowercase();
        let has = |word: &str| client.contains(word);
        // Two words short enough to sit inside another one: they count only when they stand alone.
        let is = |word: &str| {
            client
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|part| part == word)
        };
        if has("glyph") {
            "glyph"
        } else if has("vigil") {
            "vigil"
        } else if has("convo") {
            if has("gpui") {
                "convo-gpui"
            } else if has("freya") {
                "convo-freya"
            } else {
                "convo"
            }
        } else if has("satellite") || has("stackchan") {
            "satellite"
        } else if is(LEGACY_VIGIL) {
            "vigil"
        } else if is("tui") {
            "tui"
        } else {
            "other"
        }
    }

    /// A client word as this build reads it: one of [`CLIENT_WORDS`], or `other` for a
    /// word newer than the build.
    pub fn known_client_word(word: &str) -> &'static str {
        CLIENT_WORDS
            .iter()
            .find(|known| **known == word)
            .copied()
            .unwrap_or("other")
    }

    /// Every code an `observe_session` refusal carries (the gateway's
    /// `ObserveRefusal::code` and its two early refusals); the Admin row's
    /// `observe_refusals.last_code` is one of them.
    pub const OBSERVE_REFUSAL_CODES: [&str; 7] = [
        "capabilities_required",
        "observe_not_ui",
        "observe_unavailable",
        "observe_no_session",
        "observe_ambiguous",
        "observe_unknown_session",
        "observe_self",
    ];

    /// The most restarts a `sidecar_report` may name (the
    /// Glyph allows two before it gives up).
    pub const MAX_SIDECAR_RESTARTS: u32 = 16;

    /// Why a `sidecar_report`'s numbers and name are out of bounds, or
    /// `None`: the name is a closed word ([`is_word_shape`]: `convo-gpui`,
    /// `convo-freya`, `convo`, ...), the restarts never pass the limit and the
    /// limit never passes [`MAX_SIDECAR_RESTARTS`]. The state word is the
    /// protocol's (`AdminSidecarState::parse`).
    pub fn sidecar_report_reason(
        name: &str,
        restarts: u32,
        restart_limit: u32,
    ) -> Option<&'static str> {
        if !is_word_shape(name) {
            Some("bad_name")
        } else if restart_limit > MAX_SIDECAR_RESTARTS || restarts > restart_limit {
            Some("bad_restarts")
        } else {
            None
        }
    }

    /// The most media routes one Admin row may carry (the
    /// gateway keeps one per route word: `microphone`, `speaker`; the room is
    /// for a newer gateway's words).
    pub const MAX_MEDIA_ROUTES: usize = 4;

    /// Why a `media_route_report`'s generation is out of bounds, or
    /// `None`: a frontend's first acquisition of a route is generation 1, so
    /// 0 never names one. The words are the protocol's
    /// (`AdminMediaRouteKind::parse`, `AdminMediaRouteState::parse`,
    /// `AdminMediaRouteSelection::parse`).
    pub fn media_route_generation_reason(generation: u32) -> Option<&'static str> {
        (generation == 0).then_some("bad_generation")
    }

    /// A presence-feed bundle id's longest form.
    pub const MAX_SCREEN_BUNDLE_ID_CHARS: usize = 255;

    /// The longest idle the presence feed carries (30 days, in seconds).
    pub const MAX_SCREEN_IDLE_S: u32 = 30 * 24 * 3600;

    /// Why a ScreenContext presence report's bundle id or
    /// idle is out of bounds, or `None`. A bundle id is reverse-DNS: 1 to
    /// `MAX_SCREEN_BUNDLE_ID_CHARS` of `A-Z a-z 0-9 . - _` (a title or any
    /// other text never fits); absent is an unnamed front app. The category
    /// words are the protocol's (`AdminScreenCategory::parse`).
    pub fn screen_context_reason(bundle_id: Option<&str>, idle_s: u32) -> Option<&'static str> {
        let bad_bundle_id = bundle_id.is_some_and(|id| {
            id.is_empty()
                || id.len() > MAX_SCREEN_BUNDLE_ID_CHARS
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
        });
        if bad_bundle_id {
            Some("bad_bundle_id")
        } else if idle_s > MAX_SCREEN_IDLE_S {
            Some("bad_idle")
        } else {
            None
        }
    }

    /// A room label's longest form (the hello's rule, `invalid_room_label`).
    pub const MAX_ROOM_CHARS: usize = 32;

    /// The closed reasons the gateway refuses
    /// a `resume_playback` with (its replay ring's `REFUSAL_REASONS` is this
    /// list).
    pub const PLAYBACK_RESUME_REFUSALS: &[&str] = &[
        "not_declared",
        "no_ring",
        "ring_expired",
        "turn_mismatch",
        "cursor_outside_ring",
        "reply_cut",
    ];

    /// Why a session's satellite playback link (its Admin row's
    /// `satellite_playback`) is out of bounds, or `None`: it carries a time,
    /// a refusal word exactly when it counts a refusal, and that word has the
    /// closed shape ([`is_word_shape`]; a reason newer than this build still
    /// reads).
    pub fn satellite_playback_reason(
        last_at_ms: u64,
        refused: u32,
        last_refusal: Option<&str>,
    ) -> Option<&'static str> {
        if last_at_ms == 0 {
            Some("no_time")
        } else if (refused == 0) != last_refusal.is_none() {
            Some("refusal_mismatch")
        } else if last_refusal.is_some_and(|word| !is_word_shape(word)) {
            Some("bad_refusal")
        } else {
            None
        }
    }
}

pub mod tool_door {
    /// The validator's ceiling on `[brain] tool_door_timeout_max_secs`.
    pub const DOOR_TIMEOUT_MAX_CEILING_SECS: u64 = 600;

    /// How many door runs one session holds at once;
    /// one more is refused `busy` before anything spawns.
    pub const MAX_DOOR_RUNS: usize = 4;
}

pub mod noise_floor {
    use std::time::Duration;

    /// The rolling window the floor is read over.
    pub const WINDOW: Duration = Duration::from_secs(60);
}

pub mod render_frame {
    /// Every producer word (the Admin validator's closed set).
    pub const RENDER_PRODUCERS: [&str; 4] = ["tool", "preview", "gateway_events", "brain"];
}

pub mod dispatch_records {
    pub const MAX_REPORTS: usize = 64;
}

pub mod catalog_index {
    pub const MAX_PACKAGES: usize = 512;

    pub const MAX_ENTRY_POINTS: usize = 64;

    pub const MAX_FAILURES: usize = 512;
}

pub mod tool_receipts {
    /// Receipts kept for the projection (newest last).
    pub const RECENT_RECEIPTS: usize = 80;
}

pub mod speech_text {
    /// Settled renders kept (newest last).
    pub const RECENT_RENDERS: usize = 40;
}

pub mod decision_shadow_stats {
    /// The most recent asks across every session.
    pub const RECENT_ASKS: usize = 200;

    /// Asks kept per session window.
    pub const SESSION_ASKS: usize = 200;

    /// Sessions kept, newest first.
    pub const MAX_SESSIONS: usize = 12;

    /// Entries named per window; the rest fold into `other`.
    pub const MAX_ENTRIES: usize = 8;

    /// Ask rows on the `recent` window, newest first.
    pub const MAX_ASK_ROWS: usize = 20;

    /// Shapes named per window.
    pub const MAX_SHAPES: usize = 8;

    /// A gate reason is a closed code at most this long.
    pub const MAX_GATE_REASON: usize = 32;

    /// Asks that planned a mirror, kept for the pair block.
    pub const PAIR_ASKS: usize = 200;

    /// Pick offers kept for the Admin pick summary block.
    pub const PICK_ASKS: usize = 200;
}

pub mod calendar {
    /// The widest read one request may ask for.
    pub const MAX_CALENDAR_DAYS: u32 = 14;

    /// The most events one receipt carries (the holder clips at the same bound).
    pub const MAX_CALENDAR_EVENTS: usize = 50;
}

pub mod fleet_presence {
    /// Rows kept (the snapshot's collection bound is far above a real fleet).
    pub const AGENT_PRESENCE_CAPACITY: usize = 256;
}

pub mod presence {
    /// Transitions kept for the Admin panel's presence strip. Small on
    /// purpose: the panel polls, and the trace file is the durable history.
    pub const PRESENCE_HISTORY_CAPACITY: usize = 32;
}

pub mod dictation_stats {
    /// The latest holds kept for the `recent` rows.
    pub const MAX_RECENT_HOLDS: usize = 20;

    /// Distinct keys per count list; past it a key counts as `other`.
    pub const MAX_COUNT_KEYS: usize = 16;

    /// The longest key, request id or bundle id kept (longer is cut).
    pub const MAX_LABEL_CHARS: usize = 128;
}
