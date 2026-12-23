import { isPlainObject, ownProp, stripUnsafeEscapesAndInvisibles } from '#textBoundary';
import type {
  ModelSelectionState,
  VoiceClientEvent,
  VoiceDiagnosticEntry,
  VoiceDiagnosticRecord,
  VoiceDiagnosticValue,
} from './clientTypes';

export const initialModelSelection: ModelSelectionState = {
  confirmed: '',
  pending: '',
};

export function requestModelSelection(
  state: ModelSelectionState,
  requested: string,
  sent: boolean,
): ModelSelectionState {
  return sent ? { ...state, pending: requested } : state;
}

export function confirmModelSelection(confirmed: string): ModelSelectionState {
  return { confirmed, pending: '' };
}

export function rejectModelSelection(state: ModelSelectionState): ModelSelectionState {
  return state.pending ? { ...state, pending: '' } : state;
}

const MAX_DIAGNOSTIC_STRING_LENGTH = 256;
const MAX_DIAGNOSTIC_KEYS = 16;
const MAX_DIAGNOSTIC_ARRAY_LENGTH = 80;
const MAX_DIAGNOSTIC_DEPTH = 4;
const MAX_DIAGNOSTIC_CANONICAL_PASSES = 8;
const DIAGNOSTIC_ENCODER = new TextEncoder();
const ALLOWED_DIAGNOSTIC_URL_PROTOCOLS = new Set(['ws:', 'wss:', 'http:', 'https:']);

const SENSITIVE_SUBSTRINGS = [
  'auth',
  'cookie',
  'credential',
  'deviceid',
  'jwt',
  'password',
  'passphrase',
  'secret',
  'signature',
  'transcript',
  'token',
] as const;

const SENSITIVE_EXACT_LABELS = new Set([
  'text',
  'content',
  'delta',
  'prompt',
  'caption',
  'word',
  'words',
  'message',
]);

const SENSITIVE_SUFFIXES = ['sig', 'key'] as const;

let voiceDiagnosticSequence = 0;

function diagnosticCodePoint(hex: string): string {
  const codePoint = Number.parseInt(hex, 16);
  return Number.isFinite(codePoint) && codePoint <= 0x10ffff
    ? String.fromCodePoint(codePoint)
    : '\ufffd';
}

