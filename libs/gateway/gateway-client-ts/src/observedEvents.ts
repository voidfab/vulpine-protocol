import type { ServerEvent } from '@voidfab/vulpine-protocol';
import {
  hasLoneSurrogate,
  hasUnsafeControlOrInvisible,
  hasUnsafeMultilineControlOrInvisible,
  isBoundedSingleLineWord,
  isBoundedUtf8Word,
  isPlainObject,
  normalizeBoundedInlineText,
  ownProp,
  utf8ByteLength,
} from '#textBoundary';
import type {
  HerdrCommandChallenge,
  HerdrPaneFocusChallenge,
  JsonRecord,
  ObservedCoreEvent,
  PersonaProfileInfo,
  SttLoadingEvent,
  SttRecoveredEvent,
  VoiceClientEvent,
  VoiceProfileInfo,
} from './clientTypes';
import { sanitizeDiagnosticString, sanitizeVoiceDiagnosticUrl } from './diagnostics';
import type { LinkFailureReason } from './linkState';
import { parseRenderFrame } from './presentation/renderFrame';
import {
  MAX_UTTERANCE_TEXT_BYTES,
  OBSERVED_SESSION_ID,
  WIRE_ERROR_CODE,
  collectOwnBounded,
  isUnitFinite,
  nonnegativeInteger,
  normalizeInboundReplaces,
  oneOf,
  parsePresenceEvent,
  sanitizeInboundSingleLine,
  sanitizeInboundText,
} from './wireBounds';

export const LIST_SESSIONS_REQUEST_ID = /^[A-Za-z0-9._:-]{1,64}$/;
export const UTTERANCE_ID = /^[A-Za-z0-9._:-]{1,64}$/;
export const MAX_TIMER_DELAY_MS = 86_400_000;
export { OBSERVED_SESSION_ID, WIRE_ERROR_CODE, nonnegativeInteger, oneOf };

export const INVOCATION_FEEDBACK_KINDS: ReadonlySet<string> = new Set([
  'armed',
  'acknowledged',
  'cancelled',
  'dropped_long_dump',
  'expired',
  'cleared',
  'refused_nearfield',
  'closed',
  'committed',
]);

const PRESENTATION_TURN_ID = /^[A-Za-z0-9._:-]{1,128}$/;
const BG_EVENT_ID = /^fox9-bg-event-[a-f0-9]{32}$/;
const BG_WORK_ID = /^fox9-work-[a-f0-9]{32}$/;
const MAX_BRAIN_UI_WORD_CHARS = 64;
const MAX_BRAIN_UI_TITLE_CHARS = 256;
const MAX_BRAIN_UI_TITLE_BYTES = 1024;
const MAX_BRAIN_UI_OPTION_CHARS = 128;
const MAX_BRAIN_UI_OPTION_BYTES = 512;
const MAX_BRAIN_UI_OPTIONS = 32;
const MAX_INBOUND_PERSONAS = 64;
const MAX_INBOUND_VOICES_PER_PERSONA = 64;

const BG_STATES = ['completed', 'cancelled', 'failed'] as const;
const HERDR_STATUSES = ['idle', 'working', 'blocked', 'done', 'unknown'] as const;
const HERDR_OUTCOMES = ['matched', 'timed_out', 'cancelled', 'unavailable', 'stale_generation'] as const;

export function isBoundedString(value: unknown, min: number, max: number): value is string {
  return typeof value === 'string'
    && value.length >= min
    && value.length <= max
    && !hasUnsafeControlOrInvisible(value)
    && !hasLoneSurrogate(value);
}

export function plainObjectEntries(value: unknown): JsonRecord | null {
  if (!isPlainObject(value)) return null;
  return Object.fromEntries(Object.entries(value));
}

