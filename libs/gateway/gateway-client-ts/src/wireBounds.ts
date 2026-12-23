import type {
  CaptureAttachment,
  ClientControl,
  PlaybackOutputStall,
  PlaybackPlayoutReport,
  PlaybackResidualMetrics,
  ServerEvent,
} from '@voidfab/vulpine-protocol';
import {
  hasLoneSurrogate,
  hasUnsafeControlOrInvisible,
  hasUnsafeMultilineControlOrInvisible,
  isBoundedUtf8Word,
  isPlainObject,
  normalizeBoundedInlineText,
  ownProp,
  stripUnsafeEscapesAndInvisibles,
  utf8ByteLength,
} from '#textBoundary';
import type {
  ChipClearedEvent,
  ChipEvent,
  MoodEvent,
  PresenceState,
  ProcedureEvent,
  ReadinessEvent,
  SessionLifecycleEvent,
  SignedApprovalEvent,
  StateSnapshot,
  SttErrorEvent,
  VoiceClientEvent,
} from './clientTypes';
import { sanitizeDiagnosticString } from './diagnostics';

export const OBSERVED_SESSION_ID = /^[A-Za-z0-9._:-]{1,64}$/;
export const WIRE_ERROR_CODE = /^[a-z][a-z0-9_]{0,63}$/;

export function oneOf<T extends string>(value: unknown, values: readonly T[]): value is T {
  return values.some((candidate) => candidate === value);
}

