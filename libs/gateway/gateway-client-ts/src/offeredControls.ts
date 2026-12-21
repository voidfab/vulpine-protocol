import { OFFERED_CONTROLS, OFFERED_FIELDS, type ClientControl } from '@voidfab/vulpine-protocol';

/**
 * The additive client controls — wire frames newer than
 * the protocol's core — and the gateway feature (in its hello's `features`,
 * offered only) that says it reads each. A gateway whose hello lacks the
 * feature predates the control: it would refuse the frame as an invalid
 * control frame (`invalid_json`, an `error` the skin shows in its error
 * phase), so to it the control is never sent. Every send goes through
 * `controlOffered`.: the table is generated from
 * libs/gateway/gateway-protocol/src/offered.rs into @voidfab/vulpine-protocol's wire.ts;
 * a new additive control is one row there (then the bless), and a class
 * row below.
 */
export { OFFERED_CONTROLS, OFFERED_FIELDS };

/**
 * Every client control's class: `core` (the protocol's
 * own frames, read by every protocol-5 gateway) or `additive` (newer than
 * the core: sent only when the gateway offers its feature, a row in
 * OFFERED_CONTROLS). The type makes a new `ClientControl` variant a compile
 * error here until it is classed; tests/offeredControlsLint.test.ts checks
 * the additive set is exactly OFFERED_CONTROLS and every feature is one the
 * gateway offers (GATEWAY_FEATURES).
 */
export const CONTROL_CLASSES: Readonly<Record<ClientControl['type'], 'core' | 'additive'>> = Object.freeze({
  approval_deny: 'core',
  approval_redeem: 'core',
  audio_echo_risk_observed: 'core',
  audio_playback_finished: 'core',
  audio_playback_observed: 'core',
  audio_playback_reference_observed: 'core',
  avatar_action: 'additive',
  announce_taken: 'additive',
  avatar_receipt: 'additive',
  avatar_redeclare: 'additive',
  background_work_settled_ack: 'core',
  call: 'core',
  chip_tap: 'additive',
  client_stt: 'additive',
  device_audio_report: 'additive',
  dictation_erased: 'core',
  dictation_hold: 'core',
  dictation_inserted: 'core',
  dictation_review: 'core',
  dictation_tidy_request: 'core',
  end_session: 'core',
  file_fetch: 'additive',
  footprint_report: 'additive',
  frontend_tool_result: 'core',
  get_state: 'core',
  hello: 'core',
  herdr_command_confirmation: 'core',
  herdr_pane_focus_confirmation: 'core',
  inject_span: 'core',
  interrupt: 'core',
  invoke_tool: 'core',
  list_sessions: 'additive',
  media_route_report: 'additive',
  mood_feedback: 'core',
  motion_plan_switch: 'additive',
  needs_you_answer: 'additive',
  observe_session: 'additive',
  observed_answer: 'additive',
  peer_message_ack: 'additive',
  peer_message_send: 'additive',
  playback_done: 'core',
  playback_received: 'additive',
  presence_observation: 'additive',
  queue_clear: 'additive',
  queue_steer: 'additive',
  reading_control: 'core',
  render_receipt: 'additive',
  resume_playback: 'additive',
  rig_report: 'additive',
  satellite_control: 'core',
  screen_context_report: 'additive',
  sidecar_report: 'additive',
  speak: 'core',
  start_read: 'core',
  start_session: 'core',
  switch_model: 'core',
  talk_hold: 'additive',
  text_utterance: 'core',
  vad_hint: 'core',
  wake_relay: 'additive',
  wake_token: 'additive',
});

/** Whether a control of `type` may go to a gateway that offered `features`:
 * a core control always may; an additive one only when its feature is
 * offered. */
export function controlOffered(type: string, features: ReadonlySet<string>): boolean {
  if (!Object.hasOwn(OFFERED_CONTROLS, type)) return true;
  const feature = OFFERED_CONTROLS[type];
  return feature === undefined || features.has(feature);
}

/**
 * The additive MEMBERS of a control (newer
 * than the control itself), keyed `control.member`, and the gateway feature
 * that says it reads each (`OFFERED_FIELDS`, generated from
 * libs/gateway/gateway-protocol/src/offered.rs like `OFFERED_CONTROLS`). An older gateway
 * parses the control and drops the member, so the Core sets a member only
 * when its feature is offered (`fieldOffered`);
 * tests/offeredFieldsLint.test.ts checks every feature is one the gateway
 * offers. Whether `field` (`control.member`) may be set for a gateway that
 * offered `features`: a member the table does not name always may.
 */
export function fieldOffered(field: string, features: ReadonlySet<string>): boolean {
  if (!Object.hasOwn(OFFERED_FIELDS, field)) return true;
  const feature = OFFERED_FIELDS[field];
  return feature === undefined || features.has(feature);
}