export function parseSttRecovered(event: unknown): SttRecoveredEvent | null {
  if (!isPlainObject(event) || ownProp(event, 'type') !== 'stt_recovered') return null;
  const sessionId = ownProp(event, 'session_id');
  return typeof sessionId === 'string' && OBSERVED_SESSION_ID.test(sessionId) ? { session_id: sessionId } : {};
}

export function parseSttLoadState(event: unknown, type: 'stt_loading' | 'stt_ready'): SttLoadingEvent | null {
  if (!isPlainObject(event) || ownProp(event, 'type') !== type) return null;
  const sessionId = ownProp(event, 'session_id');
  return typeof sessionId === 'string' && OBSERVED_SESSION_ID.test(sessionId) ? { session_id: sessionId } : {};
}

type BrainUiEvent = Extract<VoiceClientEvent, { type: 'brain_ui_request' | 'brain_ui_answered' }>;

function brainUiAnsweredEvent(event: object): BrainUiEvent | null {
  const method = ownProp(event, 'method');
  const outcome = ownProp(event, 'outcome');
  const answeredBy = ownProp(event, 'answered_by');
  if (
    !isBoundedSingleLineWord(method, MAX_BRAIN_UI_WORD_CHARS)
    || !isBoundedSingleLineWord(outcome, MAX_BRAIN_UI_WORD_CHARS)
    || !isBoundedSingleLineWord(answeredBy, MAX_BRAIN_UI_WORD_CHARS)
  ) return null;
  return { type: 'brain_ui_answered', method, outcome, answeredBy };
}

function brainUiRequestEvent(event: object): BrainUiEvent | null {
  const method = ownProp(event, 'method');
  const title = sanitizeInboundSingleLine(ownProp(event, 'title'), MAX_BRAIN_UI_TITLE_CHARS, MAX_BRAIN_UI_TITLE_BYTES);
  if (!isBoundedSingleLineWord(method, MAX_BRAIN_UI_WORD_CHARS) || title.length === 0) {
    return null;
  }
  const options = collectOwnBounded(ownProp(event, 'options'), MAX_BRAIN_UI_OPTIONS, (option) => {
    const clean = sanitizeInboundSingleLine(option, MAX_BRAIN_UI_OPTION_CHARS, MAX_BRAIN_UI_OPTION_BYTES);
    return clean.length > 0 ? clean : null;
  });
  const rawTimeout = ownProp(event, 'timeout_ms');
  const timeoutMs = typeof rawTimeout === 'number' && Number.isFinite(rawTimeout) && rawTimeout >= 0
    ? Math.min(rawTimeout, MAX_TIMER_DELAY_MS)
    : 0;
  return { type: 'brain_ui_request', method, title, options, timeoutMs };
}

export function brainUiEvent(event: unknown): BrainUiEvent | null {
  if (!isPlainObject(event)) return null;
  const type = ownProp(event, 'type');
  if (type === 'brain_ui_answered') return brainUiAnsweredEvent(event);
  if (type === 'brain_ui_request') return brainUiRequestEvent(event);
  return null;
}

function observedPresence(event: object): Extract<VoiceClientEvent, { type: 'presence' }> | null {
  const presence = parsePresenceEvent(event);
  return presence ? { type: 'presence', presence } : null;
}

function isValidCompletedPayload(result: unknown, failure: unknown): boolean {
  if (typeof result !== 'string' || failure !== null) return false;
  if (hasUnsafeMultilineControlOrInvisible(result) || hasLoneSurrogate(result)) return false;
  const bytes = utf8ByteLength(result);
  return bytes >= 1 && bytes <= 4096;
}

function isValidFailedPayload(result: unknown, failure: unknown): boolean {
  return result === null && isBoundedString(failure, 1, 100);
}

function backgroundRetainedPayloadValid(state: 'completed' | 'cancelled' | 'failed', result: unknown, failure: unknown): boolean {
  if (state === 'completed') return isValidCompletedPayload(result, failure);
  if (state === 'failed') return isValidFailedPayload(result, failure);
  return result === null && failure === null;
}

