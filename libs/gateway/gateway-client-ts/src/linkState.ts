/**
 * (ledgers 862, 863, 884): what the link to the gateway is
 * doing, as the Client Core says it, for a skin to show ("linked", or
 * "reconnecting · attempt 3, next in 8 s") and to name a connection failure
 * apart from a refusal.
 *
 * The Core emits three things this reads: an `error` with a typed `reason`
 * when no session could start (`unreachable`: nothing answered the dial;
 * `no_hello`: something took the socket and never said the gateway's hello
 * within `helloTimeoutMs`), a `reconnecting` event each time its backoff
 * schedules the next dial (`attempt` counts from 1 and resets when a session
 * binds; `delayMs` is the wait it chose, jitter included), and the bind
 * itself (`ready`, or a `session` with an id). A gateway error with a code
 * means a gateway answered, so it clears the failure too: that is a refusal,
 * and the skin keeps its refusal words for it.
 */

import { isLinkRefusedReason, type LinkRefusedEvent, type LinkRefusedReason } from './closePolicy';
import { isPlainObject, ownProp, stripUnsafeEscapesAndInvisibles } from '#textBoundary';

/** Why no session could start: nothing answered, or no hello came. */
export type LinkFailureReason = 'unreachable' | 'no_hello';

/** The Core's backoff scheduled its next dial. */
export type ReconnectingEvent = { type: 'reconnecting'; attempt: number; delayMs: number };

export type LinkState = {
  /** A session is bound on the current socket. */
  linked: boolean;
  /** The backoff's attempt (0: none scheduled since the last bind). */
  attempt: number;
  /** The wait the backoff chose for that attempt, and when it chose it. */
  delayMs: number;
  scheduledAtMs: number | null;
  /** The last connection failure since the last bind (null: none). */
  reason: LinkFailureReason | null;
  /**: set while stood down after consecutive refusals, superseded, or fatal protocol mismatch. */
  refused?: LinkRefusedReason;
};

export const INITIAL_LINK_STATE: LinkState = { linked: false, attempt: 0, delayMs: 0, scheduledAtMs: null, reason: null };

/** The events the link reads; any other event leaves it as it is. */
type LinkEvent =
  | ReconnectingEvent
  | LinkRefusedEvent
  | { type: 'error'; code?: string; reason?: LinkFailureReason }
  | { type: 'ready' }
  | { type: 'session'; sessionId?: string }
  | { type: 'disconnected' }
  | { type: string };

const ALLOWED_LINK_PROTOCOLS = new Set(['ws:', 'wss:', 'http:', 'https:']);
const BOUND_LINK_STATE: LinkState = { linked: true, attempt: 0, delayMs: 0, scheduledAtMs: null, reason: null };

function safeLinkUrl(raw: string): string {
  const clean = typeof raw === 'string' ? stripUnsafeEscapesAndInvisibles(raw, 'strip') : '';
  try {
    const parsed = new URL(clean);
    if (!ALLOWED_LINK_PROTOCOLS.has(parsed.protocol)) return '[redacted-url]';
    parsed.username = '';
    parsed.password = '';
    parsed.search = '';
    parsed.hash = '';
    return parsed.toString().replace(/\/$/, '');
  } catch {
    /* REASON: non-URL strings fall back to control-stripped bounded text */
    return clean.slice(0, 256);
  }
}

function isPositiveFinite(value: unknown, min: number): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= min;
}

function nextAttemptCount(prevAttempt: number, rawAttempt: unknown): number {
  if (isPositiveFinite(rawAttempt, 1)) return Math.min(Math.trunc(rawAttempt), Number.MAX_SAFE_INTEGER);
  const prev = isPositiveFinite(prevAttempt, 0) ? Math.trunc(prevAttempt) : 0;
  return Math.min(Math.max(1, prev + 1), Number.MAX_SAFE_INTEGER);
}

function reduceReconnecting(state: LinkState, event: object, nowMs: number): LinkState {
  const attempt = nextAttemptCount(state.attempt, ownProp(event, 'attempt'));
  const rawDelay = ownProp(event, 'delayMs');
  const delayMs = isPositiveFinite(rawDelay, 0) ? rawDelay : 0;
  const scheduledAtMs = Number.isFinite(nowMs) ? nowMs : null;
  return { linked: false, attempt, delayMs, scheduledAtMs, reason: state.reason };
}

