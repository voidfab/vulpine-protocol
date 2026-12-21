import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  BRAIN_CONTEXT_FEATURE,
  brainContextEvent,
  DIRECT_VERBS_FEATURE,
  directVerbRow,
  directVerbsEvent,
  type VoiceGatewayClientOptions,
} from '../src/index';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the gateway's closed verbs reach a skin that asked for them in its hello (`directVerbs: true`,
// the `direct_verbs` feature): one `direct_verbs` event at bind, the Admin's Direct verbs rows. A skin that did not ask
// keeps nothing even if a gateway sends it. These fakes are a socket, not a gateway.

const sitrep = {
  id: 'sitrep', what: 'Speaks the station status.', phrases: ['sitrep', 'sit rep'], enabled: 'on', when: 'always',
  uses_30d: 4, last_used_ms: '1761500000000',
};
const reading = {
  id: 'reading', what: 'Steers an open reading.', phrases: ['keep going'], enabled: 'when', when: 'while a reading is open',
  uses_30d: 0,
};

describe('directVerbsEvent', () => {
  test('rows in the event order, renamed for the skin', () => {
    expect(directVerbsEvent({ type: 'direct_verbs', verbs: [sitrep, reading] })).toEqual({
      type: 'direct_verbs',
      verbs: [
        { id: 'sitrep', what: 'Speaks the station status.', phrases: ['sitrep', 'sit rep'], enabled: 'on', when: 'always', uses30d: 4 },
        { id: 'reading', what: 'Steers an open reading.', phrases: ['keep going'], enabled: 'when', when: 'while a reading is open', uses30d: 0 },
      ],
    });
  });

  test('a row outside the shape is dropped; an event with none is no event', () => {
    expect(directVerbRow({ ...sitrep, enabled: 'maybe' })).toBeNull();
    expect(directVerbRow({ ...sitrep, phrases: [] })).toBeNull();
    expect(directVerbRow({ ...sitrep, id: 'x'.repeat(33) })).toBeNull();
    expect(directVerbRow({ ...sitrep, uses_30d: -1 })?.uses30d).toBe(0);
    expect(directVerbsEvent({ type: 'direct_verbs', verbs: [{ ...sitrep, what: '' }] })).toBeNull();
    expect(directVerbsEvent({ type: 'direct_verbs', verbs: 'sitrep' })).toBeNull();
    const many = Array.from({ length: 80 }, (_, n) => ({ ...sitrep, id: `v${n}` }));
    expect(directVerbsEvent({ type: 'direct_verbs', verbs: many })?.verbs).toHaveLength(64);
  });
});

async function bindFactClient(clientId: string, clientOptions: Partial<VoiceGatewayClientOptions>) {
  const opened = createOpenedClient({
    clientId,
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, ...clientOptions },
  });
  await completeHarnessHandshake(opened.socket, { features: ['presence', 'direct_verbs'] });
  return opened;
}

const declared = (sent: unknown[]): string[] => {
  const helloFrame = sent.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  const features: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
  return Array.isArray(features) ? features.filter((item): item is string => typeof item === 'string') : [];
};

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core keeps the direct verbs a skin asked for', () => {
  test('Vigil declares the feature and gets the rows once the gateway sends them', async () => {
    const { socket, events } = await bindFactClient('direct-verbs', { directVerbs: true });
    expect(declared(socket.sentJson())).toContain(DIRECT_VERBS_FEATURE);
    socket.receive({ type: 'direct_verbs', verbs: [sitrep, reading] }); await flushHarnessTick();
    const got = events.filter((event) => event.type === 'direct_verbs');
    expect(got).toHaveLength(1);
    expect(got[0]).toMatchObject({ verbs: [{ id: 'sitrep' }, { id: 'reading' }] });
  });

  test('a skin that did not ask neither declares it nor keeps a stray event', async () => {
    const { socket, events } = await bindFactClient('direct-verbs', { directVerbs: false });
    expect(declared(socket.sentJson())).not.toContain(DIRECT_VERBS_FEATURE);
    socket.receive({ type: 'direct_verbs', verbs: [sitrep] }); await flushHarnessTick();
    expect(events.some((event) => event.type === 'direct_verbs')).toBe(false);
  });
});

// the session's brain context after each turn (`brainContext: true`, the `brain_context` feature).
describe('brainContextEvent', () => {
  test('the counts, renamed for the skin; a missing window is null', () => {
    expect(brainContextEvent({ type: 'brain_context', context_used: 41312, context_limit: 256000, input: 2100, output: 312, cached: 38900 }))
      .toEqual({ type: 'brain_context', contextUsed: 41312, contextLimit: 256000, input: 2100, output: 312, cached: 38900 });
    expect(brainContextEvent({ type: 'brain_context', context_used: 12, input: 10, output: 2, cached: 0 })?.contextLimit).toBeNull();
    expect(brainContextEvent({ type: 'brain_context', context_used: -1, input: 0, output: 0, cached: 0 })).toBeNull();
    expect(brainContextEvent({ type: 'brain_context', context_used: 'many', input: 0, output: 0, cached: 0 })).toBeNull();
  });
});

describe('the Client Core keeps the brain context a skin asked for', () => {
  test('a skin that declared it gets each turn; one that did not keeps nothing', async () => {
    const on = await bindFactClient('brain-context', { brainContext: true });
    expect(declared(on.socket.sentJson())).toContain(BRAIN_CONTEXT_FEATURE);
    on.socket.receive({ type: 'brain_context', context_used: 41312, context_limit: 256000, input: 2100, output: 312, cached: 38900 });
    await flushHarnessTick();
    expect(on.events.filter((event) => event.type === 'brain_context')).toHaveLength(1);
    const off = await bindFactClient('brain-context', { brainContext: false });
    expect(declared(off.socket.sentJson())).not.toContain(BRAIN_CONTEXT_FEATURE);
    off.socket.receive({ type: 'brain_context', context_used: 1, input: 1, output: 1, cached: 0 });
    await flushHarnessTick();
    expect(off.events.some((event) => event.type === 'brain_context')).toBe(false);
  });
});