function backgroundPayloadValid(frame: object, state: 'completed' | 'cancelled' | 'failed'): boolean {
  const retained = ownProp(frame, 'payload_retained');
  const result = ownProp(frame, 'result');
  const failure = ownProp(frame, 'failure');
  if (retained === false) return result === null && failure === null;
  if (retained === true) return backgroundRetainedPayloadValid(state, result, failure);
  return false;
}

function parseBackgroundIdentity(frame: object): { eventId: string; workId: string; continuityId: string } | null {
  const eventId = ownProp(frame, 'event_id');
  const workId = ownProp(frame, 'work_id');
  const continuityId = ownProp(frame, 'continuity_id');
  if (typeof eventId !== 'string' || !BG_EVENT_ID.test(eventId)) return null;
  if (typeof workId !== 'string' || !BG_WORK_ID.test(workId)) return null;
  if (!isBoundedString(continuityId, 1, 200) || hasUnsafeControlOrInvisible(continuityId)) return null;
  return { eventId, workId, continuityId };
}

function parseBackgroundTimingAndState(event: object) {
  const generation = ownProp(event, 'generation');
  const settledAtMs = ownProp(event, 'settled_at_ms');
  const state = ownProp(event, 'state');
  const payloadRetained = ownProp(event, 'payload_retained');
  if (!nonnegativeInteger(generation) || generation < 1 || !nonnegativeInteger(settledAtMs)) return null;
  if (!oneOf(state, BG_STATES) || typeof payloadRetained !== 'boolean' || !backgroundPayloadValid(event, state)) return null;
  return { generation, settledAtMs, state, payloadRetained };
}

export function backgroundWorkSettledEvent(event: unknown): Extract<VoiceClientEvent, { type: 'background_work_settled' }> | null {
  if (!isPlainObject(event) || ownProp(event, 'type') !== 'background_work_settled') return null;
  const identity = parseBackgroundIdentity(event);
  const meta = identity ? parseBackgroundTimingAndState(event) : null;
  if (!identity || !meta) return null;
  const result = ownProp(event, 'result');
  const failure = ownProp(event, 'failure');
  return {
    type: 'background_work_settled',
    ...identity,
    ...meta,
    ...(typeof result === 'string' ? { result } : {}),
    ...(typeof failure === 'string' ? { failure } : {}),
  };
}

function parseObservedConfidence(raw: unknown): number | null | undefined | false {
  if (raw === undefined || raw === null) return raw;
  if (typeof raw !== 'number') return false;
  return isUnitFinite(raw) ? raw : undefined;
}

function observedTranscript(frame: object): Extract<VoiceClientEvent, { type: 'user_transcript' }> | null {
  const sessionId = ownProp(frame, 'session_id');
  const text = sanitizeInboundText(ownProp(frame, 'text'), MAX_UTTERANCE_TEXT_BYTES);
  const final = ownProp(frame, 'final');
  const confidence = parseObservedConfidence(ownProp(frame, 'confidence'));
  if (typeof sessionId !== 'string' || !OBSERVED_SESSION_ID.test(sessionId) || text === null || typeof final !== 'boolean' || confidence === false) {
    return null;
  }
  const utteranceId = ownProp(frame, 'utterance_id');
  const replaces = normalizeInboundReplaces(ownProp(frame, 'replaces'));
  return {
    type: 'user_transcript',
    sessionId,
    text,
    final,
    confidence,
    ...(typeof utteranceId === 'string' && UTTERANCE_ID.test(utteranceId) ? { utteranceId } : {}),
    ...(replaces ? { replaces } : {}),
  };
}

function resolveObservedCharacter(persona: unknown, character: unknown): string | null | undefined {
  const cleanPersona = normalizeBoundedInlineText(persona, 128, 512);
  const cleanCharacter = character === null ? null : normalizeBoundedInlineText(character, 128, 512) ?? undefined;
  return cleanPersona ?? cleanCharacter;
}

