import { isPlainObject, ownProp, stripUnsafeEscapesAndInvisibles } from '#textBoundary';

export const GATEWAY_CLOSE_CODES = {
  protocolError: 4400,
  unauthorized: 4401,
  forbidden: 4403,
  heartbeatTimeout: 4408,
  superseded: 4409,
  protocolMismatch: 4426,
  rateLimited: 4429,
  internalError: 4500,
} as const;

export type GatewayCloseCode = (typeof GATEWAY_CLOSE_CODES)[keyof typeof GATEWAY_CLOSE_CODES];

export type GatewayCloseKind =
  | 'protocol_error'
  | 'unauthorized'
  | 'forbidden'
  | 'heartbeat_timeout'
  | 'superseded'
  | 'protocol_mismatch'
  | 'rate_limited'
  | 'internal_error';

export type LinkRefusedReason = 'unauthorized' | 'forbidden' | 'superseded' | 'protocol_mismatch';

export type LinkRefusedEvent = {
  type: 'refused';
  code: number;
  reason: LinkRefusedReason;
  detail: string;
  refusals: number;
  retryOnOnline: boolean;
};

export type LinkRefusedState = Readonly<{
  code: number;
  reason: LinkRefusedReason;
  detail: string;
  refusals: number;
  retryOnOnline: boolean;
}>;

export const FATAL_GATEWAY_CLOSE_CODES: readonly number[] = [
  GATEWAY_CLOSE_CODES.unauthorized,
  GATEWAY_CLOSE_CODES.forbidden,
  GATEWAY_CLOSE_CODES.superseded,
  GATEWAY_CLOSE_CODES.protocolMismatch,
];

export const DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD = 2;
export const DEFAULT_RECONNECT_STABLE_UPTIME_MS = 30_000;

export type ClosePolicyState = Readonly<{
  consecutiveRefusals: number;
  standDown: LinkRefusedState | null;
}>;

export const INITIAL_CLOSE_POLICY_STATE: ClosePolicyState = Object.freeze({
  consecutiveRefusals: 0,
  standDown: null,
});

export type ClosePolicyInput = Readonly<{
  code: number | undefined;
  reason?: string;
  heartbeatFastRetryUsed: boolean;
  refusalThreshold?: number;
}>;

export type ClosePolicyOutcome =
  | Readonly<{
      action: 'retry';
      kind: GatewayCloseKind | null;
      immediate: boolean;
      state: ClosePolicyState;
    }>
  | Readonly<{
      action: 'stand_down';
      kind: LinkRefusedReason;
      refused: LinkRefusedState;
      state: ClosePolicyState;
    }>;

const MAX_CLOSE_DETAIL_CHARS = 123;
const MAX_REFUSAL_THRESHOLD = 100;

export function normalizeRefusalThreshold(value: number | undefined): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < 1) {
    return DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD;
  }
  return Math.min(Math.trunc(value), MAX_REFUSAL_THRESHOLD);
}

export function isLinkRefusedReason(value: unknown): value is LinkRefusedReason {
  return value === 'unauthorized'
    || value === 'forbidden'
    || value === 'superseded'
    || value === 'protocol_mismatch';
}

const CLOSE_KIND_BY_CODE: ReadonlyMap<number, GatewayCloseKind> = new Map([
  [GATEWAY_CLOSE_CODES.protocolError, 'protocol_error'],
  [GATEWAY_CLOSE_CODES.unauthorized, 'unauthorized'],
  [GATEWAY_CLOSE_CODES.forbidden, 'forbidden'],
  [GATEWAY_CLOSE_CODES.heartbeatTimeout, 'heartbeat_timeout'],
  [GATEWAY_CLOSE_CODES.superseded, 'superseded'],
  [GATEWAY_CLOSE_CODES.protocolMismatch, 'protocol_mismatch'],
  [GATEWAY_CLOSE_CODES.rateLimited, 'rate_limited'],
  [GATEWAY_CLOSE_CODES.internalError, 'internal_error'],
]);

function isWriteStalledReason(reason: unknown): boolean {
  return typeof reason === 'string' && reason.trim() === 'write_stalled';
}

export function classifyGatewayClose(code: number | undefined, reason?: string): GatewayCloseKind | null {
  if (typeof code !== 'number') return null;
  const kind = CLOSE_KIND_BY_CODE.get(code) ?? null;
  // vulpine_protocol::link_close::WRITE_STALLED is trace-only (4409); never misclassify it as superseded.
  if (kind === 'superseded' && isWriteStalledReason(reason)) return null;
  return kind;
}

