# frontend.v5 — the frontend WebSocket: the hello, owner admission, features as the minor, and every frame

<!-- docs: class=contract; status=living; verified=2026-12-17; stale_after=90d; sources=libs/gateway/gateway-protocol/src/lib.rs,libs/gateway/gateway-protocol/src/version_floor.rs,the gateway,docs/contracts/schema/frontend.v5.schema.json,the gateway,the gateway,the gateway,the gateway,the gateway,the gateway,the gateway,the gateway

- Status: **accepted**. The wire it describes is live as protocol 5.
- Stability: **`public`** (a gateway contract, surface `frontend`). A third party may build a
  frontend on it. A breaking change is protocol 6 and a new file, `frontend.v6.md`.
- Scope: a frontend (Vulpine.app, Vulpine in a browser, the TUI, a room speaker, Vulpine on iPhone, a script) and
  the Voice Gateway, over one
  WebSocket. The frontend sends `ClientControl` frames and microphone PCM. The gateway sends `ServerEvent` frames and
  reply PCM.
- Schema: [`frontend.v5.schema.json`](schema/frontend.v5.schema.json), generated from the Rust types in
  `libs/gateway/gateway-protocol/src/lib.rs`, gives every field, its type and whether it is optional. This file gives the behavior
  the schema cannot say (order, admission, negotiation, compatibility) and indexes every frame. The TypeScript types
  are generated from the same Rust by ts-rs (`libs/gateway/gateway-protocol-ts/src/generated`).
  Frontend to gateway is `#/definitions/ClientControl`, gateway to frontend is `#/definitions/ServerEvent`, and every
  nested type (`FrontendCapabilities`, `ClientOwnerHello`, `ClientOwnerReceipt`, `InteractionModeReceipt`, …) is a
  definition of the same name.

## Transport

| what | rule |
|---|---|
| address | `ws://127.0.0.1:28780` by default, vulpine's fallback port (the top-level `bind` key, `--bind` or `VULPINE_GATEWAY_BIND`). For one release the default gateway also answers on the old `ws://127.0.0.1:8780` (`legacy_bind`), counting each hello there by its client's kind. The gateway listens on loopback only. |
| off the host | through the Admin relay over ssh, or reach: `vulpine/ws/1` carries these same bytes, and `vulpine/voice/1` carries a protocol 5 session as a control stream plus Opus datagrams. |
| text frames | one JSON object each, a `ClientControl` or a `ServerEvent`, told apart by its `type` member (snake_case). |
| binary frames, frontend to gateway | microphone audio: signed 16-bit little-endian PCM, mono, 24 kHz (48 bytes per millisecond). Never base64 in JSON. Only after `capabilities_accepted` with `binary_audio: true`; a text-only client's PCM is refused once per connection (`audio_not_declared`) and never reaches the recognizer. |
| binary frames, gateway to frontend | reply audio: each `audio_chunk` text frame is followed by one binary frame of `byte_len` bytes of 16-bit little-endian PCM at the chunk's `sample_rate_hz` and `channels`. |
| browsers | the gateway refuses the upgrade (403) for an `Origin` that is not loopback, the desktop app's Tauri webview or listed in `[frontend] allowed_origins` (`browser_origin.rs`). A native client sends no `Origin` and is accepted. |

## The handshake

```mermaid
sequenceDiagram
    participant F as Frontend
    participant G as Gateway
    F->>G: WebSocket upgrade (Origin checked)
    G->>F: hello {protocol_version: 5, binary_audio, features}
    F->>G: hello {owner, client, capabilities, debug_traces}
    G->>F: capabilities_accepted {owner receipt, input_sample_rate_hz, binary_audio, features}
    F->>G: start_session {agent, workspace, loadout?, persona?, voice?, model?, interaction_mode?}
    G->>F: session_started {interaction_mode receipt, session_id, continuity_id, model, tools_bound?}
    Note over F,G: turns: PCM or text_utterance in, transcripts, deltas, audio_chunk + PCM out
    F->>G: end_session
    G->>F: session_ended
```