function observedTurnStarted(frame: object): Extract<VoiceClientEvent, { type: 'turn_started' | 'turn_completed' }> | null {
  const turnId = ownProp(frame, 'turn_id');
  const character = ownProp(frame, 'character');
  const persona = ownProp(frame, 'persona');
  if (typeof turnId !== 'string' || !PRESENTATION_TURN_ID.test(turnId)) return null;
  if ((character != null && typeof character !== 'string') || (persona != null && typeof persona !== 'string')) return null;
  return { type: 'turn_started', turnId, character: resolveObservedCharacter(persona, character) };
}

function observedTurnCompleted(frame: object): Extract<VoiceClientEvent, { type: 'turn_started' | 'turn_completed' }> | null {
  const turnId = ownProp(frame, 'turn_id');
  return typeof turnId === 'string' && PRESENTATION_TURN_ID.test(turnId) ? { type: 'turn_completed', turnId } : null;
}

function observedAssistantDelta(frame: object): Extract<VoiceClientEvent, { type: 'assistant_delta' }> | null {
  const turnId = ownProp(frame, 'turn_id');
  const delta = sanitizeInboundText(ownProp(frame, 'delta'), MAX_UTTERANCE_TEXT_BYTES);
  return typeof turnId === 'string' && PRESENTATION_TURN_ID.test(turnId) && delta !== null
    ? { type: 'assistant_delta', turnId, delta }
    : null;
}

function observedRender(frame: object): Extract<VoiceClientEvent, { type: 'render' }> | null {
  const render = parseRenderFrame(frame);
  return render ? { type: 'render', render } : null;
}

const OBSERVED_CORE_PARSERS: Readonly<Record<string, (frame: object) => ObservedCoreEvent | null>> = {
  user_transcript: observedTranscript,
  turn_started: observedTurnStarted,
  turn_completed: observedTurnCompleted,
  assistant_delta: observedAssistantDelta,
  brain_ui_request: brainUiEvent,
  brain_ui_answered: brainUiEvent,
  presence: observedPresence,
  render: observedRender,
  background_work_settled: backgroundWorkSettledEvent,
};

export function observedCoreEvent(event: unknown): ObservedCoreEvent | null {
  if (!isPlainObject(event)) return null;
  const type = ownProp(event, 'type');
  if (typeof type !== 'string') return null;
  const parser = ownProp(OBSERVED_CORE_PARSERS, type);
  return typeof parser === 'function' ? parser(event) : null;
}

export function gatewayErrorEvent(frame: unknown): Extract<VoiceClientEvent, { type: 'error' }> | null {
  if (!isPlainObject(frame) || ownProp(frame, 'type') !== 'error') return null;
  const code = ownProp(frame, 'code');
  const message = ownProp(frame, 'message');
  if (typeof code !== 'string' || code.trim().length === 0 || typeof message !== 'string' || code.startsWith('owner_')) {
    return null;
  }
  return {
    type: 'error',
    message: sanitizeDiagnosticString(`${code}: ${message}`),
    ...(WIRE_ERROR_CODE.test(code) ? { code } : {}),
  };
}

function isLoopbackHost(host: string): boolean {
  return host === 'localhost' || host === '::1' || host.startsWith('127.');
}

const LAN_HOST_PATTERNS = [/^10\./, /^192\.168\./, /^172\.(1[6-9]|2\d|3[01])\./, /^169\.254\./, /^f[cd][0-9a-f]{2}:/, /^fe80:/, /\.local$/] as const;

function isLanHost(host: string): boolean {
  return LAN_HOST_PATTERNS.some((pattern) => pattern.test(host));
}