export function nonnegativeInteger(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

export function collectOwnBounded<T>(
  raw: unknown,
  max: number,
  parse: (item: unknown) => T | null,
): T[] {
  if (!Array.isArray(raw)) return [];
  const limit = Math.min(raw.length, max);
  const out: T[] = [];
  for (let i = 0; i < limit; i += 1) {
    if (!Object.hasOwn(raw, i)) continue;
    const item = parse(raw[i]);
    if (item !== null) out.push(item);
  }
  return out;
}

export const MAX_APPROVAL_ID_BYTES = 128;
const MAX_APPROVAL_NONCE_BYTES = 256;
const MAX_APPROVAL_SIG_BYTES = 4096;
export const QUEUE_STEER_MAX_CHARS = 2000;
export const QUEUE_STEER_MAX_BYTES = 8000;
const MAX_INJECT_SPAN_ID_CHARS = 64;
const MAX_INJECT_SPAN_ID_BYTES = 256;
export const MAX_UTTERANCE_TEXT_CHARS = 16_000;
export const MAX_UTTERANCE_TEXT_BYTES = 64_000;
export const MAX_SPEAK_TEXT_CHARS = 16_000;
export const MAX_SPEAK_TEXT_BYTES = 64_000;
const MAX_SPEAK_ROOM_CHARS = 64;
const MAX_SPEAK_ROOM_BYTES = 256;
export const MAX_MOOD_TURN_ID_CHARS = 128;
export const MAX_MOOD_TURN_ID_BYTES = 512;
export const MAX_AVATAR_SESSION_ID_BYTES = 64;
export const MAX_MODEL_CHARS = 256;
export const MAX_MODEL_BYTES = 1024;
const MAX_ROOM_LABEL_CHARS = 32;
const MAX_ROOM_LABEL_BYTES = 128;
export const MAX_OBSERVE_SESSION_ID_CHARS = 64;
export const MAX_OBSERVE_SESSION_ID_BYTES = 64;
const MAX_READ_URL_BYTES = 8_192;
const MAX_READ_TEXT_BYTES = 256 * 1024;
export const MAX_REQUEST_ID_CHARS = 64;
export const MAX_REQUEST_ID_BYTES = 256;
export const MAX_TOOL_NAME_CHARS = 64;
export const MAX_TOOL_NAME_BYTES = 64;
export const MAX_TOOL_TIMEOUT_SECS = 0xffff_ffff;
const MAX_PLAYBACK_ID_CHARS = 128;
const MAX_PLAYBACK_ID_BYTES = 512;
export const MAX_PLAYED_MS = 1e12;
const MAX_U32 = 0xffff_ffff;
const MIN_I32 = -0x8000_0000;
const MAX_I32 = 0x7fff_ffff;
export const MAX_INBOUND_MODELS = 128;
const MAX_INBOUND_STATE_CHIPS = 64;
const MAX_INBOUND_STATE_FEATURES = 128;
const MAX_INBOUND_TOOL_MESSAGE_BYTES = 2048;
const MAX_INBOUND_READING_SEGMENT_BYTES = 16_384;

const PROFILE_ID = /^[A-Za-z0-9_-][A-Za-z0-9._-]{0,79}$/;
const PRESENTATION_TURN_ID = /^[A-Za-z0-9._:-]{1,128}$/;
export const DECIMAL_NONNEG_INT = /^(?:0|[1-9]\d{0,15})$/;

const SIGNED_APPROVAL_STATES = ['pending', 'approved', 'denied', 'refused', 'expired'] as const;
const PLAYBACK_STALL_EDGES = ['first_edge', 'mid_reply', 'unknown'] as const;
const PLAYBACK_OUTPUT_STATES = ['running', 'suspended', 'closed', 'interrupted', 'other'] as const;
const PRESENCE_PHASES = ['idle', 'listening', 'armed', 'thinking', 'speaking'] as const;
const PRESENCE_RADIO_MODES = ['off', 'shadow', 'cancel_assistant'] as const;
const PRESENCE_ANCHORS = ['operator', 'room'] as const;
const PRESENCE_SOURCES = ['none', 'operator', 'gateway_report', 'direct_readout', 'background_relay', 'herdr_notice'] as const;
const BRAIN_TOOL_OUTCOMES = ['ok', 'error'] as const;
const PANEL_SHAPES = ['card', 'chart', 'page'] as const;
const READINESS_OWNERS = ['invocation', 'tts', 'stt'] as const;
const READINESS_STATES = ['ready', 'degraded'] as const;
const READINESS_REASONS = ['wake_failed_open', 'text_only', 'qualification_failed'] as const;
const SESSION_LIFECYCLE_STAGES = ['starting', 'started', 'start_rejected', 'rotating', 'closing', 'closed'] as const;
const SESSION_CLOSE_CAUSES = ['end_session', 'gateway_stop'] as const;
const SESSION_CLOSE_OUTCOMES = ['succeeded', 'failed', 'timed_out', 'cleanup_uncertain'] as const;
const PROCEDURE_WORDS = ['alias', 'roger', 'cancel', 'sitrep', 'niner_over', 'over_and_out', 'start_over', 'stand_by'] as const;
const PROCEDURE_OUTCOMES = ['heard', 'completed', 'refused', 'blocked'] as const;
const MOOD_SOURCES = ['brain', 'render'] as const;
const CHIP_KINDS = ['radio', 'mood', 'alarm'] as const;
const CHIP_TONES = ['armed', 'ok', 'lost', 'info', 'mood'] as const;
const CHIP_ACTIONS = ['run_as_turn', 'undo', 'snooze'] as const;
const CHIP_CLEAR_REASONS = ['expired', 'superseded', 'consumed'] as const;

export const INVOCATION_TERMINAL_REASONS: ReadonlySet<string> = new Set([
  'acknowledged', 'cancelled', 'committed', 'discarded', 'expired', 'cleared', 'radio_closed',
]);
const STT_ERROR_REASONS: ReadonlySet<string> = new Set([
  'transport_closed', 'transport_read_failed', 'duplicate_ready',
]);

export function isU32(value: unknown): value is number {
  return nonnegativeInteger(value) && value <= MAX_U32;
}

function isI32(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= MIN_I32 && value <= MAX_I32;
}

export function isUnitFinite(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 && value <= 1;
}

export function isValidPlaybackId(value: unknown): value is string {
  return isBoundedUtf8Word(value, MAX_PLAYBACK_ID_CHARS, MAX_PLAYBACK_ID_BYTES) && !/\s/.test(value);
}

export function isValidInjectSpanId(value: unknown): value is string {
  return isBoundedUtf8Word(value, MAX_INJECT_SPAN_ID_CHARS, MAX_INJECT_SPAN_ID_BYTES);
}

function isSafePassthroughId(value: unknown, maxChars: number, maxBytes: number): value is string {
  return isBoundedUtf8Word(value, maxChars, maxBytes) && !/\s/.test(value);
}

function isSafePresentationTurnId(value: unknown): value is string {
  return typeof value === 'string' && PRESENTATION_TURN_ID.test(value);
}

export function isBoundedApprovalField(value: unknown, maxBytes: number): value is string {
  return typeof value === 'string'
    && value.length > 0
    && value.trim().length > 0
    && !hasUnsafeControlOrInvisible(value)
    && utf8ByteLength(value) <= maxBytes;
}

export function sanitizeInboundText(raw: unknown, maxBytes: number): string | null {
  if (typeof raw !== 'string' || utf8ByteLength(raw) > maxBytes) return null;
  const clean = stripUnsafeEscapesAndInvisibles(raw, 'preserve-whitespace');
  if (raw.length > 0 && clean.length === 0) return null;
  return clean;
}

export function sanitizeInboundSingleLine(raw: unknown, maxChars: number, maxBytes: number): string {
  if (typeof raw !== 'string') return '';
  const clean = stripUnsafeEscapesAndInvisibles(raw, 'space').trim();
  if (clean.length === 0 || [...clean].length > maxChars || utf8ByteLength(clean) > maxBytes) return '';
  return clean;
}

export function sanitizeInboundReason(raw: unknown, fallback = 'unknown'): string {
  if (typeof raw !== 'string') return fallback;
  const clean = sanitizeDiagnosticString(raw).trim();
  return clean.length > 0 ? clean : fallback;
}

export function normalizeInboundReplaces(raw: unknown): { fromLine: number; toLine: number } | undefined {
  if (!isPlainObject(raw)) return undefined;
  const fromLine = ownProp(raw, 'from_line');
  const toLine = ownProp(raw, 'to_line');
  return isU32(fromLine) && isU32(toLine) && toLine >= fromLine ? { fromLine, toLine } : undefined;
}

export function normalizeOptionalRequestId(requestId: unknown): string | undefined | null {
  if (requestId === undefined) return undefined;
  if (typeof requestId !== 'string') return null;
  if (hasUnsafeControlOrInvisible(requestId) || hasLoneSurrogate(requestId)) return null;
  const trimmed = requestId.trim();
  if (trimmed.length === 0) return undefined;
  if ([...trimmed].length > MAX_REQUEST_ID_CHARS || utf8ByteLength(trimmed) > MAX_REQUEST_ID_BYTES) return null;
  return trimmed;
}

export function normalizeOptionalReadUrl(value: unknown): string | undefined | null {
  if (value === undefined) return undefined;
  if (typeof value !== 'string' || hasUnsafeControlOrInvisible(value) || hasLoneSurrogate(value)) return null;
  const trimmed = value.trim();
  if (trimmed.length === 0) return undefined;
  return utf8ByteLength(trimmed) <= MAX_READ_URL_BYTES ? trimmed : null;
}

export function normalizeOptionalReadText(value: unknown): string | undefined | null {
  if (value === undefined) return undefined;
  if (typeof value !== 'string' || hasUnsafeMultilineControlOrInvisible(value) || hasLoneSurrogate(value)) return null;
  const trimmed = value.trim();
  if (trimmed.length === 0) return undefined;
  return utf8ByteLength(trimmed) <= MAX_READ_TEXT_BYTES ? trimmed : null;
}

export function normalizeCaptureText(text: unknown): string | null {
  if (typeof text !== 'string') return null;
  if (hasUnsafeMultilineControlOrInvisible(text) || hasLoneSurrogate(text)) return null;
  const trimmed = text.trim();
  if (trimmed.length === 0) return 'Look at this.';
  if ([...trimmed].length > MAX_UTTERANCE_TEXT_CHARS || utf8ByteLength(trimmed) > MAX_UTTERANCE_TEXT_BYTES) return null;
  return trimmed;
}

export function isValidCaptureAttachmentShape(capture: unknown): capture is CaptureAttachment {
  if (!isPlainObject(capture)) return false;
  return isPlainObject(ownProp(capture, 'manifest')) && Array.isArray(ownProp(capture, 'images'));
}

export function normalizeRoomLabel(value: string | null | undefined): string | null {
  if (value === null || value === undefined) return '';
  if (typeof value !== 'string') return null;
  if (hasUnsafeControlOrInvisible(value) || hasLoneSurrogate(value)) return null;
  const next = value.trim().toLowerCase();
  if (next.length === 0) return '';
  if ([...next].length > MAX_ROOM_LABEL_CHARS || utf8ByteLength(next) > MAX_ROOM_LABEL_BYTES) return null;
  return next;
}

export function normalizeProfileId(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  if (hasUnsafeControlOrInvisible(value) || hasLoneSurrogate(value)) return null;
  const trimmed = value.trim();
  return PROFILE_ID.test(trimmed) ? trimmed : null;
}

export function normalizeSpeakRoom(room: string | undefined): string | undefined | null {
  if (room === undefined) return undefined;
  if (typeof room !== 'string') return null;
  if (hasUnsafeControlOrInvisible(room) || hasLoneSurrogate(room)) return null;
  const target = room.trim();
  if (target.length === 0) return undefined;
  if (target.startsWith('-') || [...target].length > MAX_SPEAK_ROOM_CHARS || utf8ByteLength(target) > MAX_SPEAK_ROOM_BYTES) {
    return null;
  }
  return target;
}

function normalizeInboundReadingOptionalText(raw: unknown, maxBytes: number, multiline: boolean): string | null | undefined {
  if (raw === undefined || raw === null) return null;
  if (typeof raw !== 'string' || utf8ByteLength(raw) > maxBytes) return undefined;
  const bad = multiline ? hasUnsafeMultilineControlOrInvisible(raw) : hasUnsafeControlOrInvisible(raw);
  return bad || hasLoneSurrogate(raw) ? undefined : raw;
}

function normalizePlaybackOutputStall(value: unknown): PlaybackOutputStall | undefined | null {
  if (value === undefined || value === null) return undefined;
  if (!isPlainObject(value)) return null;
  const edge = ownProp(value, 'edge');
  const lagMs = ownProp(value, 'lag_ms');
  const contextState = ownProp(value, 'context_state');
  if (!oneOf(edge, PLAYBACK_STALL_EDGES) || !isI32(lagMs) || !oneOf(contextState, PLAYBACK_OUTPUT_STATES)) return null;
  return { edge, lag_ms: lagMs, context_state: contextState };
}

function parsePlayoutCounters(value: object) {
  const chunks = ownProp(value, 'chunks');
  const gaps = ownProp(value, 'gaps');
  const gapMs = ownProp(value, 'gap_ms');
  const maxGapMs = ownProp(value, 'max_gap_ms');
  const minBufferAheadMs = ownProp(value, 'min_buffer_ahead_ms');
  if (!isU32(chunks) || !isU32(gaps) || !isU32(gapMs) || !isU32(maxGapMs) || !isU32(minBufferAheadMs)) return null;
  return { chunks, gaps, gap_ms: gapMs, max_gap_ms: maxGapMs, min_buffer_ahead_ms: minBufferAheadMs };
}

function isValidOptionalU32(value: unknown): boolean {
  return value === undefined || value === null || isU32(value);
}

export function normalizePlaybackPlayoutReport(value: unknown): PlaybackPlayoutReport | undefined | null {
  if (value === undefined) return undefined;
  if (!isPlainObject(value)) return null;
  const counters = parsePlayoutCounters(value);
  if (!counters) return null;
  const outputStalled = normalizePlaybackOutputStall(ownProp(value, 'output_stalled'));
  const drains = ownProp(value, 'drains');
  if (outputStalled === null || !isValidOptionalU32(drains)) return null;
  return {
    ...counters,
    ...(outputStalled ? { output_stalled: outputStalled } : {}),
    ...(typeof drains === 'number' ? { drains } : {}),
  };
}

export type NormalizedMicFrameInput = {
  pcm16: ArrayBuffer;
  float32: Float32Array;
  turnId: string | null;
  playbackId: string | null;
  active: boolean;
  echoRisk: boolean | undefined;
  calibrated: boolean | undefined;
  samples: Float32Array;
  playedMs: number | undefined;
  mediaChunks: number | undefined;
};

function parseMicPlaybackFlags(playback: object) {
  const active = ownProp(playback, 'active');
  const echoRisk = ownProp(playback, 'echoRisk');
  const calibrated = ownProp(playback, 'calibrated');
  const samples = ownProp(playback, 'samples');
  if (typeof active !== 'boolean' || !(samples instanceof Float32Array)) return null;
  if ((echoRisk !== undefined && typeof echoRisk !== 'boolean') || (calibrated !== undefined && typeof calibrated !== 'boolean')) {
    return null;
  }
  return { active, echoRisk, calibrated, samples };
}

function parseMicPlaybackLease(
  playback: object,
  requiresLease: boolean,
): { turnId: string | null; playbackId: string | null } | null {
  const rawTurnId = ownProp(playback, 'turnId');
  const rawPlaybackId = ownProp(playback, 'playbackId');
  const turnId = isValidPlaybackId(rawTurnId) ? rawTurnId : null;
  const playbackId = isValidPlaybackId(rawPlaybackId) ? rawPlaybackId : null;
  if (requiresLease && (!turnId || !playbackId)) return null;
  return { turnId, playbackId };
}

function optionalNumberProp(obj: object, key: string): number | undefined {
  const value = ownProp(obj, key);
  return typeof value === 'number' ? value : undefined;
}

export function normalizeMicrophoneFrameInput(frame: unknown, playback: unknown): NormalizedMicFrameInput | null {
  if (!isPlainObject(frame) || !isPlainObject(playback)) return null;
  const pcm16 = ownProp(frame, 'pcm16');
  const float32 = ownProp(frame, 'float32');
  const flags = parseMicPlaybackFlags(playback);
  if (!(pcm16 instanceof ArrayBuffer) || !(float32 instanceof Float32Array) || !flags) return null;
  const lease = parseMicPlaybackLease(playback, flags.active || Boolean(flags.echoRisk));
  if (!lease) return null;
  return {
    pcm16,
    float32,
    ...lease,
    ...flags,
    playedMs: optionalNumberProp(playback, 'playedMs'),
    mediaChunks: optionalNumberProp(playback, 'mediaChunks'),
  };
}

function parseResidualLevels(value: object) {
  const correlation = ownProp(value, 'correlation');
  const residualRms = ownProp(value, 'residual_rms');
  const inputRms = ownProp(value, 'input_rms');
  if (!isUnitFinite(correlation) || !isUnitFinite(residualRms) || !isUnitFinite(inputRms)) return null;
  return { correlation, residual_rms: residualRms, input_rms: inputRms };
}

export function normalizePlaybackResidualMetrics(value: unknown): PlaybackResidualMetrics | undefined | null {
  if (value === undefined) return undefined;
  if (!isPlainObject(value)) return null;
  const levels = parseResidualLevels(value);
  const referenceValid = ownProp(value, 'reference_valid');
  const frameSamples = ownProp(value, 'frame_samples');
  const echoDelaySamples = ownProp(value, 'echo_delay_samples');
  if (!levels || typeof referenceValid !== 'boolean' || !isU32(frameSamples) || !isValidOptionalU32(echoDelaySamples)) {
    return null;
  }
  return {
    ...levels,
    reference_valid: referenceValid,
    frame_samples: frameSamples,
    ...(typeof echoDelaySamples === 'number' ? { echo_delay_samples: echoDelaySamples } : {}),
  };
}

function parsePresenceCoreFields(event: object) {
  const bound = ownProp(event, 'bound');
  const phase = ownProp(event, 'phase');
  const radioMode = ownProp(event, 'radio_mode');
  const source = ownProp(event, 'source');
  const reason = ownProp(event, 'reason');
  if (typeof bound !== 'boolean' || !oneOf(phase, PRESENCE_PHASES) || !oneOf(radioMode, PRESENCE_RADIO_MODES)) return null;
  if (!oneOf(source, PRESENCE_SOURCES) || !isSafePassthroughId(reason, 128, 256)) return null;
  return { bound, phase, radio_mode: radioMode, source, reason };
}

function parsePresenceTimingFields(event: object) {
  const idleS = ownProp(event, 'idle_s');
  const lastActivityAtMs = ownProp(event, 'last_activity_at_ms');
  const seq = ownProp(event, 'seq');
  const anchor = ownProp(event, 'anchor');
  const turnId = ownProp(event, 'turn_id');
  if (!nonnegativeInteger(idleS) || !nonnegativeInteger(lastActivityAtMs) || !nonnegativeInteger(seq)) return null;
  if ((anchor !== null && !oneOf(anchor, PRESENCE_ANCHORS)) || (turnId !== null && !isSafePresentationTurnId(turnId))) {
    return null;
  }
  return { idle_s: idleS, last_activity_at_ms: lastActivityAtMs, seq, anchor, turn_id: turnId };
}

function optionalPassthroughId(raw: unknown, maxChars: number, maxBytes: number): { ok: true; value?: string } | { ok: false } {
  if (raw === undefined) return { ok: true };
  return isSafePassthroughId(raw, maxChars, maxBytes) ? { ok: true, value: raw } : { ok: false };
}

function optionalClosedWord<T extends string>(raw: unknown, values: readonly T[]): { ok: true; value?: T } | { ok: false } {
  if (raw === undefined) return { ok: true };
  return oneOf(raw, values) ? { ok: true, value: raw } : { ok: false };
}

function parsePresenceToolOverlay(event: object) {
  const tool = optionalPassthroughId(ownProp(event, 'brain_tool'), MAX_TOOL_NAME_CHARS, MAX_TOOL_NAME_BYTES);
  const outcome = optionalClosedWord(ownProp(event, 'brain_tool_outcome'), BRAIN_TOOL_OUTCOMES);
  const panel = optionalClosedWord(ownProp(event, 'brain_tool_panel'), PANEL_SHAPES);
  if (!tool.ok || !outcome.ok || !panel.ok) return null;
  return {
    ...(tool.value !== undefined ? { brain_tool: tool.value } : {}),
    ...(outcome.value !== undefined ? { brain_tool_outcome: outcome.value } : {}),
    ...(panel.value !== undefined ? { brain_tool_panel: panel.value } : {}),
  };
}

export function parsePresenceEvent(event: object): PresenceState | null {
  const core = parsePresenceCoreFields(event);
  const timing = parsePresenceTimingFields(event);
  const tool = parsePresenceToolOverlay(event);
  if (!core || !timing || !tool) return null;
  return { ...core, ...timing, ...tool };
}

export function parseReadinessEvent(event: object): ReadinessEvent | null {
  const owner = ownProp(event, 'owner');
  const state = ownProp(event, 'state');
  const reason = ownProp(event, 'reason');
  const generation = ownProp(event, 'generation');
  if (!oneOf(owner, READINESS_OWNERS) || !oneOf(state, READINESS_STATES) || !isU32(generation)) return null;
  if (reason !== undefined && !oneOf(reason, READINESS_REASONS)) return null;
  return { owner, state, ...(reason !== undefined ? { reason } : {}), generation };
}

function parseLifecycleIds(event: object) {
  const session = optionalPassthroughId(ownProp(event, 'session_id'), 128, 256);
  const pred = optionalPassthroughId(ownProp(event, 'predecessor_session_id'), 128, 256);
  const continuity = optionalPassthroughId(ownProp(event, 'continuity_id'), 200, 512);
  if (!session.ok || !pred.ok || !continuity.ok) return null;
  return {
    ...(session.value !== undefined ? { session_id: session.value } : {}),
    ...(pred.value !== undefined ? { predecessor_session_id: pred.value } : {}),
    ...(continuity.value !== undefined ? { continuity_id: continuity.value } : {}),
  };
}

export function parseSessionLifecycleEvent(event: object): SessionLifecycleEvent | null {
  const stage = ownProp(event, 'stage');
  const cause = ownProp(event, 'cause');
  const outcome = ownProp(event, 'outcome');
  const ids = parseLifecycleIds(event);
  if (!oneOf(stage, SESSION_LIFECYCLE_STAGES) || !ids) return null;
  if ((cause !== undefined && !oneOf(cause, SESSION_CLOSE_CAUSES)) || (outcome !== undefined && !oneOf(outcome, SESSION_CLOSE_OUTCOMES))) {
    return null;
  }
  return {
    stage,
    ...ids,
    ...(cause !== undefined ? { cause } : {}),
    ...(outcome !== undefined ? { outcome } : {}),
  };
}

export function parseProcedureEvent(event: object): ProcedureEvent | null {
  const word = ownProp(event, 'word');
  const outcome = ownProp(event, 'outcome');
  const turnId = ownProp(event, 'turn_id');
  const sessionId = ownProp(event, 'session_id');
  const seq = ownProp(event, 'seq');
  const atMs = ownProp(event, 'at_ms');
  if (!oneOf(word, PROCEDURE_WORDS) || !oneOf(outcome, PROCEDURE_OUTCOMES)) return null;
  if ((turnId !== null && !isSafePresentationTurnId(turnId)) || !isSafePassthroughId(sessionId, 128, 256)) return null;
  if (!nonnegativeInteger(seq) || !nonnegativeInteger(atMs)) return null;
  return { word, outcome, turn_id: turnId, session_id: sessionId, seq, at_ms: atMs };
}

export function parseMoodEvent(event: object): MoodEvent | null {
  const mood = ownProp(event, 'mood');
  const voice = ownProp(event, 'voice');
  const source = ownProp(event, 'source');
  const turnId = ownProp(event, 'turn_id');
  const seq = ownProp(event, 'seq');
  const atMs = ownProp(event, 'at_ms');
  if (!isSafePassthroughId(mood, 64, 256) || !oneOf(source, MOOD_SOURCES)) return null;
  if ((voice !== null && !isSafePassthroughId(voice, 128, 256)) || (turnId !== null && !isSafePresentationTurnId(turnId))) {
    return null;
  }
  if (!nonnegativeInteger(seq) || !nonnegativeInteger(atMs)) return null;
  return { mood, voice, source, turn_id: turnId, seq, at_ms: atMs };
}

function parseChipIdentity(raw: object) {
  const id = ownProp(raw, 'id');
  const kind = ownProp(raw, 'kind');
  const textKey = ownProp(raw, 'text_key');
  const tone = ownProp(raw, 'tone');
  if (!nonnegativeInteger(id) || !oneOf(kind, CHIP_KINDS) || !isBoundedUtf8Word(textKey, 128, 256) || !oneOf(tone, CHIP_TONES)) {
    return null;
  }
  return { id, kind, text_key: textKey, tone };
}

function parseChipActionField(raw: unknown): { ok: true; value?: StateSnapshot['chips'][number]['action'] } | { ok: false } {
  if (raw === undefined) return { ok: true };
  if (raw === null) return { ok: true, value: null };
  return oneOf(raw, CHIP_ACTIONS) ? { ok: true, value: raw } : { ok: false };
}

function parseFrontendChip(raw: unknown): StateSnapshot['chips'][number] | null {
  if (!isPlainObject(raw)) return null;
  const identity = parseChipIdentity(raw);
  const turnId = ownProp(raw, 'turn_id');
  const ttlMs = ownProp(raw, 'ttl_ms');
  const seq = ownProp(raw, 'seq');
  const action = parseChipActionField(ownProp(raw, 'action'));
  if (!identity || !action.ok || !nonnegativeInteger(ttlMs) || !nonnegativeInteger(seq)) return null;
  if (turnId !== null && !isSafePresentationTurnId(turnId)) return null;
  return { ...identity, turn_id: turnId, ttl_ms: ttlMs, seq, ...(action.value !== undefined ? { action: action.value } : {}) };
}

export function parseChipEvent(event: object): ChipEvent | null {
  const chip = parseFrontendChip(event);
  const atMs = ownProp(event, 'at_ms');
  return chip && nonnegativeInteger(atMs) ? { ...chip, at_ms: atMs } : null;
}

export function parseChipClearedEvent(event: object): ChipClearedEvent | null {
  const id = ownProp(event, 'id');
  const kind = ownProp(event, 'kind');
  const reason = ownProp(event, 'reason');
  const seq = ownProp(event, 'seq');
  const atMs = ownProp(event, 'at_ms');
  if (!nonnegativeInteger(id) || !oneOf(kind, CHIP_KINDS) || !oneOf(reason, CHIP_CLEAR_REASONS)) return null;
  if (!nonnegativeInteger(seq) || !nonnegativeInteger(atMs)) return null;
  return { id, kind, reason, seq, at_ms: atMs };
}

function isSafeApprovalText(value: unknown, maxBytes: number): value is string {
  return typeof value === 'string' && !hasUnsafeControlOrInvisible(value) && !hasLoneSurrogate(value) && utf8ByteLength(value) <= maxBytes;
}

function isValidPendingSignedApproval(value: unknown): value is { id: string; words: string; deadline_ms: number } {
  if (!isPlainObject(value)) return false;
  const id = ownProp(value, 'id');
  const words = ownProp(value, 'words');
  const deadlineMs = ownProp(value, 'deadline_ms');
  return isBoundedApprovalField(id, MAX_APPROVAL_ID_BYTES)
    && normalizeBoundedInlineText(words, 128, 512) !== null
    && nonnegativeInteger(deadlineMs);
}

export function parseSignedApprovalEvent(event: object): SignedApprovalEvent | null {
  const id = ownProp(event, 'id');
  const words = ownProp(event, 'words');
  const state = ownProp(event, 'state');
  const deadlineMs = ownProp(event, 'deadline_ms');
  const reason = ownProp(event, 'reason');
  if (!isBoundedApprovalField(id, MAX_APPROVAL_ID_BYTES) || !isSafeApprovalText(words, 512)) return null;
  if (!oneOf(state, SIGNED_APPROVAL_STATES) || !nonnegativeInteger(deadlineMs)) return null;
  if (reason !== undefined && reason !== null && !isSafeApprovalText(reason, 512)) return null;
  return { id, words, state, deadline_ms: deadlineMs, ...(reason !== undefined ? { reason } : {}) };
}

export function parseSignedRedemptionControl(redemption: unknown): Extract<ClientControl, { type: 'approval_redeem' }> | null {
  if (!isPlainObject(redemption)) return null;
  const id = ownProp(redemption, 'id');
  const nonce = ownProp(redemption, 'nonce');
  const exp = ownProp(redemption, 'exp');
  const sig = ownProp(redemption, 'sig');
  if (!isBoundedApprovalField(id, MAX_APPROVAL_ID_BYTES) || !isBoundedApprovalField(nonce, MAX_APPROVAL_NONCE_BYTES)) return null;
  if (!nonnegativeInteger(exp) || !isBoundedApprovalField(sig, MAX_APPROVAL_SIG_BYTES)) return null;
  return { type: 'approval_redeem', id, nonce, exp, sig };
}

export function parseSttErrorEvent(event: object): SttErrorEvent | null {
  const reason = ownProp(event, 'reason');
  const recoverable = ownProp(event, 'recoverable');
  if (typeof reason !== 'string' || !STT_ERROR_REASONS.has(reason) || typeof recoverable !== 'boolean') return null;
  const sessionId = ownProp(event, 'session_id');
  // SAFETY: STT_ERROR_REASONS.has(reason) verified closed SttErrorReason membership.
  return {
    reason: reason as SttErrorEvent['reason'],
    recoverable,
    ...(typeof sessionId === 'string' && OBSERVED_SESSION_ID.test(sessionId) ? { session_id: sessionId } : {}),
  };
}

function parseStateSnapshotShape(event: object) {
  const presence = ownProp(event, 'presence');
  const rawChips = ownProp(event, 'chips');
  const rawMood = ownProp(event, 'mood_current');
  const rawFeatures = ownProp(event, 'features');
  const seq = ownProp(event, 'seq');
  const atMs = ownProp(event, 'at_ms');
  if ((presence !== null && !isPlainObject(presence)) || !Array.isArray(rawChips) || !Array.isArray(rawFeatures)) return null;
  if ((rawMood !== null && !isBoundedUtf8Word(rawMood, 64, 256)) || !nonnegativeInteger(seq) || !nonnegativeInteger(atMs)) {
    return null;
  }
  return { presence, rawChips, rawMood, rawFeatures, seq, atMs };
}

export function parseStateSnapshotEvent(
  event: object,
  trace: (name: string) => void,
): StateSnapshot | null {
  const shape = parseStateSnapshotShape(event);
  if (!shape) {
    trace('state_invalid');
    return null;
  }
  const chips = collectOwnBounded(shape.rawChips, MAX_INBOUND_STATE_CHIPS, parseFrontendChip);
  const features = collectOwnBounded(
    shape.rawFeatures,
    MAX_INBOUND_STATE_FEATURES,
    (f) => (isSafePassthroughId(f, 64, 128) ? f : null),
  );
  const cleanState: StateSnapshot = {
    // SAFETY: presence verified null or plain object above; callers read partial or full AdminPresenceState.
    presence: shape.presence as StateSnapshot['presence'],
    chips,
    mood_current: shape.rawMood,
    features,
    seq: shape.seq,
    at_ms: shape.atMs,
  };
  const rawApproval = ownProp(event, 'signed_approval');
  if (rawApproval !== undefined) {
    if (isValidPendingSignedApproval(rawApproval)) {
      cleanState.signed_approval = { id: rawApproval.id, words: rawApproval.words, deadline_ms: rawApproval.deadline_ms };
    } else {
      trace('state_signed_approval_invalid');
    }
  }
  return cleanState;
}

function parseReadingRequestId(raw: unknown): { ok: true; value: string | null } | { ok: false } {
  if (raw === undefined || raw === null) return { ok: true, value: null };
  return isSafePassthroughId(raw, MAX_REQUEST_ID_CHARS, MAX_REQUEST_ID_BYTES) ? { ok: true, value: raw } : { ok: false };
}

function isValidReadingEntryId(entryId: unknown, inactiveAnswer: boolean): entryId is string {
  if (typeof entryId !== 'string') return false;
  return (inactiveAnswer && entryId.length === 0) || isSafePassthroughId(entryId, 64, 256);
}

function parseOptionalBoolean(raw: unknown): { ok: true; value?: boolean } | { ok: false } {
  if (raw === undefined || raw === null) return { ok: true };
  return typeof raw === 'boolean' ? { ok: true, value: raw } : { ok: false };
}

function parseReadingProgressHeader(event: object) {
  const active = parseOptionalBoolean(ownProp(event, 'active'));
  const req = parseReadingRequestId(ownProp(event, 'request_id'));
  if (!active.ok || !req.ok) return null;
  const entryId = ownProp(event, 'entry_id');
  const state = ownProp(event, 'state');
  const position = ownProp(event, 'position');
  if (!isValidReadingEntryId(entryId, active.value === false && req.value !== null)) return null;
  if (!isSafePassthroughId(state, 32, 64) || !isSafeApprovalText(position, 512)) return null;
  return { active: active.value, requestId: req.value, entryId, state, position };
}

function parseReadingProgressCounts(event: object) {
  const cursor = ownProp(event, 'cursor');
  const segments = ownProp(event, 'segments');
  const wordsTotal = ownProp(event, 'words_total');
  const wordsRemaining = ownProp(event, 'words_remaining');
  if (!isU32(cursor) || !isU32(segments) || cursor > segments) return null;
  if (!isU32(wordsTotal) || !isU32(wordsRemaining) || wordsRemaining > wordsTotal) return null;
  return { cursor, segments, wordsTotal, wordsRemaining };
}

function parseReadingProgressBody(event: object) {
  const counts = parseReadingProgressCounts(event);
  if (!counts) return null;
  const title = normalizeInboundReadingOptionalText(ownProp(event, 'title'), 512, false);
  const site = normalizeInboundReadingOptionalText(ownProp(event, 'site'), 256, false);
  const url = normalizeInboundReadingOptionalText(ownProp(event, 'url'), MAX_READ_URL_BYTES, false);
  const segment = normalizeInboundReadingOptionalText(ownProp(event, 'segment'), MAX_INBOUND_READING_SEGMENT_BYTES, true);
  if (title === undefined || site === undefined || url === undefined || segment === undefined) return null;
  return { ...counts, title, site, url, segment };
}

export function parseReadingProgressEvent(
  event: Extract<ServerEvent, { type: 'reading_progress' }>,
): Extract<VoiceClientEvent, { type: 'reading_progress' }> | null {
  const header = parseReadingProgressHeader(event);
  const body = header ? parseReadingProgressBody(event) : null;
  if (!header || !body) return null;
  return {
    type: 'reading_progress',
    requestId: header.requestId,
    ...(header.active !== undefined ? { active: header.active } : {}),
    entryId: header.entryId,
    state: header.state,
    title: body.title,
    site: body.site,
    url: body.url,
    cursor: body.cursor,
    segments: body.segments,
    wordsTotal: body.wordsTotal,
    wordsRemaining: body.wordsRemaining,
    position: header.position,
    segment: body.segment,
  };
}

function isValidReceiptToolName(tool: unknown): tool is string {
  return typeof tool === 'string' && (tool.length === 0 || isSafePassthroughId(tool, MAX_TOOL_NAME_CHARS, MAX_TOOL_NAME_BYTES));
}

export function parseToolReceiptEvent(
  event: Extract<ServerEvent, { type: 'tool_receipt' }>,
): Extract<VoiceClientEvent, { type: 'tool_receipt' }> | null {
  const requestId = ownProp(event, 'request_id');
  const tool = ownProp(event, 'tool');
  const ok = ownProp(event, 'ok');
  const ms = ownProp(event, 'ms');
  if (!isSafePassthroughId(requestId, MAX_REQUEST_ID_CHARS, MAX_REQUEST_ID_BYTES) || !isValidReceiptToolName(tool)) return null;
  if (typeof ok !== 'boolean' || !nonnegativeInteger(ms) || ms > MAX_PLAYED_MS) return null;
  const rawCode = ownProp(event, 'code');
  const code = typeof rawCode === 'string' && WIRE_ERROR_CODE.test(rawCode) ? rawCode : null;
  const message = sanitizeInboundText(ownProp(event, 'message'), MAX_INBOUND_TOOL_MESSAGE_BYTES);
  const details = ownProp(event, 'details');
  return {
    type: 'tool_receipt',
    requestId,
    tool,
    ok,
    ms,
    code,
    message,
    // SAFETY: details is opaque protocol JsonValue | null validated at wire JSON decode.
    details: (details ?? null) as Extract<VoiceClientEvent, { type: 'tool_receipt' }>['details'],
  };
}