1. **The gateway speaks first.** On upgrade it sends `ServerEvent::Hello`: `protocol_version` (5), `binary_audio`
   and `features`, the names this gateway offers (below), its version floors, `gateway_version` and
   `min_client` ([Version floors](#version-floors)), and `extension_contracts?` (extension contract `major.minor` versions this build speaks).
2. **The frontend's hello.** `ClientControl::Hello` carries `owner` (a `ClientOwnerHello`, next section), `client`
   (a free name, read by the Admin as one closed word: `glyph`, `vigil`, `tui`, `satellite`, …, else `other`),
   `capabilities` (a `FrontendCapabilities`) and `debug_traces` (read and ignored: `trace` frames follow the
   gateway's own `debug_traces` config). Any control other than `hello` before it is refused
   `capabilities_required`. A second `hello` is refused `capabilities_locked`.
3. **`FrontendCapabilities`**, the fields a builder sets:

   | field | rule |
   |---|---|
   | `protocol_version` | 5. Anything at or above `MIN_PROTOCOL_VERSION` (5) is accepted; below it is `unsupported_protocol_version`. |
   | `audio` | `AudioCapabilities` (`input_pcm`, `output_pcm`, `sample_rates_hz` with 24000 in it, optional `frame_ms`, `reference_channel`, `playback_ack`), or `null` for a text-only `ui` client. |
   | `kind` | `overlay` (default), `vigil` or `satellite`. |
   | `role` | `full` (default), `mic`, `speaker` or `ui`. Only `ui` may bind with no audio; `speaker` and `ui` never arm a turn. |
   | `room` | optional label of 1 to 32 characters, never an address (`invalid_room_label`). |
   | `speech` | optional `SpeechOwnership`: who owns wake, echo canceling, STT and TTS. Absent = the gateway owns all. |
   | `features` | the feature names the frontend consumes (below). Unknown names are ignored. |
   | `tools`, `confirmation_actions` | the frontend tools it runs and the confirmations it can show (`frontend_tool_call`, the herdr confirmations). |
   | `avatar_actions`, `avatar_vocabulary` | the avatar verbs and names its rig draws ([avatar-action.v1](avatar-action.v1.md)). |
   | `render_kinds` | the render kinds and card block kinds it draws ([answer-card.v1](answer-card.v1.md), [panel-card.v1](panel-card.v1.md)). |
   | `reach` | optional `ClientReach`: the reach route this connection rides, as a label. |
   | `client_version` | optional `ClientVersion`: `product`, `version`, `min_gateway?`, `update_via` ([Version floors](#version-floors)). Absent = no floor either way. |

4. **The receipt.** `capabilities_accepted` carries the owner receipt (`ClientOwnerReceipt`), the admitted input rate
   (24000) and channels (1), `binary_audio` (false for a text-only client) and `features`, the agreed set.
5. **The session.** `start_session` names the `agent` and `workspace`, and optionally a loadout, persona, voice,
   model and interaction mode. `session_started` answers with an `InteractionModeReceipt` (requested, effective and
   live mode, policy digest, source, generation), the `session_id` and the Brain `continuity_id`. The owner admission
   and this receipt are mandatory: a client that cannot read them cannot speak protocol 5.

## Owner admission

A connection attaches one durable **owner**, the frontend instance, so a reply, a resume or a dialog answer never
goes to the wrong client.

- `ClientOwnerHello` is `{"mode": "fresh"}` (mint a new owner), `{"mode": "resume", "owner_id", "resume_token"}`
  (attach an owner this frontend held before) or `{"mode": "ephemeral"}` (a probe's or a test's owner,
  minted like `fresh` but never stored: it counts against the 32 attached, never against the 256 stored, and it is
  gone when its connection ends, so its receipt can never resume). Send `ephemeral` only to a gateway whose `hello`
  offers the read feature `ephemeral_owner`; an older gateway refuses the mode. It denies unknown fields.
- `ClientOwnerReceipt` answers with `owner_id`, `resume_token` and `lease_generation`. Keep the token to resume after
  a reconnect, and keep it secret like a password: never log or show it. The Rust types redact it from `Debug`.
  `vulpine_client` can persist it in a 0600 file under the vulpine state root.
- A resume succeeds only for an owner that is detached (no live attachment) and was seen within 30 days. The store
  holds at most 256 owners and 32 attached at once. A fresh hello at 256 first drops the owners no hello can resume;
  if the store is still full, one detached owner gives way: the oldest that was never resumed, else the
  one detached longest; never an attached or draining owner or one whose reply waits for its resume. Its receipt is
  then refused `owner_refused` (send `fresh`), and its conversations move to the sessions' `retired/` folder at the
  next bind. The Admin's `gateway.owner-store` row and the doctor's `gateway:owner-store` row show owners used of 256
  and warn at 80 %.
- Refusals are `error` frames, and the connection stays open:

  | code | meaning | retry? |
  |---|---|---|
  | `owner_busy` | the store is busy with this owner | yes, after a backoff |
  | `owner_attachment_capacity` | too many attachments right now | yes, after a backoff |
  | `owner_capacity` | a fresh hello met a full store where no owner may give way (every one attached, draining or holding a reply) | no |
  | `owner_refused` | an unknown owner, a wrong token, or an owner that is attached elsewhere | no: send `fresh` |

## Version floors

`MIN_PROTOCOL_VERSION` refuses a whole protocol. The version floors say, inside protocol 5,
which builds work together, and they hold both ways: each side names the oldest version of the other it works with.

- **The gateway** states `gateway_version` (its own, `major.minor.patch`) and `min_client`, a map from client
  product (`glyph`, `phone`, …) to the oldest version of it this gateway admits. A product with no entry has no floor.
- **The frontend** states `capabilities.client_version`: its `product` (the key `min_client` uses), its `version`,
  `min_gateway` (the oldest gateway it works with) and `update_via`, how it is updated (`sparkle`, `testflight`, or
  `other`).
- **The verdict.** If the frontend's version is below `min_client[product]`, or the gateway's version is below
  `min_gateway`, the gateway answers the hello with `update_needed` in place of `capabilities_accepted`: `side`
  (`client` or `gateway`), `product` (the frontend's key, or `gateway`), `version` and `floor` (both as
  `major.minor.patch`) and `update_via` (the frontend's own word on the client side, `gateway_app` on the gateway side).
  The client side is judged first. The connection stays open and unadmitted; a frontend should show the update and
  not redial until the operator asks it to.
- **Never a lockout.** An absent field is no floor. A version or a floor that does not parse as `major[.minor[.patch]]`
  (a leading `v`, a `-pre` and a `+build` tail ignored, at most 32 characters) is no floor either. A hello with no
  `client_version`, which is every frontend before the floors, is admitted as before.
- **Where the floors live.** The gateway's are `MIN_CLIENT` in the gateway and its
  version is the gateway crate's. The Glyph's are in the retired page's `glyphVersion.ts`, with its version taken from
  `tauri.conf.json`. A release that drops an older build raises the floor in the same change.

## Features: the minor

Protocol 5 has no minor number on the wire. The `features` lists are the minor and the only version signal inside
protocol 5: a client asks "does this gateway do X" by looking for X's name in the gateway's `hello`.

- **Offered.** The gateway's `hello` lists every name it offers (`GATEWAY_FEATURES` in
  the gateway; the committed hello fixture,
  `benchmarks/fixtures/hello-capability.v1.json`, records it).
- **Agreed.** `capabilities_accepted.features` is the frontend's declared names ∩ the offered ones, in the gateway's
  order. Only the first 32 names a client declares are read, so declare only what you consume.
- **Two kinds of name.**
  - A **send** feature gates a gateway frame: the gateway sends it only to a client that declared it, and a client
    that did not declare it never sees it. Examples: `presence`, `procedure`, `mood`, `chips`, `session_lifecycle`,
    `readiness`, `playback_pause`, `direct_verbs`, `brain_context`, `orb_style`, `announce_cue`, `laughter`,
    `panel_control`, `reply_guide`, `tts_segment_started`.
  - A **read** feature says the gateway reads a control. A client checks the offered list before it sends the
    control, so an older gateway is never sent one it would refuse. Examples: `render_receipt`, `rig_report`,
    `observe_session`, `list_sessions`, `file_fetch`, `capture_attachment`. Some (`sidecar_report`,
    `media_route_report`, `device_audio_report`, `screen_context_report`, `motion_plan_switch`,
    `presence_observation`, `chip_tap`) are
    read only from a client that also declared them. The table is `OFFERED_CONTROLS` (members: `OFFERED_FIELDS`)
    in `libs/gateway/gateway-protocol/src/offered.rs`. Its generated TypeScript, `libs/gateway/gateway-protocol-ts/src/wire.ts`, is what the Client
    Core and the satellite bridge import; `PROTOCOL_VERSION` is in the same file.

## Frames

Every `type` on the wire, one row each. The Rust variant is the tag in UpperCamelCase (`start_session` is
`ClientControl::StartSession`). "Feature" names the hello feature that gates the frame, where one does. A frame
family with its own contract is linked; that contract is the authority for its fields and errors.

### Frontend to gateway (`ClientControl`)

**Session.**

| `type` | what | gate / contract |
|---|---|---|
| `hello` | the frontend's hello: owner, client name, capabilities | first frame, once |
| `start_session` | bind a voice session: agent, workspace, loadout, persona, voice, model, interaction mode | after `capabilities_accepted` |
| `end_session` | close the session | |
| `switch_model` | ask the Brain to use another model | answered `model_changed` |
| `get_state` | ask for the `state` snapshot (presence, chips, mood, agreed features) | feature `get_state` |
| `list_sessions` | ask for the live sessions on this gateway | read feature `list_sessions`; answered `live_sessions` |

**Turns and speech.**

| `type` | what | gate / contract |
|---|---|---|
| `text_utterance` | a typed turn, with an optional `utterance_id` echoed on its transcript and an optional capture | `capture`: read feature `capture_attachment`, [capture.v1](capture.v1.md) |
| `vad_hint` | the frontend's speech hint and echo-residual metrics; a hint, never a commit | |
| `interrupt` | barge-in: stop the reply | |
| `speak` | read text aloud through the session's voice without the Brain (optionally to a room's speaker) | |
| `call` | open the call window (no wake between turns until "over and out") | |
| `satellite_control` | a satellite's button, dial or mute switch, as touched | satellite-controls.v1 |
| `mood_feedback` | the operator's verdict on a reply's mood | |
| `chip_tap` | the operator tapped a chip that offered an action | read feature `chip_tap` |
| `talk_hold` | push-to-talk from a gateway-woken client (the Glyph's Control+fn): `pressed` cancels a reply on its way and arms the request with no wake word; `released` closes it at once, with no end-of-speech wait | read feature `talk_hold` |
| `client_stt` | client-owned speech-to-text transcript (`is_final`, `text`, optional `confidence` and `cohort_id`) when STT was negotiated to the client via `speech_offer` (gated on `[frontend] client_speech_slots`; refused `client_stt_not_negotiated` when STT is gateway-owned) | read feature `client_speech_slots` |

**Playback evidence.**

| `type` | what | gate / contract |
|---|---|---|
| `audio_playback_observed` | the frontend's player is (or stopped) sounding a reply | |
| `audio_echo_risk_observed` | the post-playback acoustic tail is open or closed | |
| `audio_playback_reference_observed` | whether the playback reference is calibrated | |
| `audio_playback_finished` | a reply's playout finished, with its playout report | |
| `playback_done` | the speaker that played the reply says so (only with `audio.playback_ack`) | |
| `resume_playback` | after a drop, a resumed owner asks for a reply's audio from `next_seq` on; a phone woken by an `announce` push asks `turn_id: "announce"` from 0, the alias of the announcement the gateway holds for it (a line spoken to its phone room; the replayed `audio_chunk`s carry the real `announce-…` turn id, and the alias never replays a reply: `turn_mismatch`) | send feature `resume_playback` |
| `playback_received` | the client holds `turn_id`'s audio before `next_seq` (one past the last `audio_chunk` it received in full); the gateway drops those chunks from the owner's replay ring, so a reply held in full sends no wake after the link goes and one cut off mid-stream keeps only its tail; no answer, traced `playback_received` | send feature `playback_received` (with `resume_playback`); sent by the writer before it closes |
| `wake_token` | the phone's Push to Talk wake token (`kind: "pushtotalk"`, `token`: lower-case hex, or `null` to clear), kept for this owner (across a gateway restart too, while the owner can still be resumed; one token is one phone, so a fresh owner that sends a token another owner holds takes it); when a reply is held for the owner after its link is gone the gateway sends one textless push, and the phone re-dials as the same owner and asks `resume_playback`. Optional `apns_environment` (`sandbox` \| `production`) and `bundle_id` name the build the token belongs to, so one gateway wakes a development build and a TestFlight build alike: the push goes to that environment and to the topic `<bundle_id>.voip-ptt` when `bundle_id` is `[push] bundle_id` or its `.dev` sibling (any other is refused, `bundle_not_allowed`); without them, `[push]` decides. The push body is `{"v":1,"kind":"reply","sent_at":<unix ms>}` for a held reply and `{"v":1,"kind":"announce","sent_at":<unix ms>}` for a line spoken to the owner's phone room (a paired phone is a room speaker, driver `phone`); `sent_at` is when the gateway started the push, and a phone may ignore an `announce` older than the 30 s the line is kept. `kind: "alert"` registers the app's remote-notification token instead (same `token`, `apns_environment`, `bundle_id`; kept apart from the Push to Talk token, in its own file across a restart); the session that carried it is the owner's live link until it ends, and while no such link is up the gateway sends one alert push per new `needs_you` ask (`apns-push-type: alert`, the bundle id as topic, `apns-collapse-id` a gateway-minted push id, expiring at the ask's deadline; title "An agent needs you" and no question text unless `[push] alert_text`; `aps.category` `vulpine.needs_you.yes_no` only for an exact yes/no pair, else `vulpine.needs_you`; `needs_you: {id, yes?, no?}`), and a `background` push `needs_you_withdrawn: {id, ids}` (priority 5, kept by APNs for an hour) once a pushed ask leaves the list, link up or down; `ids` is its own id first, then the push ids withdrawn before it to that phone (at most 8 in all), since iOS keeps only the newest background push. `kind: "webpush"` registers a browser's Web Push subscription instead: `token` is the subscription's endpoint URL (`null` to clear), kept in memory for this owner only when it is on a push service the gateway allows (`host_not_allowed` otherwise; `web_push_off` when `[reach.wake] web_push` is off); when a reply is held for the owner after its link is gone the gateway sends that endpoint one push with no body ([reach-web-push.v1](reach-web-push.v1.md)) | send feature `wake_token`; needs `resume_playback` too; `kind: "alert"` only when the gateway offers `needs_you_alert`; `kind: "webpush"` only when it offers `web_push` and the hello declared it; never logged |
| `announce_taken` | the phone's answer to `announce_ready` on its live link: `id` (the event's), `taken` true when the app is running and will name Fox the speaker and ask the line back itself on this link (`resume_playback {turn_id: "announce", next_seq: 0}`), so no push is sent; false with a closed `reason` (`background`, `busy`, `not_ready`, `stale`, `no_taker`, `no_backend`, `dropped`) when it will not, and the gateway sends the push at once. An answer after the gateway's 400 ms budget moves nothing (the push already went); traced `announce_taken` | send feature `announce_link` (with `wake_token` and `resume_playback`); only on a link that stays, never on a wake's redial |
| `wake_relay` | a phone's signed registration for the hosted wake relay, for the gateway to carry: `id` (echoed), `step` (`prove` or `bind`) and `body` (the relay request's JSON as the phone signed it, at most 4,096 bytes). The gateway posts it unchanged to its configured relay and answers `wake_relay_answer`; it forwards nothing that is not that step's request. Traced `wake_relay` with the step and a closed word, never the body | feature `wake_relay`; [reach-wake-relay.v1](reach-wake-relay.v1.md) |
| `needs_you_answer` | answer one `needs_you` ask row: `id` (the row's, or an alert push's id, which the gateway maps back to its ask and echoes in the verdict), `option` (0-based) or none to skip. It settles the same pending ask a spoken answer does (the first answer wins; the answer reaches the agent with `via: phone`) and withdraws the ask's spoken line; answered by `needs_you_answered`, then the list as it now stands; traced `needs_you` (the id, the index and the outcome word) | send feature `needs_you` |
| `peer_message_send` | a message for another paired device: `client_id` (1 to 64 of `[A-Za-z0-9._:-]`, echoed on every receipt), `to` (the recipient's paired-row label) and `body` (a `PeerMessageBody`: `{kind: "text", text}`, 1 to 500 characters). Answered at once by `peer_message_receipt`: `queued`, or `refused` with `reason` (`not_declared`, `unbound`, `unknown_label`, `not_granted`, `self_addressed`, `bad_body`, `bad_id`, `queue_full`, `duplicate`). The gateway binds labels and grants pairs; a client never does. Traced `peer_message_send` without the words | send feature `peer_messages` |
| `peer_message_ack` | the recipient's word on one `peer_message`: `message_id` and `state` (`delivered`: it has it, the gateway stops holding it; `read` or `heard`: final). The sender's session is sent the matching receipt | send feature `peer_messages` |
| `queue_steer` | add a message to the brain's queue for the running turn: `text` (trimmed, 1 to 2,000 characters) and `follow_up` (absent or false: a steer, read at the turn's next tool boundary; true: a follow-up, read after the turn). Answered by the next `queue_update`; refused with an `error` (`queue_not_declared`, `queue_text_empty`, `queue_text_too_long`, `queue_no_brain`, `queue_brain_refused`). Traced `brain_queue_edit` with the length, never the words. An observer never sends it | send feature `steer_queue` |
| `queue_clear` | drop every message queued for the running turn (pi's queue clears only as a whole: a frontend that removes one message clears and queues the rest again). Answered by the next `queue_update`; refused as `queue_steer` is | send feature `steer_queue` |

**Dictation and reading.**

| `type` | what | gate / contract |
|---|---|---|
| `dictation_hold` | hold-to-talk pressed or released | dictation.v1 |
| `dictation_inserted` | the client's proof that a `dictation_text` landed (or was refused) | dictation.v1 |
| `dictation_tidy_request` | ask for a guarded tidy before typing | dictation.v1 |
| `dictation_review` | the operator's choice on an open review | dictation.v1 |
| `dictation_erased` | what "scratch that" erased | dictation.v1 |
| `start_read` | read a page or text aloud with a resumable cursor | reading.v1 |
| `reading_control` | move or stop the read in flight | reading.v1 |

**Tools, confirmations and approvals.**

| `type` | what | gate / contract |
|---|---|---|
| `invoke_tool` | run one Brain tool directly, through the loadout's gates | answered `tool_receipt`; tool.v1 |
| `frontend_tool_result` | the result of a `frontend_tool_call` | |
| `herdr_pane_focus_confirmation` | the operator's answer to a pane-focus confirmation | |
| `herdr_command_confirmation` | the operator's answer to a herdr command confirmation | |
| `background_work_settled_ack` | the frontend saw a `background_work_settled` | |
| `approval_redeem` | a signed yes for one signed-only approval request | |
| `approval_deny` | the operator's Deny on a signed approval card | |
| `inject_span` | open or close a span of injected test audio | |

**Avatar, render and files.**

| `type` | what | gate / contract |
|---|---|---|
| `avatar_action` | one typed avatar action from the operator, no Brain turn | read feature `avatar_action`; [avatar-action.v1](avatar-action.v1.md) |
| `avatar_receipt` | what the rig did with one `avatar_action` it was sent | read feature `avatar_receipt`; [avatar-action.v1](avatar-action.v1.md) |
| `avatar_redeclare` | the rig's names changed after bind | read feature `avatar_redeclare`; [avatar-action.v1](avatar-action.v1.md) |
| `rig_report` | what the rig draws now: kind, manifest, state, decode path | read feature `rig_report`; [avatar-action.v1](avatar-action.v1.md) |
| `motion_plan_switch` | the frontend's switch for the decision model's motion plan | read feature `motion_plan_switch`; [decision.v1](decision.v1.md) |
| `render_receipt` | what the frontend did with one `render`: drawn, refused or dropped | read feature `render_receipt`; [answer-card.v1](answer-card.v1.md) |
| `file_fetch` | the bytes of a file this connection was shown, by SHA-256 | read feature `file_fetch`; [file.v1](file.v1.md) |

**Observe.**

| `type` | what | gate / contract |
|---|---|---|
| `observe_session` | a `ui` client follows another live session read-only | read feature `observe_session` |
| `observed_answer` | an observer answers the observed session's dialog, as its owner | read feature `observed_answer` |

**Reports from the frontend.** Each is traced and kept on the session's Admin row; none is answered.

| `type` | what | gate / contract |
|---|---|---|
| `footprint_report` | the frontend's own memory footprint, in tenths of a MiB | read feature `footprint_report` |
| `sidecar_report` | the frontend's sidecar window changed state | read feature `sidecar_report` |
| `media_route_report` | a microphone or speaker route's generation and state | read feature `media_route_report` |
| `device_audio_report` | the frontend's audio device: class, audio path, voice processing, an opaque install id | read feature `device_audio_report` |
| `screen_context_report` | the operator's front app (bundle id, category, idle), as typed Brain input | read feature `screen_context_report` |
| `presence_observation` | a room a frontend's scanner heard the operator in | read feature `presence_observation` |

### Gateway to frontend (`ServerEvent`)

**Handshake and session.**

| `type` | what | gate / contract |
|---|---|---|
| `hello` | protocol version, binary audio, the offered features, `gateway_version?`, `min_client?` (the floor per client product), and `extension_contracts?` (spoken extension contracts) | first frame |
| `capabilities_accepted` | the owner receipt, the admitted audio, the agreed features | answers `hello` |
| `update_needed` | a side is below the other's version floor: `side` (`client` or `gateway`), `product`, `version`, `floor`, `update_via` (`sparkle`, `testflight`, `gateway_app`, `other`). The connection stays open and unadmitted | answers `hello` instead of the receipt; [Version floors](#version-floors) |
| `session_started` | the interaction-mode receipt, session and continuity ids, model, tools bound | answers `start_session`; [hooks.v1](hooks.v1.md) |
| `session_ended` | the session closed | |
| `session_lifecycle` | the typed lifecycle: `starting`, `started`, `start_rejected`, `rotating`, `closing`, `closed` | send feature `session_lifecycle` |
| `models_available` | the models a session may switch to, and the current one | |
| `model_changed` | the session's model changed; `sticky: false` when the gateway moved it (a provider failover or its return to the primary): the frontend does not echo that model on its next `start_session` | |
| `voice_profiles_available` | the personas and voices, and whether the voice is locked | |
| `readiness` | one owner's readiness changed | send feature `readiness`; adapter-degradation.v1 |
| `stt_error` | this client's recognizer is gone | adapter-degradation.v1 |
| `stt_recovered` | the rebuilt recognizer took its first frame | adapter-degradation.v1 |
| `stt_loading` | the session started while the gateway's recognizer still loaded its model (about 10 s after each gateway start): words said now wait, then are recognized; `session_id?`. Sent once, to that connection only, right after `session_started` and only when a load was in flight | adapter-degradation.v1 |
| `stt_ready` | the recognizer `stt_loading` named is up; `session_id?`. Sent once, to a connection that was sent `stt_loading` | adapter-degradation.v1 |
| `stt_fetching` | the first spoken turn started the speech recognizer's download (about 0.63 GB, not fetched by setup): `bytes_done`, `bytes_total`, `session_id?`. Sent to the speaking connection as the bytes land, then `stt_loading` and `stt_ready`. A failed download is one more `stt_fetching` with `error` set (plain words, no path), after which neither follows; typed turns still work and speaking again retries | adapter-degradation.v1 |
| `live_sessions` | the answer to `list_sessions` | |
| `direct_verbs` | the gateway's closed verbs, once at bind | send feature `direct_verbs` |
| `error` | a refusal or failure: `code`, `message`, optional `request_id` and `candidates` | see [Errors](#errors) |
| `trace` | a debug trace row, only when the gateway's `debug_traces` config is on | config, not the hello |

**Turns and audio.**

| `type` | what | gate / contract |
|---|---|---|
| `user_transcript` | a partial or final transcript of the operator, with `utterance_id` when echoed | |
| `turn_started` | a reply turn began (persona, character) | |
| `assistant_delta` | a piece of the reply text | |
| `turn_completed` | the reply text is complete | |
| `turn_audio_completed` | the reply's audio is complete on the gateway's side; `asked_question` | |
| `audio_chunk` | the header of the next binary PCM frame: turn, index, bytes, rate, channels | followed by one binary frame |
| `audio_reset` | drop queued reply audio | |
| `playback_pause` | pause or resume the reply audio the player holds | send feature `playback_pause`; dictation.v1 |
| `playback_resumed` | the answer to `resume_playback` once the replay is sent | |
| `playback_resume_refused` | `resume_playback` refused, with its closed reason | |
| `announce_ready` | the live-link announce: a line spoken to this owner's phone room is held for it (`id`, the announcement turn; `sent_at`, unix ms) and the gateway says so on the owner's live link instead of sending a push. Textless. The phone answers `announce_taken`; taken, it asks `resume_playback` with the alias `announce` on the same link. Sent only to the session that carried the owner's `wake_token` and declared `announce_link`; no answer in 400 ms, a decline or a closed link falls back to the push | feature `announce_link` |
| `web_push_key` | the key a browser subscribes to Web Push under (`key`: base64url, an uncompressed P-256 point), once at session start, while `[reach.wake] web_push` is on; no event means Web Push is off at this gateway ([reach-web-push.v1](reach-web-push.v1.md)) | feature `web_push` |
| `wake_relay_answer` | the answer to one `wake_relay`: `id` and `step` as sent, `status` (the relay's HTTP status; 0 when the gateway did not ask the relay or the relay did not answer) and a closed `reason` word (the relay's, or with status 0 the gateway's: `relay_off`, `bad_request`, `too_large`, `busy`, `connect_failed`, `timed_out`) ([reach-wake-relay.v1](reach-wake-relay.v1.md)) | feature `wake_relay` |
| `needs_you` | the whole list of agents waiting on the operator (`rows`: `id`, `kind` `ask` or `attention`, `agent` (its spoken label), `host` (a spoken host name, or absent), `text` (the question, or the gateway's attention sentence), `options` (an ask's labels, at most four) and `expires_in_ms`), at session start and whenever it moved; the source is the gateway's open asks (operator.ask) and attention calls, never a pane | feature `needs_you` |
| `needs_you_answered` | the answer to `needs_you_answer`: `id` and `outcome` (`answered`, `gone`: answered elsewhere, closed, past its deadline or no such option, `write_failed`, `not_offered`) | feature `needs_you` |
| `peer_message` | one message for this device: `message_id`, `from` (the sender's label), `body` (`PeerMessageBody`), `sent_at_ms`, `expires_in_ms`. Sent again to a session that comes back if it was never acked `delivered`; held at most a day, 32 per device | feature `peer_messages` |
| `peer_message_receipt` | where one sent message is: `client_id`, `message_id` (absent on a refusal), `to`, `state` (`queued`, `delivered`, `read`, `heard`, `expired`, `refused`), `reason` (on a refusal) and `at_ms` | feature `peer_messages` |
| `queue_update` | the brain's queue for the running turn, sent on every change: `steering` (the messages it reads at the next tool boundary) and `follow_up` (after the turn), each at most 8 messages of at most 280 characters (cut with an ellipsis). Sent to this session's frontend and (inside `observed`) to an observer only when its own hello declared the feature; traced `brain_queue_sent` with the counts, never the words | feature `steer_queue` |
| `follow_up` | the gateway's follow-up window after a reply played out: `verdict: "opened"` with `open_ms` (the window's length, decided in one place on the gateway) or `verdict: "refused"` with a closed `reason` word (`decision_gate`, `self_heard`, ...) when the window heard words and did not take them, or `verdict: "taken"` at the take (before the reply's `turn_started`, which waits for the brain); additive, no transcript rides it | |
| `tts_segment_started` | a reply's TTS segment began (inside `observed`) | send feature `tts_segment_started`; [avatar-action.v1](avatar-action.v1.md) |
| `tts_segment_shipped` | a segment's last audio shipped | [avatar-action.v1](avatar-action.v1.md) |
| `invocation_feedback` | what became of an armed request: armed, acknowledged, canceled, expired, refused, re-armed. Exactly one per `armed_request_id` carries `terminal`, the request's end. A request armed by a device-owned wake (`speech.wake = device`: a phone's push-to-talk press, a satellite) in which the gateway heard no words ends with `kind: "expired"`, `terminal: "expired"` about a second after the device said its speech ended and its stream went quiet: no turn starts for it, and a client waiting on that press's reply stops waiting there.: a decoder-loop final that closes such a window ends it `expired` too (not `cleared`); a released hold's client also stops waiting on `terminal: cleared`, `terminal: discarded` (a long dump thrown away) and `kind: refused_nearfield` (the committed request refused), each a request that starts no turn | |
| `brain_context` | the session's Brain context after a turn, counts only | send feature `brain_context` |

**Presence, chips and mood.**

| `type` | what | gate / contract |
|---|---|---|
| `phase` | the turn phase word | |
| `presence` | the embodiment presence: one event per real transition | send feature `presence` |
| `state` | the snapshot a reconnecting client redraws from | send feature `get_state`; answers `get_state` |
| `procedure` | one radio procedure word and its outcome | send feature `procedure` |
| `mood` | the mood the reply carries and the voice it resolved to | send feature `mood` |
| `chip` | a chip to show, by a stable text key | send feature `chips` |
| `chip_cleared` | a chip went away | send feature `chips` |
| `satellite_state` | a satellite's settled volume and mute | satellite-controls.v1 |
| `orb_style` | the orb style the operator asked for by voice | send feature `orb_style` |
| `announce_cue` | the gateway has released an announcement for the operator and this frontend's session releases it: `id` (the announcement's), `source` (the governor's closed snake_case word: `herdr_lifecycle`, `camera_event`, `alarm`, `brain_notify`, `agent`, `roll`, ..., `other` for a digest of mixed sources), `critical` (it breaks quiet hours) and `here` (true when this client's own voice speaks it, false when a room speaker does). Textless; sent as the line is released to be spoken, never for one held back (quiet hours, muted, announcements disabled), so a skin never signals an announcement the operator will not get. What a skin draws on it is the skin's own (the Glyph's native orb raises a hand: a short cue at idle with the mic on, held still under Reduce Motion, dropped while it listens, thinks or speaks). One cue per released line, no replay on a reconnect | send feature `announce_cue` |
| `laughter` | the ambient sidecar heard the room laugh shortly after one of fox's replies finished playing on this session: `after_reply` (true; false is kept for laughter inside the operator's own utterance, a later source) and `since_reply_ms` (how long after the reply's end the sidecar window closed, at most 3,000). An event, never a mood: no score, class, text or audio, and nothing names how anyone feels. One per reply at most and none within 20 s of the last, so a laughing room does not loop the fox. What a skin draws on it is its own (the Glyph's native orb plays a delight beat: a short chuckle at idle or listening with the mic on, a warm glow held still under Reduce Motion). `[utterance] laughter_events = false` turns it off | send feature `laughter` |
| `panel_control` | `panel: conversation`, `op: show`, `hide` or `close`. The gateway matches the `brain_frontend_control` call id to that session’s open tool calls. It tells the brain `sent` or `unsupported`, never that the window moved. Glyph controls its conversation window, Vigil its drawer. A frontend without a separate closed state treats `close` as `hide`. Showing a shown panel or hiding a hidden panel changes nothing. No other session or observer receives it. | send feature `panel_control` |
| `panel_control` | `panel: reply_guide`, `op: show` only. An admitted request about a drawn reply whose longest measured wait was first text can point out Brain prewarm in Setup. This is **not** a brain tool operation. Only the attached native Labs session can ask its verified local Admin to point. Require the feature in both this connection’s hello and its capability receipt. Withdrawal takes effect immediately; enabling it requires a new bind. Reject extra fields before typed decoding can discard them. Never forward or replay it. `panel_control` alone does not opt in. Speech names the setting without claiming the app opened or that prewarming would eliminate the measured delay. | send feature `reply_guide` |

**Dictation and reading.**

| `type` | what | gate / contract |
|---|---|---|
| `dictation_partial` | the running transcript of a held dictation | dictation.v1 |
| `dictation_text` | the settled words of one dictation | dictation.v1 |
| `dictation_tidy` | the tidy a review asked for, with the guard's verdict | dictation.v1 |
| `dictation_review` | a spoken choice on an open review | dictation.v1 |
| `erase_last_insert` | "scratch that": erase exactly the proven insert | dictation.v1 |
| `reading_progress` | where a read stands | reading.v1 |

**Tools, dialogs, confirmations and background work.**

| `type` | what | gate / contract |
|---|---|---|
| `tool_receipt` | the outcome of one `invoke_tool` | tool.v1 |
| `frontend_tools_negotiated` | the frontend tools the session admitted | |
| `frontend_tool_call` | run one frontend tool; answer with `frontend_tool_result` | |
| `frontend_tool_rejected` | a frontend tool call the gateway refused | |
| `brain_ui_request` | an extension in the Brain asked the operator a question mid-turn | |
| `brain_ui_answered` | that question settled | |
| `herdr_pane_focus_confirmation_requested` | confirm focusing a herdr pane | |
| `herdr_command_confirmation_requested` | confirm a herdr command | |
| `herdr_agent_lifecycle` | a herdr agent's status changed | |
| `herdr_semantic_wait_settled` | a wait on a herdr agent settled | |
| `background_work_settled` | a background job settled; ack with `background_work_settled_ack` | |
| `signed_approval` | a signed-only approval request for the desktop app's signed card | |

**Avatar, render and files.**

| `type` | what | gate / contract |
|---|---|---|
| `avatar_action` | one typed avatar action for the rig | [avatar-action.v1](avatar-action.v1.md) |
| `avatar_forwarded` | what became of an `avatar_action` sent to another session | [avatar-action.v1](avatar-action.v1.md) |
| `render` | one typed visual component for the render panel, only for a declared kind | [answer-card.v1](answer-card.v1.md), [panel-card.v1](panel-card.v1.md), [visual.v1](visual.v1.md), [file.v1](file.v1.md), [page.v1](page.v1.md) |
| `file_chunk` | one piece of a fetched file, base64 | [file.v1](file.v1.md) |
| `file_fetch_refused` | `file_fetch` refused, with its closed reason | [file.v1](file.v1.md) |

**Observe.**

| `type` | what | gate / contract |
|---|---|---|
| `observe_started` | `observe_session` was admitted | |
| `observed` | one event of the observed session, wrapped | |
| `observe_ended` | the observation closed: `ended` or `replaced` | |
| `observe_lagged` | the observer fell behind; `skipped` events were dropped | |

## Errors

`error {code, message, request_id?, candidates?}`. `code` is a closed snake_case word. `message` is for a log, never
for parsing. An error never closes the connection by itself. The handshake's codes:

| code | when |
|---|---|
| `invalid_json` | a text frame that does not decode as a `ClientControl`, including a `type` this gateway does not know |
| `capabilities_required` | a control before `hello` |
| `capabilities_locked` | a second `hello` on one connection |
| `unsupported_protocol_version` | `capabilities.protocol_version` below 5 |
| `incompatible_audio_capabilities` | a role other than `ui` with no PCM in and out, or `playback_ack` from a client that is not a satellite or speaker |
| `unsupported_input_sample_rate` | `sample_rates_hz` without 24000 |
| `invalid_room_label` | a room label that is empty or over 32 characters |
| `incompatible_speech_ownership` | a `speech` block the gateway cannot honor |
| `owner_busy`, `owner_attachment_capacity`, `owner_capacity`, `owner_refused` | owner admission (above) |
| `audio_not_declared` | PCM from a client whose hello declared none (sent once per connection) |
| `satellite_off` | a `kind: satellite` client turned off in the Admin: its `hello` is refused before owner admission, and a bound one is sent this code and then closed (the one code that closes; satellite-controls.v1) |

Each frame family's own codes (`read_fetch_*`, `observe_*`, the dictation and avatar refusals) are in its contract or
in frontend-interfaces.

## Compatibility

- **Additive within 5.** A new optional field, a new frame `type`, a new feature name, or a new word in an enum
  that keeps a catch-all arm never moves the protocol number.
- **A reader is lenient.** A frontend ignores members and `type`s it does not know. The schema is the writer's view
  of this build (its `x-vulpine.reading`). A reader stays as lenient as the Rust types are.
- **A writer is careful.** A frontend sends a gated control only when the gateway's `hello` offered its feature. An
  older gateway answers a control it does not know with `invalid_json` and carries on.
- **Breaking.** Removing or retyping a field, renaming a `type`, or making an optional field required is protocol 6:
  `PROTOCOL_VERSION` moves, `frontend.v6.md` and `frontend.v6.schema.json` are written, and `MIN_PROTOCOL_VERSION`
  says how long 5 is still accepted.

## See also

- [JSON Schemas](schema/README.md): this wire's generated schema and how it is drift-tested.
- [admin.v6](admin.v6.md): the owner's Admin socket, which is not this wire.
- frontend-interfaces: the story of every frame added within 5.
- API surfaces: every interface with its stability label.
- (the satellite frontend skin: kinds, roles, speech ownership) and (semver and the hello's
  contract table).