export function gatewayRouteKind(url: string): 'loopback' | 'lan' | 'remote' | 'invalid' {
  if (typeof url !== 'string') return 'invalid';
  let host: string;
  try {
    host = new URL(url).hostname.toLowerCase();
  } catch {
    // REASON: unparseable gateway URLs are classified as invalid route kind.
    return 'invalid';
  }
  if (host.startsWith('[') && host.endsWith(']')) host = host.slice(1, -1);
  if (isLoopbackHost(host)) return 'loopback';
  return isLanHost(host) ? 'lan' : 'remote';
}

export function reconnectWaitMs(stepMs: number, jitter: () => number = Math.random): number {
  if (!Number.isFinite(stepMs) || stepMs <= 0) return 0;
  let raw = 1;
  try {
    raw = jitter();
  } catch {
    /* REASON: caller-supplied jitter callback may throw */
    raw = 1;
  }
  const unit = Number.isFinite(raw) ? Math.min(Math.max(raw, 0), 1) : 1;
  return Math.round(stepMs / 2 + (stepMs / 2) * unit);
}

export function normalizeReconnectBounds(initialMs?: number, maxMs?: number): { initial: number; max: number } {
  const initial = typeof initialMs === 'number' && Number.isFinite(initialMs) && initialMs >= 0
    ? Math.min(initialMs, MAX_TIMER_DELAY_MS)
    : 1000;
  const max = typeof maxMs === 'number' && Number.isFinite(maxMs) && maxMs >= 0
    ? Math.min(Math.max(maxMs, initial), MAX_TIMER_DELAY_MS)
    : Math.min(Math.max(15000, initial), MAX_TIMER_DELAY_MS);
  return { initial, max };
}

export function normalizeTimerMs(value: number | undefined, fallback: number, allowDisable: boolean): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  if (value <= 0) return allowDisable ? 0 : fallback;
  return Math.min(value, MAX_TIMER_DELAY_MS);
}

export function isValidHerdrLifecycle(event: Extract<ServerEvent, { type: 'herdr_agent_lifecycle' }>): boolean {
  const status = ownProp(event, 'status');
  const continuityId = ownProp(event, 'continuity_id');
  const target = ownProp(event, 'target');
  const paneId = ownProp(event, 'pane_id');
  if (!oneOf(status, HERDR_STATUSES) || !isBoundedString(continuityId, 0, 200)) return false;
  if (!isBoundedString(target, 1, 200) || !isBoundedString(paneId, 1, 200)) return false;
  return nonnegativeInteger(ownProp(event, 'observer_generation'))
    && nonnegativeInteger(ownProp(event, 'observed_at_ms'))
    && typeof ownProp(event, 'fresh') === 'boolean'
    && typeof ownProp(event, 'terminal') === 'boolean';
}

function isProfileWordId(value: unknown): value is string {
  return isBoundedUtf8Word(value, 80, 256) && !/\s/.test(value);
}

function normalizeVoiceProfile(raw: unknown): VoiceProfileInfo | null {
  if (!isPlainObject(raw)) return null;
  const id = ownProp(raw, 'id');
  const label = sanitizeInboundSingleLine(ownProp(raw, 'label'), 128, 512);
  if (!isProfileWordId(id) || label.length === 0) return null;
  const desc = ownProp(raw, 'description');
  const cleanDesc = desc === null ? null : sanitizeInboundSingleLine(desc, 256, 1024);
  return { id, label, ...(cleanDesc === null || cleanDesc.length > 0 ? { description: cleanDesc } : {}) };
}

function normalizePersonaProfile(raw: unknown): PersonaProfileInfo | null {
  if (!isPlainObject(raw)) return null;
  const id = ownProp(raw, 'id');
  const displayName = sanitizeInboundSingleLine(ownProp(raw, 'display_name'), 128, 512);
  const voices = ownProp(raw, 'voices');
  if (!isProfileWordId(id) || displayName.length === 0 || !Array.isArray(voices)) return null;
  const cleanVoices = collectOwnBounded(voices, MAX_INBOUND_VOICES_PER_PERSONA, normalizeVoiceProfile);
  const defaultVoice = ownProp(raw, 'default_voice');
  const cleanDefault = defaultVoice === null ? null : isProfileWordId(defaultVoice) ? defaultVoice : undefined;
  return {
    id,
    displayName,
    voices: cleanVoices,
    ...(cleanDefault !== undefined ? { defaultVoice: cleanDefault } : {}),
  };
}

