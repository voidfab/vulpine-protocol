import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { controlOffered, OFFERED_CONTROLS, type VoiceGatewayClient } from '../src/index';
import {
  createBoundClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// every additive client control goes through one "feature
// offered" check in the Client Core's send path: a gateway whose hello does
// not offer the control's feature predates it and would answer `invalid_json`
// (an error the skin shows in its error phase), so the control is dropped with
// one trace per type, never sent. These fakes are a socket, not a gateway
// qualification.

const fixture = /* SAFETY: test fixture JSON matches target schema */ JSON.parse(
  readFileSync(new URL('./fixtures/hello-capability.v1.json', import.meta.url), 'utf8'),
) as { server_hello: { features: string[] } };

describe('controlOffered', () => {
  test('a core control always may go; an additive one only when offered', () => {
    const none = new Set<string>();
    expect(controlOffered('get_state', none)).toBe(true);
    expect(controlOffered('text_utterance', none)).toBe(true);
    for (const type of ['render_receipt', 'avatar_action', 'rig_report', 'observe_session']) {
      expect(controlOffered(type, none)).toBe(false);
      expect(controlOffered(type, new Set([OFFERED_CONTROLS[type]!]))).toBe(true);
    }
  });

  test("the gateway's hello (the canonical fixture) offers every additive control's feature", () => {
    for (const feature of Object.values(OFFERED_CONTROLS)) expect(fixture.server_hello.features).toContain(feature);
  });
});

let traces: Array<{ event: string; data?: JsonRecord }>;

async function bound(features: string[]) {
  return createBoundClient({
    clientId: 'offered',
    features,
    clientOptions: {
      model: 'm',
      url: 'ws://127.0.0.1:8780',
      renderKinds: ['bar.v1'],
      onTrace: (event, data) => { traces.push({ event, data }); },
    },
  });
}

const additive = (frames: unknown[]) =>
  frames
    .map((frame) => (typeof frame === 'object' && frame !== null ? String(Reflect.get(frame, 'type')) : ''))
    .filter((type) => Object.hasOwn(OFFERED_CONTROLS, type));

function sendAll(voice: VoiceGatewayClient, receive: (payload: unknown) => void) {
  const results = [
    voice.sendRenderReceipt('render-1', 'bar.v1', { outcome: 'drawn' }),
    voice.sendAvatarAction({ type: 'set_state', state: 'thinking' }),
    voice.observeSession(),
  ];
  voice.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle' });
  // A malformed render frame with a usable id is answered with a drop receipt.
  receive({ type: 'render', render_id: 'r-2', kind: 'bar.v1', data: {}, status: 'done' });
  return results;
}

beforeEach(() => {
  installHarnessGlobals();
  traces = [];
});
afterEach(restoreHarnessGlobals);

describe('the Client Core sends an additive control only when offered', () => {
  test('an older gateway (no offer) is sent none of them, with one trace per type and no error', async () => {
    const { client: voice, socket, events } = await bound(['presence', 'get_state']);
    expect(sendAll(voice, (payload) => { socket.receive(payload); })).toEqual([false, false, false]);
    await flushHarnessTick();
    sendAll(voice, (payload) => { socket.receive(payload); });
    await flushHarnessTick();
    expect(additive(socket.sentJson())).toEqual([]);
    const dropped = traces.filter((trace) => trace.event === 'control_not_offered').map((trace) => trace.data?.type);
    expect(dropped.sort()).toEqual(['avatar_action', 'observe_session', 'render_receipt']);
    expect(events.filter((event) => event.type === 'error')).toEqual([]);
    // A core control still goes.
    expect(voice.requestState()).toBe(true);
  });

  test('a gateway that offers them is sent each one', async () => {
    const { client: voice, socket } = await bound(['presence', 'get_state', ...Object.values(OFFERED_CONTROLS)]);
    expect(sendAll(voice, (payload) => { socket.receive(payload); })).toEqual([true, true, true]);
    await flushHarnessTick();
    expect(additive(socket.sentJson()).sort()).toEqual(['avatar_action', 'observe_session', 'render_receipt', 'render_receipt', 'rig_report']);
    expect(traces.some((trace) => trace.event === 'control_not_offered')).toBe(false);
  });
});
