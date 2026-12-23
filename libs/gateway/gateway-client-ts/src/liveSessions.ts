import type { ServerEvent } from '@voidfab/vulpine-protocol';
import { sidecarHealthFrom, type SidecarHealth } from './presentation/sidecarReport';
import { isBoundedSingleLineWord, isPlainObject } from '#textBoundary';
import { collectOwnBounded } from './wireBounds';

/**
 * One live session as the gateway lists it
 * (`list_sessions`, answered by `live_sessions`): admin_markers' rows, the
 * Admin's "Live sessions" rule, observable sessions first. A phone (role
 * `ui`) picks the id `observeSession` names from these.
 */
export type LiveSessionRow = {
  sessionId: string;
  /** `full | mic | speaker | ui`; null before the frontend declared it. */
  role: string | null;
  /** `overlay | codec | satellite`; null as `role`. */
  kind: string | null;
  textOnly: boolean;
  /** The session this `ui` connection follows, when it observes one. */
  observing: string | null;
  phase: string;
  /** A session `observeSession` may name (its frontend is not a `ui`). */
  observable: boolean;
  /** The hello's client word as the gateway wrote it (`glyph`, `convo-gpui`, … — admin_markers'
   * closed `CLIENT_WORDS`); null from an older gateway or outside 1–32 characters. Optional so a row built
   * by hand needs none. */
  client?: string | null;
  /** The session's room as the gateway wrote it (1–32 characters); null from an
   * older gateway. Optional as `client`. */
  room?: string | null;
  /** The frontend's sidecar window (the Glyph's conversation window) as its last `sidecar_report` left it;
   * null when none was reported, from an older gateway, or outside the frame's words. Optional as `client`. */
  sidecar?: SidecarHealth | null;
};

/** The most rows the client keeps from one answer. */
export const MAX_LIVE_SESSION_ROWS = 64;

const FORWARDED_OUTCOMES = new Set(['routed', 'refused', 'queued', 'gone']);

const own = (obj: object, key: string): unknown => (Object.hasOwn(obj, key) ? Reflect.get(obj, key) : undefined);

const text = (value: unknown, max = 64): string | null => (isBoundedSingleLineWord(value, max) ? value : null);

/** One wire row, or null when it is outside the row's shape. */
export function liveSessionRow(value: unknown): LiveSessionRow | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const sessionId = text(own(value, 'session_id'));
  const phase = text(own(value, 'phase'));
  if (!sessionId || !phase) return null;
  // a row from an older gateway (or with none) carries no room and no sidecar at all.
  const room = text(own(value, 'room'), 32);
  const sidecar = sidecarHealthFrom(own(value, 'sidecar'));
  return {
    sessionId,
    role: text(own(value, 'role')),
    kind: text(own(value, 'kind')),
    textOnly: own(value, 'text_only') === true,
    observing: text(own(value, 'observing')),
    phase,
    observable: own(value, 'observable') === true,
    client: text(own(value, 'client'), 32),
    ...(room ? { room } : {}),
    ...(sidecar ? { sidecar } : {}),
  };
}

export type LiveSessionsEvent = {
  type: 'live_sessions';
  sessions: LiveSessionRow[];
  observable: number;
  ownSession: string | null;
  /** The id of the `listSessions` this
   * answers (the Core routes each answer to its asker); null when the ask
   * named none. */
  requestId: string | null;
};

/** The Core event for the gateway's `live_sessions` answer; rows outside the
 * shape are dropped, at most MAX_LIVE_SESSION_ROWS kept. */
export function liveSessionsEvent(event: Extract<ServerEvent, { type: 'live_sessions' }>): LiveSessionsEvent {
  if (!isPlainObject(event)) {
    return { type: 'live_sessions', sessions: [], observable: 0, ownSession: null, requestId: null };
  }
  const sessions = collectOwnBounded(own(event, 'sessions'), MAX_LIVE_SESSION_ROWS, liveSessionRow);
  return {
    type: 'live_sessions',
    sessions,
    observable: sessions.filter((row) => row.observable).length,
    ownSession: text(own(event, 'own_session')),
    requestId: text(own(event, 'request_id')),
  };
}

/** What became of an avatar action sent to another session
 * (`sendAvatarAction(action, sessionId)`): `routed` (with the frontend's
 * `receipt` when one came), `refused` (that session's router; `reason`),
 * `queued` (the gateway's wait ran out first) or `gone`. */
export type AvatarForwardedEvent = {
  type: 'avatar_forwarded';
  sessionId: string;
  outcome: string;
  actionId: string | null;
  receipt: string | null;
  reason: string | null;
};

export function avatarForwardedEvent(event: Extract<ServerEvent, { type: 'avatar_forwarded' }>): AvatarForwardedEvent {
  if (!event || typeof event !== 'object') {
    return { type: 'avatar_forwarded', sessionId: 'unknown', outcome: 'gone', actionId: null, receipt: null, reason: null };
  }
  const sessionId = text(own(event, 'session_id')) ?? 'unknown';
  const rawOutcome = text(own(event, 'outcome'), 32);
  const outcome = rawOutcome && FORWARDED_OUTCOMES.has(rawOutcome) ? rawOutcome : 'gone';
  return {
    type: 'avatar_forwarded',
    sessionId,
    outcome,
    actionId: text(own(event, 'action_id')),
    receipt: text(own(event, 'receipt'), 32),
    reason: text(own(event, 'reason')),
  };
}

/** The line `vulpine-glyphctl avatar --session` prints, and whether it is a refusal
 * (the frontend or the router refused it, or the session went away). */
export function avatarForwardedLine(event: AvatarForwardedEvent): { ok: boolean; line: string } {
  const safe = isPlainObject(event) ? event : null;
  const sessionId = text(safe ? own(safe, 'sessionId') : undefined) ?? 'unknown';
  const reason = text(safe ? own(safe, 'reason') : undefined) ?? 'refused';
  const outcome = safe ? own(safe, 'outcome') : undefined;
  const receipt = safe ? own(safe, 'receipt') : undefined;
  const who = `${sessionId}'s rig`;
  if (outcome === 'routed') {
    if (receipt === 'drawn') return { ok: true, line: `routed: ${who} painted it` };
    if (receipt === 'refused') {
      return { ok: false, line: `refused: ${who} did not draw it (${reason})` };
    }
    return { ok: true, line: `routed: sent to ${who}; no receipt came` };
  }
  if (outcome === 'refused') {
    return { ok: false, line: `refused: ${sessionId}'s router refused it (${reason})` };
  }
  if (outcome === 'queued') return { ok: false, line: `queued: ${sessionId} did not take it in time` };
  return { ok: false, line: `gone: ${sessionId} went away before routing it` };
}