export function normalizePersonas(raw: unknown): PersonaProfileInfo[] {
  return collectOwnBounded(raw, MAX_INBOUND_PERSONAS, normalizePersonaProfile);
}

export function isValidHerdrWaitSettlement(event: Extract<ServerEvent, { type: 'herdr_semantic_wait_settled' }>): boolean {
  const outcome = ownProp(event, 'outcome');
  const agentStatus = ownProp(event, 'agent_status');
  if (!oneOf(outcome, HERDR_OUTCOMES)) return false;
  if (agentStatus !== null && !oneOf(agentStatus, HERDR_STATUSES)) return false;
  return isBoundedString(ownProp(event, 'wait_id'), 1, 100)
    && isBoundedString(ownProp(event, 'target'), 1, 200)
    && isBoundedString(ownProp(event, 'pane_id'), 1, 200)
    && isBoundedString(ownProp(event, 'continuity_id'), 0, 200)
    && nonnegativeInteger(ownProp(event, 'observer_generation'));
}

function parseHerdrChallengeBase(
  event: object,
  expectedAction: string,
  sessionId: string,
): { paneId: string; sessionId: string; nonce: string; expiresAtMs: number } | null {
  const action = ownProp(event, 'action');
  const capability = ownProp(event, 'capability');
  const eventSessionId = ownProp(event, 'session_id');
  const paneId = ownProp(event, 'pane_id');
  const nonce = ownProp(event, 'nonce');
  const expiresAtMs = ownProp(event, 'expires_at_ms');
  if (!sessionId || action !== expectedAction || capability !== expectedAction || eventSessionId !== sessionId) {
    return null;
  }
  if (!isBoundedString(paneId, 1, 200) || !isBoundedString(nonce, 1, 512) || !nonnegativeInteger(expiresAtMs)) {
    return null;
  }
  return { paneId, sessionId: eventSessionId, nonce, expiresAtMs };
}

export function parseHerdrPaneFocusChallenge(
  event: Extract<ServerEvent, { type: 'herdr_pane_focus_confirmation_requested' }>,
  sessionId: string,
): HerdrPaneFocusChallenge | null {
  const base = parseHerdrChallengeBase(event, 'herdr.pane.focus', sessionId);
  return base ? { action: 'herdr.pane.focus', capability: 'herdr.pane.focus', ...base } : null;
}

export function parseHerdrCommandChallenge(
  event: Extract<ServerEvent, { type: 'herdr_command_confirmation_requested' }>,
  sessionId: string,
): HerdrCommandChallenge | null {
  const base = parseHerdrChallengeBase(event, 'herdr.pane.command', sessionId);
  const ownershipId = ownProp(event, 'ownership_id');
  const recipe = ownProp(event, 'recipe');
  if (!base || !isBoundedString(ownershipId, 1, 200)) return null;
  if (recipe !== 'working_directory' && recipe !== 'git_status_short') return null;
  return { action: 'herdr.pane.command', capability: 'herdr.pane.command', ownershipId, recipe, ...base };
}

export function linkFailureError(reason: LinkFailureReason, url: string): Extract<VoiceClientEvent, { type: 'error' }> {
  const at = sanitizeVoiceDiagnosticUrl(url);
  return reason === 'unreachable'
    ? { type: 'error', message: `Could not connect to Rust Voice Gateway at ${at}`, reason }
    : { type: 'error', message: `Rust Voice Gateway at ${at} took the socket but never said hello`, reason };
}
