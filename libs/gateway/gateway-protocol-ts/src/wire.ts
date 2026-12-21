// Generated from libs/gateway/gateway-protocol/src/offered.rs (DX7). Never hand-edited: change the Rust, then
// VULPINE_BLESS_WIRE_TS=1 cargo test -p vulpine-protocol --test wire_ts_in_sync
// It imports nothing, so plain Node (the satellite bridge) loads it as well as a bundler.

/** Protocol 5 retains optional features and requires owner/mode receipts. */
export const PROTOCOL_VERSION = 5 as const;
/** Feature negotiation cannot waive mandatory protocol-5 owner/mode validation. */
export const MIN_PROTOCOL_VERSION = 5 as const;
/** The Admin socket's own version (owner-only). */
export const ADMIN_PROTOCOL_VERSION = 6 as const;

/** The additive client controls and the gateway feature (in its hello's `features`) that says it reads each:
 * to a gateway that did not offer the feature the control is never sent. */
export const OFFERED_CONTROLS: Readonly<Record<string, string>> = Object.freeze({
  render_receipt: 'render_receipt',
  avatar_action: 'avatar_action',
  rig_report: 'rig_report',
  observe_session: 'observe_session',
  footprint_report: 'footprint_report',
  avatar_receipt: 'avatar_receipt',
  avatar_redeclare: 'avatar_redeclare',
  observed_answer: 'observed_answer',
  list_sessions: 'list_sessions',
  sidecar_report: 'sidecar_report',
  media_route_report: 'media_route_report',
  screen_context_report: 'screen_context_report',
  motion_plan_switch: 'motion_plan_switch',
  resume_playback: 'resume_playback',
  playback_received: 'playback_received',
  file_fetch: 'file_fetch',
  presence_observation: 'presence_observation',
  chip_tap: 'chip_tap',
  wake_token: 'wake_token',
  announce_taken: 'announce_link',
  needs_you_answer: 'needs_you',
  wake_relay: 'wake_relay',
  device_audio_report: 'device_audio_report',
  talk_hold: 'talk_hold',
  peer_message_send: 'peer_messages',
  peer_message_ack: 'peer_messages',
  client_stt: 'client_speech_slots',
  queue_steer: 'steer_queue',
  queue_clear: 'steer_queue',
});

/** The additive members of a control, keyed `control.member`, and the gateway feature that says it reads
 * each: an older gateway drops the member, so it is set only when the feature is offered. */
export const OFFERED_FIELDS: Readonly<Record<string, string>> = Object.freeze({
  'list_sessions.request_id': 'list_sessions_request_id',
  'text_utterance.capture': 'capture_attachment',
});
