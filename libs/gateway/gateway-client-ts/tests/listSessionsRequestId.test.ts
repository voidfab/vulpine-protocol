import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { fieldOffered, OFFERED_FIELDS, type LiveSessionsEvent, type VoiceClientEvent } from '../src/index';
import { createBoundClient, flushHarnessTick, installHarnessGlobals, restoreHarnessGlobals } from './clientHarness';

// (IDEAS): a request id on list_sessions.
// The Glyph's Live sessions card and `vulpine-glyphctl sessions` ask on one
// connection; each must take only its own answer. The id rides the frame
// only when the gateway's hello offers `list_sessions_request_id`; the Core
// routes each answer (and a list's `observe_unavailable` refusal) to its
// asker by the echoed id, and an older gateway's answers, which come in order,
// to the asks oldest first. These fakes are a socket, not a gateway.

const fixture = /* SAFETY: test fixture JSON matches target schema */ JSON.parse(
  readFileSync(new URL('./fixtures/hello-capability.v1.json', import.meta.url), 'utf8'),
) as { server_hello: { features: string[] } };

const row = (id: string) => ({ session_id: id, role: 'full', kind: 'overlay', text_only: false, observing: null, phase: 'listening', observable: true });

function bindListSessionsClient(features: string[]) {
  return createBoundClient({
    clientId: 'list-sessions-id',
    clientOptions: { model: 'm' },
    features,
  });
}

const lists = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'list_sessions',
);
const answers = (events: VoiceClientEvent[]): LiveSessionsEvent[] =>
  events.filter((event): event is LiveSessionsEvent => event.type === 'live_sessions');

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('list_sessions with a request id', () => {
  test('a gateway that echoes: each asker on one client takes only its own answer, whatever the order', async () => {
    const { client: voice, socket, events } = await bindListSessionsClient(['list_sessions', 'list_sessions_request_id']);
    expect(voice.listSessions('card-1')).toBe(true);
    expect(voice.listSessions('glyphctl-7')).toBe(true);
    expect(lists(socket.sentJson())).toEqual([
      { type: 'list_sessions', request_id: 'card-1' },
      { type: 'list_sessions', request_id: 'glyphctl-7' },
    ]);
    // The gateway answers the second ask first.
    socket.receive({ type: 'live_sessions', sessions: [row('s-b')], observable: 1, own_session: 's-glyph', request_id: 'glyphctl-7' });
    socket.receive({ type: 'live_sessions', sessions: [row('s-a')], observable: 1, own_session: 's-glyph', request_id: 'card-1' });
    await flushHarnessTick();
    expect(answers(events).map((event) => [event.requestId, event.sessions[0]?.sessionId])).toEqual([
      ['glyphctl-7', 's-b'],
      ['card-1', 's-a'],
    ]);
  });

  test('an older gateway gets the bare frame, and its in-order answers go to the asks oldest first', async () => {
    const { client: voice, socket, events } = await bindListSessionsClient(['list_sessions']);
    expect(voice.listSessions('card-1')).toBe(true);
    expect(voice.listSessions('glyphctl-7')).toBe(true);
    expect(lists(socket.sentJson())).toEqual([{ type: 'list_sessions' }, { type: 'list_sessions' }]);
    socket.receive({ type: 'live_sessions', sessions: [row('s-a')], observable: 1 });
    socket.receive({ type: 'error', code: 'observe_unavailable', message: 'this gateway publishes no session rows' });
    await flushHarnessTick();
    expect(answers(events).map((event) => event.requestId)).toEqual(['card-1']);
    const refusal = events.find((event) => event.type === 'error');
    expect(refusal).toMatchObject({ type: 'error', code: 'observe_unavailable', requestId: 'glyphctl-7' });
  });

  test("a list's refusal carries its echoed id; an ask without an id gets an answer with none", async () => {
    const { client: voice, socket, events } = await bindListSessionsClient(['list_sessions', 'list_sessions_request_id']);
    expect(voice.listSessions()).toBe(true);
    expect(voice.listSessions('card-2')).toBe(true);
    expect(lists(socket.sentJson())).toEqual([{ type: 'list_sessions' }, { type: 'list_sessions', request_id: 'card-2' }]);
    socket.receive({ type: 'error', code: 'observe_unavailable', message: 'none', request_id: 'card-2' });
    socket.receive({ type: 'live_sessions', sessions: [], observable: 0 });
    await flushHarnessTick();
    expect(events.find((event) => event.type === 'error')).toMatchObject({ requestId: 'card-2' });
    expect(answers(events).map((event) => event.requestId)).toEqual([null]);
  });

  test('an id outside the shape is refused before anything is sent; a gateway without list_sessions is asked nothing', async () => {
    const { client: voice, socket } = await bindListSessionsClient(['list_sessions', 'list_sessions_request_id']);
    expect(voice.listSessions('')).toBe(false);
    expect(voice.listSessions('x'.repeat(65))).toBe(false);
    expect(voice.listSessions('has space')).toBe(false);
    expect(lists(socket.sentJson())).toEqual([]);
    const older = await bindListSessionsClient(['presence']);
    expect(older.client.listSessions('card-1')).toBe(false);
    expect(lists(older.socket.sentJson())).toEqual([]);
  });

  test('the field is offered by the canonical hello, and only by a hello that names it', () => {
    expect(OFFERED_FIELDS['list_sessions.request_id']).toBe('list_sessions_request_id');
    expect(fixture.server_hello.features).toContain('list_sessions_request_id');
    expect(fieldOffered('list_sessions.request_id', new Set(['list_sessions']))).toBe(false);
    expect(fieldOffered('list_sessions.request_id', new Set(['list_sessions_request_id']))).toBe(true);
    expect(fieldOffered('not_a.field', new Set())).toBe(true);
  });
});