function reduceRefused(state: LinkState, event: object): LinkState {
  const reason = ownProp(event, 'reason');
  if (!isLinkRefusedReason(reason)) return state;
  return { linked: false, attempt: 0, delayMs: 0, scheduledAtMs: null, reason: null, refused: reason };
}

function isLinkFailureReason(reason: unknown): reason is LinkFailureReason {
  return reason === 'unreachable' || reason === 'no_hello';
}

function reduceLinkError(state: LinkState, event: object): LinkState {
  const reason = ownProp(event, 'reason');
  if (isLinkFailureReason(reason)) {
    return { linked: false, attempt: state.attempt, delayMs: state.delayMs, scheduledAtMs: state.scheduledAtMs, reason };
  }
  const code = ownProp(event, 'code');
  return typeof code === 'string' && code.length > 0 ? { ...state, reason: null } : state;
}

function reduceSessionBind(state: LinkState, event: object): LinkState {
  const sessionId = ownProp(event, 'sessionId');
  return typeof sessionId === 'string' && sessionId.length > 0 ? { ...BOUND_LINK_STATE } : state;
}

type LinkReducer = (state: LinkState, event: object, nowMs: number) => LinkState;

const LINK_EVENT_REDUCERS = new Map<string, LinkReducer>([
  ['reconnecting', reduceReconnecting],
  ['refused', (state, event) => reduceRefused(state, event)],
  ['error', (state, event) => reduceLinkError(state, event)],
  ['ready', () => ({ ...BOUND_LINK_STATE })],
  ['session', (state, event) => reduceSessionBind(state, event)],
  ['disconnected', (state) => (state.linked ? { ...state, linked: false } : state)],
]);

export function reduceLinkState(state: LinkState, event: LinkEvent, nowMs: number): LinkState {
  if (!isPlainObject(event)) return state;
  const type = ownProp(event, 'type');
  const reducer = typeof type === 'string' ? LINK_EVENT_REDUCERS.get(type) : undefined;
  return reducer ? reducer(state, event, nowMs) : state;
}

function hasScheduledAttempt(state: LinkState): boolean {
  return !state.linked && Number.isFinite(state.attempt) && state.attempt > 0;
}

function hasValidScheduleClock(state: LinkState, nowMs: number): boolean {
  return state.scheduledAtMs !== null && Number.isFinite(state.scheduledAtMs) && Number.isFinite(state.delayMs) && Number.isFinite(nowMs);
}

/** Whole seconds until the scheduled dial (0 once it is due); null when none is scheduled. */
export function nextDialInSeconds(state: LinkState, nowMs: number): number | null {
  if (!hasScheduledAttempt(state) || !hasValidScheduleClock(state, nowMs)) return null;
  const remainingMs = state.scheduledAtMs! + Math.max(0, state.delayMs) - nowMs;
  if (!Number.isFinite(remainingMs)) return null;
  return Math.max(0, Math.ceil(remainingMs / 1_000));
}

function formatNextDialWord(attempt: number, next: number): string {
  const suffix = next > 0 ? `next in ${next} s` : 'dialing';
  return `reconnecting · attempt ${Math.trunc(attempt)}, ${suffix}`;
}

/** The "Link" row: `linked`, `reconnecting · attempt k, next in N s` (`dialing` once it is due), or `dialing`. */
export function linkWord(state: LinkState, nowMs: number): string {
  if (state.linked) return 'linked';
  if (state.refused) return 'refused';
  const next = nextDialInSeconds(state, nowMs);
  return next === null ? 'dialing' : formatNextDialWord(state.attempt, next);
}

function failureReasonSummary(reason: LinkFailureReason, url: string): string {
  return reason === 'unreachable'
    ? `No gateway answered at ${safeLinkUrl(url)}`
    : 'The gateway took the socket but never said hello';
}

function formatRetryTail(next: number | null): string {
  if (next === null) return '.';
  return `; ${next > 0 ? `trying again in ${next} s` : 'trying again now'}.`;
}

/** The status line for a connection failure (never the refusal words): what failed (at `url` when nothing
 * answered), and the next try. */
export function linkFailureLine(state: LinkState, url: string, nowMs: number): string | null {
  if (state.linked || state.reason === null) return null;
  return `${failureReasonSummary(state.reason, url)}${formatRetryTail(nextDialInSeconds(state, nowMs))}`;
}
