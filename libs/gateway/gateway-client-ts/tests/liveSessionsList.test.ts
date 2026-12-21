import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  avatarForwardedEvent,
  avatarForwardedLine,
  controlOffered,
  liveSessionsEvent,
  MAX_LIVE_SESSION_ROWS,
} from '../src/index';
import { CONTROL_CLASSES, OFFERED_CONTROLS } from '../src/offeredControls';
import {
  createBoundClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// `list_sessions` and the forwarded avatar
// action's answer, as the Client Core reads them.

const row = (id: string, observable: boolean, role = 'full') => ({
  session_id: id,
  connection_id: `c-${id}`,
  role,
  kind: 'overlay',
  text_only: role === 'ui',
  observing: null,
  phase: 'listening',
  observable,
});

const boundClient = (features: string[]) =>
  createBoundClient({
    clientId: 'live-sessions-test',
    features,
    clientOptions: { model: 'm' },
  });

const listSessionsSent = (frames: unknown[]) =>
  frames.filter((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'list_sessions');

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('list_sessions', () => {
  test('the control is additive behind the list_sessions feature and gates request_id by capability', async () => {
    expect(OFFERED_CONTROLS.list_sessions).toBe('list_sessions');
    expect(CONTROL_CLASSES.list_sessions).toBe('additive');
    expect(controlOffered('list_sessions', new Set(['observe_session']))).toBe(false);
    expect(controlOffered('list_sessions', new Set(['list_sessions']))).toBe(true);

    const withoutFeature = await boundClient(['observe_session']);
    expect(withoutFeature.client.listSessions('ask-0')).toBe(false);
    expect(listSessionsSent(withoutFeature.socket.sentJson())).toEqual([]);

    // the bare frame still goes when the id is not offered.
    const bareGateway = await boundClient(['list_sessions']);
    expect(bareGateway.client.listSessions('ask-1')).toBe(true);
    expect(listSessionsSent(bareGateway.socket.sentJson())).toEqual([{ type: 'list_sessions' }]);

    const echoedGateway = await boundClient(['list_sessions', 'list_sessions_request_id']);
    expect(echoedGateway.client.listSessions('ask-2')).toBe(true);
    expect(listSessionsSent(echoedGateway.socket.sentJson())).toEqual([
      { type: 'list_sessions', request_id: 'ask-2' },
    ]);
  });

  test('the answer becomes typed rows; rows outside the shape are dropped and the count recomputed', () => {
    const event = liveSessionsEvent({
      type: 'live_sessions',
      sessions: [row('s-glyph', true), row('s-phone', false, 'ui'), { session_id: '' }, 'junk', null],
      observable: 9,
      own_session: 's-phone',
    });
    expect(event.type).toBe('live_sessions');
    expect(event.sessions.map((r) => r.sessionId)).toEqual(['s-glyph', 's-phone']);
    expect(event.sessions[1]).toEqual({
      sessionId: 's-phone', role: 'ui', kind: 'overlay', textOnly: true, observing: null, phase: 'listening', observable: false,
      client: null,
    });
    expect(event.observable).toBe(1);
    expect(event.ownSession).toBe('s-phone');
    const many = liveSessionsEvent({
      type: 'live_sessions',
      sessions: Array.from({ length: 100 }, (_, i) => row(`s-${i}`, true)),
      observable: 100,
    });
    expect(many.sessions).toHaveLength(MAX_LIVE_SESSION_ROWS);
    expect(many.ownSession).toBeNull();
  });

  test("a row keeps the gateway's client word (convo-gpui names the native window)", () => {
    const event = liveSessionsEvent({
      type: 'live_sessions',
      sessions: [
        { ...row('s-glyph', true), client: 'glyph' },
        { ...row('s-window', false, 'ui'), client: 'convo-gpui' },
        { ...row('s-odd', false, 'ui'), client: 'x'.repeat(33) },
        { ...row('s-num', false, 'ui'), client: 7 },
      ],
      observable: 1,
    });
    expect(event.sessions.map((r) => r.client)).toEqual(['glyph', 'convo-gpui', null, null]);
  });

  test('the Core forwards both live_sessions and avatar_forwarded wire frames as typed events', async () => {
    const { client, socket, events } = await boundClient(['list_sessions', 'list_sessions_request_id']);
    expect(client.listSessions('ask-9')).toBe(true);

    socket.receive({
      type: 'live_sessions',
      request_id: 'ask-9',
      sessions: [row('s-glyph', true), row('s-phone', false, 'ui'), { session_id: '' }],
      observable: 99,
      own_session: 's-phone',
    });
    socket.receive({
      type: 'avatar_forwarded',
      session_id: 'vigil',
      outcome: 'routed',
      action_id: 'act-1',
      receipt: 'drawn',
    });
    await flushHarnessTick();

    const live = events.find((e) => e.type === 'live_sessions');
    expect(live).toEqual({
      type: 'live_sessions',
      requestId: 'ask-9',
      sessions: [
        { sessionId: 's-glyph', role: 'full', kind: 'overlay', textOnly: false, observing: null, phase: 'listening', observable: true, client: null },
        { sessionId: 's-phone', role: 'ui', kind: 'overlay', textOnly: true, observing: null, phase: 'listening', observable: false, client: null },
      ],
      observable: 1,
      ownSession: 's-phone',
    });

    const forwarded = events.find((e) => e.type === 'avatar_forwarded');
    expect(forwarded).toEqual({
      type: 'avatar_forwarded',
      sessionId: 'vigil',
      outcome: 'routed',
      actionId: 'act-1',
      receipt: 'drawn',
      reason: null,
    });
  });
});

describe('avatar_forwarded', () => {
  const forwarded = (fields: Record<string, string>) => avatarForwardedEvent({
    type: 'avatar_forwarded', session_id: 'vigil', outcome: 'routed', ...fields,
  });

  test('each outcome has its line, and only routed without a refusal is ok', () => {
    expect(avatarForwardedLine(forwarded({ receipt: 'drawn', action_id: 'a-1' }))).toEqual({ ok: true, line: "routed: vigil's rig painted it" });
    expect(avatarForwardedLine(forwarded({}))).toEqual({ ok: true, line: "routed: sent to vigil's rig; no receipt came" });
    expect(avatarForwardedLine(forwarded({ receipt: 'refused', reason: 'no_rig' }))).toEqual({
      ok: false, line: "refused: vigil's rig did not draw it (no_rig)",
    });
    expect(avatarForwardedLine(forwarded({ outcome: 'refused', reason: 'unknown_argument' }))).toEqual({
      ok: false, line: "refused: vigil's router refused it (unknown_argument)",
    });
    expect(avatarForwardedLine(forwarded({ outcome: 'queued' })).ok).toBe(false);
    expect(avatarForwardedLine(forwarded({ outcome: 'gone' }))).toEqual({ ok: false, line: 'gone: vigil went away before routing it' });
  });

  test('the optional words become null', () => {
    expect(forwarded({})).toEqual({
      type: 'avatar_forwarded', sessionId: 'vigil', outcome: 'routed', actionId: null, receipt: null, reason: null,
    });
  });
});