function canonicalizeDiagnosticText(value: string): string {
  let decoded = value.slice(0, MAX_DIAGNOSTIC_STRING_LENGTH * 2);
  for (let pass = 0; pass < MAX_DIAGNOSTIC_CANONICAL_PASSES; pass += 1) {
    const next = decoded
      .replace(/\\+u(?:\{([0-9a-f]{1,6})\}|([0-9a-f]{4}))/gi, (_match, braced: string | undefined, fixed: string | undefined) => diagnosticCodePoint(braced ?? fixed ?? '0'))
      .replace(/\\+x([0-9a-f]{2})/gi, (_match, hex: string) => diagnosticCodePoint(hex))
      .replace(/\\+\//g, '/');
    if (next === decoded) break;
    decoded = next;
  }
  return decoded;
}

function isSensitiveDiagnosticLabel(value: string): boolean {
  const normalized = canonicalizeDiagnosticText(value).toLowerCase().replace(/[^a-z0-9]/g, '');
  if (SENSITIVE_EXACT_LABELS.has(normalized)) return true;
  if (SENSITIVE_SUBSTRINGS.some((token) => normalized.includes(token))) return true;
  return SENSITIVE_SUFFIXES.some((suffix) => normalized.endsWith(suffix));
}

function boundDiagnosticString(value: string): string {
  return value.length <= MAX_DIAGNOSTIC_STRING_LENGTH
    ? value
    : `${value.slice(0, MAX_DIAGNOSTIC_STRING_LENGTH - 1)}…`;
}

function sanitizeDiagnosticUrlLiteral(value: string): string {
  const url = new URL(value);
  if (!ALLOWED_DIAGNOSTIC_URL_PROTOCOLS.has(url.protocol)) {
    throw new Error('disallowed_url_protocol');
  }
  url.username = '';
  url.password = '';
  url.pathname = '';
  url.search = '';
  url.hash = '';
  return url.toString().replace(/\/$/, '');
}

function redactSensitiveAssignment(value: string): string {
  let possibleLabel = '';
  for (let index = 0; index < value.length; index += 1) {
    const character = value[index];
    if ((character === ':' || character === '=') && isSensitiveDiagnosticLabel(possibleLabel)) {
      return '[redacted-diagnostic]';
    }
    possibleLabel += character;
  }
  return value;
}

export function sanitizeDiagnosticString(value: string): string {
  const cleaned = stripUnsafeEscapesAndInvisibles(value);
  const boundedValue = stripUnsafeEscapesAndInvisibles(
    canonicalizeDiagnosticText(boundDiagnosticString(cleaned.replace(/[0-9a-f]{64}/gi, '[redacted-owner-credential]'))),
  );
  const urlsRedacted = boundedValue.replace(/(^|[^A-Za-z0-9])((?:https?|wss?):\/\/[^\s"'<>]+)/gi, (_matched, prefix: string, matchedUrl: string) => {
    const trailing = matchedUrl.match(/[),.;!?]+$/)?.[0] ?? '';
    const literal = trailing ? matchedUrl.slice(0, -trailing.length) : matchedUrl;
    try {
      return `${prefix}${sanitizeDiagnosticUrlLiteral(literal)}${trailing}`;
    } catch {
      /* REASON: malformed embedded URL falls back to opaque redaction marker */
      return `${prefix}[redacted-url]${trailing}`;
    }
  });
  const redacted = redactSensitiveAssignment(urlsRedacted
    .replace(
      /(^|[^A-Za-z0-9])(bearer|basic)(?=[^A-Za-z0-9]|$)[\s\S]*/gi,
      '$1$2 [redacted]',
    )
    .replace(
      /([?&][^=\s&?#]+)=[^&\s]*/g,
      '$1=[redacted]',
    ));
  return redacted.length <= MAX_DIAGNOSTIC_STRING_LENGTH
    ? redacted
    : boundDiagnosticString(redacted);
}

export function sanitizeVoiceDiagnosticUrl(value: string): string {
  if (typeof value !== 'string') return '';
  const cleaned = stripUnsafeEscapesAndInvisibles(value);
  try {
    const parsed = new URL(cleaned);
    if (!ALLOWED_DIAGNOSTIC_URL_PROTOCOLS.has(parsed.protocol)) return '[redacted-url]';
    return boundDiagnosticString(sanitizeDiagnosticUrlLiteral(cleaned));
  } catch {
    // REASON: unparseable diagnostic URLs fall back to generic string sanitization.
    return sanitizeDiagnosticString(cleaned);
  }
}

function safeDiagnosticStringify(value: unknown): string {
  try {
    return sanitizeDiagnosticString(String(value));
  } catch {
    // REASON: exotic objects or symbols with throwing String coercion fall back to a fixed marker.
    return '[unserializable]';
  }
}

function sanitizeDiagnosticContainer(value: object, depth: number): VoiceDiagnosticValue {
  if (depth >= MAX_DIAGNOSTIC_DEPTH) return '[truncated]';
  if (Array.isArray(value)) {
    return value
      .slice(-MAX_DIAGNOSTIC_ARRAY_LENGTH)
      .map((entry) => sanitizeDiagnosticValue(entry, depth + 1));
  }
  return Object.fromEntries(
    Object.entries(value)
      .slice(0, MAX_DIAGNOSTIC_KEYS)
      .map(([entryKey, entryValue]) => [
        sanitizeDiagnosticString(entryKey),
        sanitizeDiagnosticValue(entryValue, depth + 1, entryKey),
      ]),
  );
}

function sanitizeDiagnosticValue(value: unknown, depth = 0, key = ''): VoiceDiagnosticValue {
  if (isSensitiveDiagnosticLabel(key)) return '[redacted]';
  if (typeof value === 'string') {
    return /url$/i.test(key) ? sanitizeVoiceDiagnosticUrl(value) : sanitizeDiagnosticString(value);
  }
  if (typeof value === 'number') return Number.isFinite(value) ? value : null;
  if (typeof value === 'boolean' || value === null) return value;
  if (typeof value === 'object') return sanitizeDiagnosticContainer(value, depth);
  return safeDiagnosticStringify(value);
}

export function sanitizeDiagnosticObject(value: object): VoiceDiagnosticRecord {
  if (!isPlainObject(value)) return {};
  return Object.fromEntries(
    Object.entries(value)
      .slice(0, MAX_DIAGNOSTIC_KEYS)
      .map(([entryKey, entryValue]) => [
        sanitizeDiagnosticString(entryKey),
        sanitizeDiagnosticValue(entryValue, 1, entryKey),
      ]),
  );
}

function utf8ByteLength(text: string): number {
  return DIAGNOSTIC_ENCODER.encode(text).byteLength;
}

function trimDiagnosticEventsToFit(sanitized: VoiceDiagnosticRecord, maxBytes: number): string {
  const rawEvents = ownProp(sanitized, 'events');
  const events: unknown[] = Array.isArray(rawEvents) ? rawEvents : [];
  let encoded = JSON.stringify(sanitized, null, 2);
  while (utf8ByteLength(encoded) > maxBytes && events.length > 0) {
    events.shift();
    encoded = JSON.stringify(sanitized, null, 2);
  }
  return encoded;
}

export function serializeVoiceDiagnostics(
  report: VoiceDiagnosticRecord,
  maxBytes = 64 * 1024,
): string {
  if (!Number.isFinite(maxBytes) || maxBytes <= 0) return '';
  const rawSanitized = sanitizeDiagnosticValue(isPlainObject(report) ? report : {});
  const sanitized = isPlainObject(rawSanitized)
    ? /* SAFETY: sanitizeDiagnosticValue returns VoiceDiagnosticRecord for every plain object */ rawSanitized as VoiceDiagnosticRecord
    : {};
  const encoded = trimDiagnosticEventsToFit(sanitized, maxBytes);
  if (utf8ByteLength(encoded) <= maxBytes) return encoded;
  const fallback = JSON.stringify({ truncated: true });
  return utf8ByteLength(fallback) <= maxBytes ? fallback : '';
}

function normalizeDiagnosticAt(at: number): number {
  return typeof at === 'number' && Number.isFinite(at) ? at : Date.now();
}

function normalizeDiagnosticLimit(limit: number): number {
  return typeof limit === 'number' && Number.isFinite(limit) ? Math.max(1, Math.floor(limit)) : 80;
}

function sanitizeOptionalDiagnosticData(data: VoiceDiagnosticRecord | undefined): VoiceDiagnosticRecord | undefined {
  return data && isPlainObject(data) ? sanitizeDiagnosticObject(data) : undefined;
}

export function appendVoiceDiagnostic(
  entries: VoiceDiagnosticEntry[],
  source: string,
  event: string,
  data?: VoiceDiagnosticRecord,
  at = Date.now(),
  limit = 80,
): VoiceDiagnosticEntry[] {
  const safeEntries = Array.isArray(entries) ? entries : [];
  const safeAt = normalizeDiagnosticAt(at);
  const sanitizedSource = sanitizeDiagnosticString(typeof source === 'string' ? source : '');
  const sanitizedEvent = sanitizeDiagnosticString(typeof event === 'string' ? event : '');
  const id = `${safeAt}-${sanitizedSource}-${sanitizedEvent}-${voiceDiagnosticSequence}`;
  voiceDiagnosticSequence += 1;
  const next = [
    ...safeEntries,
    { id, at: safeAt, source: sanitizedSource, event: sanitizedEvent, data: sanitizeOptionalDiagnosticData(data) },
  ];
  return next.slice(-normalizeDiagnosticLimit(limit));
}

function voiceAudioDiagnostic(event: VoiceClientEvent): VoiceDiagnosticRecord | null {
  switch (event.type) {
    case 'audio_pcm':
    case 'audio_chunk':
      return { turnId: event.turnId, playbackId: event.playbackId, index: event.index, sampleRate: event.sample_rate };
    case 'audio_reset':
      return { reason: event.reason };
    case 'playback_pause':
      return { paused: event.paused, reason: event.reason, ...(event.pausedMs !== undefined ? { pausedMs: event.pausedMs } : {}) };
    default:
      return null;
  }
}

function voiceTurnDiagnostic(event: VoiceClientEvent): VoiceDiagnosticRecord | null {
  switch (event.type) {
    case 'assistant_delta':
      return { turnId: event.turnId, characters: event.delta.length };
    case 'user_transcript':
      return { final: event.final, confidence: event.confidence, characters: event.text.length };
    case 'turn_started':
    case 'turn_completed':
      return { turnId: event.turnId };
    default:
      return null;
  }
}

function voiceSessionDiagnostic(event: VoiceClientEvent): VoiceDiagnosticRecord | null {
  switch (event.type) {
    case 'models_available':
      return { count: event.models.length, current: event.current };
    case 'model_changed':
      return { model: event.model };
    case 'ready':
      return { character: event.character, model: event.model };
    case 'session':
      return { sessionId: event.sessionId, sessionName: event.sessionName, model: event.model };
    case 'phase':
      return { phase: event.phase };
    default:
      return null;
  }
}

function voiceErrorDiagnostic(event: VoiceClientEvent): VoiceDiagnosticRecord | null {
  if (event.type === 'error') {
    return {
      message: event.message,
      ...(event.code ? { code: event.code } : {}),
      ...(event.requestId ? { requestId: event.requestId } : {}),
    };
  }
  if (event.type === 'refused') {
    return { code: event.code, reason: event.reason, refusals: event.refusals, retryOnOnline: event.retryOnOnline };
  }
  return null;
}

function voiceSttDiagnostic(event: VoiceClientEvent): VoiceDiagnosticRecord | null {
  switch (event.type) {
    case 'stt_error':
      return { reason: event.sttError.reason, recoverable: event.sttError.recoverable };
    case 'stt_recovered':
      return { sessionId: event.sttRecovered.session_id ?? null };
    case 'stt_loading':
      return { sessionId: event.sttLoading.session_id ?? null };
    case 'stt_ready':
      return { sessionId: event.sttReady.session_id ?? null };
    default:
      return null;
  }
}

function voiceCueDiagnostic(event: VoiceClientEvent): VoiceDiagnosticRecord {
  switch (event.type) {
    case 'announce_cue':
      return { id: event.id, source: event.source, critical: event.critical, here: event.here };
    case 'laughter':
      return { afterReply: event.after_reply, sinceReplyMs: event.since_reply_ms };
    case 'panel_control':
      return { panel: event.panel, op: event.op };
    default:
      return {};
  }
}

export function voiceEventDiagnosticData(event: VoiceClientEvent): VoiceDiagnosticRecord {
  return voiceAudioDiagnostic(event)
    ?? voiceTurnDiagnostic(event)
    ?? voiceSessionDiagnostic(event)
    ?? voiceErrorDiagnostic(event)
    ?? voiceSttDiagnostic(event)
    ?? voiceCueDiagnostic(event);
}