export function isFatalGatewayCloseCode(code: number | undefined, reason?: string): boolean {
  return isLinkRefusedReason(classifyGatewayClose(code, reason));
}

function normalizeConsecutiveRefusals(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < 0 || !Number.isInteger(value)) {
    return 0;
  }
  return Math.min(value, MAX_REFUSAL_THRESHOLD);
}

function sanitizeCloseDetail(raw: unknown, fallback: string): string {
  if (typeof raw !== 'string') return fallback;
  const cleaned = stripUnsafeEscapesAndInvisibles(raw, 'space').replace(/\s+/g, ' ').trim();
  if (cleaned.length === 0) return fallback;
  return cleaned.slice(0, MAX_CLOSE_DETAIL_CHARS);
}

function standDownOutcome(
  code: number,
  kind: LinkRefusedReason,
  rawReason: unknown,
  refusals: number,
  retryOnOnline: boolean,
  consecutiveRefusals: number,
): ClosePolicyOutcome {
  const refused: LinkRefusedState = {
    code,
    reason: kind,
    detail: sanitizeCloseDetail(rawReason, kind),
    refusals,
    retryOnOnline,
  };
  return { action: 'stand_down', kind, refused, state: { consecutiveRefusals, standDown: refused } };
}

function evaluateAuthRefusal(
  kind: 'unauthorized' | 'forbidden',
  priorRefusals: number,
  rawReason: unknown,
  rawThreshold: unknown,
): ClosePolicyOutcome {
  const refusals = Math.min(priorRefusals + 1, MAX_REFUSAL_THRESHOLD);
  const threshold = normalizeRefusalThreshold(typeof rawThreshold === 'number' ? rawThreshold : undefined);
  if (refusals >= threshold) {
    const code = kind === 'unauthorized' ? GATEWAY_CLOSE_CODES.unauthorized : GATEWAY_CLOSE_CODES.forbidden;
    return standDownOutcome(code, kind, rawReason, refusals, true, refusals);
  }
  return { action: 'retry', kind, immediate: false, state: { consecutiveRefusals: refusals, standDown: null } };
}

export function evaluateGatewayClose(state: ClosePolicyState, input: ClosePolicyInput): ClosePolicyOutcome {
  const rawCode = isPlainObject(input) ? ownProp(input, 'code') : undefined;
  const rawReason = isPlainObject(input) ? ownProp(input, 'reason') : undefined;
  const code = typeof rawCode === 'number' ? rawCode : undefined;
  const reason = typeof rawReason === 'string' ? rawReason : undefined;
  const kind = classifyGatewayClose(code, reason);
  if (kind === 'protocol_mismatch') {
    return standDownOutcome(GATEWAY_CLOSE_CODES.protocolMismatch, kind, reason, 1, false, 0);
  }
  if (kind === 'superseded') {
    return standDownOutcome(GATEWAY_CLOSE_CODES.superseded, kind, reason, 1, true, 0);
  }
  if (kind === 'unauthorized' || kind === 'forbidden') {
    const prior = isPlainObject(state) ? normalizeConsecutiveRefusals(ownProp(state, 'consecutiveRefusals')) : 0;
    const rawThreshold = isPlainObject(input) ? ownProp(input, 'refusalThreshold') : undefined;
    return evaluateAuthRefusal(kind, prior, reason, rawThreshold);
  }
  const fastRetryUsed = isPlainObject(input) && ownProp(input, 'heartbeatFastRetryUsed') === true;
  return { action: 'retry', kind, immediate: kind === 'heartbeat_timeout' && !fastRetryUsed, state: INITIAL_CLOSE_POLICY_STATE };
}

export function hasStableBoundUptime(
  boundAtMs: number | null,
  nowMs: number,
  thresholdMs = DEFAULT_RECONNECT_STABLE_UPTIME_MS,
): boolean {
  if (boundAtMs === null || !Number.isFinite(boundAtMs) || !Number.isFinite(nowMs)) return false;
  const required = Number.isFinite(thresholdMs) && thresholdMs >= 0
    ? thresholdMs
    : DEFAULT_RECONNECT_STABLE_UPTIME_MS;
  return nowMs - boundAtMs >= required;
}
