import { afterEach, beforeEach, describe, expect, setSystemTime, test } from 'bun:test';
import { PROTOCOL_VERSION, type InteractionModeReceipt } from '@voidfab/vulpine-protocol';
import * as core from '../src/index';
import { VoiceGatewayClient, type VoiceClientEvent } from '../src/index';
import {
  flushHarnessTick as flush,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessSocket,
} from './clientHarness';

type Receipt = { owner_id: string; resume_token: string; lease_generation: number };
const receipt: Receipt = {
  owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101',
  resume_token: '01'.repeat(32),
  lease_generation: 1,
};
const hello = { type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true };
const retryCodes = ['owner_busy', 'owner_attachment_capacity'];
const accepted = (owner: unknown = receipt) => ({
  type: 'capabilities_accepted', input_sample_rate_hz: 24000,
  input_channels: 1, binary_audio: true, owner,
});
function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((done) => { resolve = done; });
  return { promise, resolve };
}

let sockets: readonly HarnessSocket[];
let saved: Receipt | null;
let writes: Array<{ gateway: string; receipt: Receipt }>;
let store: {
  load: (gateway: string) => Receipt | null | Promise<Receipt | null>;
  save: (gateway: string, value: Receipt) => void | Promise<void>;
};
function client(url = 'ws://127.0.0.1:8780') {
  // full-step jitter keeps the backoff steps exact here; tests/reconnectBackoff.test.ts proves the spread.
  const options = { clientId: 'same-label', agent: 'operator', model: 'startup-model', url, ownerStore: store, reconnectJitter: () => 1 };
  const result = registerHarnessClient(new VoiceGatewayClient(options));
  result.connect();
  harnessSockets().at(-1)!.onopen?.();
  return result;
}
beforeEach(() => {
  saved = null;
  writes = [];
  store = {
    load: () => saved,
    save: (gateway, value) => { saved = { ...value }; writes.push({ gateway, receipt: { ...value } }); },
  };
  installHarnessGlobals();
  sockets = harnessSockets();
});
afterEach(restoreHarnessGlobals);

const radioReceipt = {
  requested: null, effective: 'radio', live: 'radio', schema_version: 1,
  policy_digest: 'ab'.repeat(32), source: 'builtin_default', apply_class: 'session_rebind', generation: 1,
} as const;
const radioSession = (interaction_mode: unknown = radioReceipt, session_id = 'radio-one') => ({
  type: 'session_started', session_id, continuity_id: 'continuity', model: null, interaction_mode,
});
async function admitRadioSocket(socket: HarnessSocket, lease_generation = 1, owner: Receipt = receipt) {
  socket.receive(hello); await flush();
  socket.receive(accepted({ ...owner, lease_generation })); await flush();
}

describe('interaction phase admission', () => {
  test('preserves all six wire interaction phases in order', async () => {
    const instance = client();
    const socket = sockets[0]!;
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    await admitRadioSocket(socket);
    socket.receive(radioSession());
    await flush();
    events.length = 0;
    const phases = ['idle', 'listening', 'armed', 'thinking', 'speaking', 'interrupted'] as const;
    for (const phase of phases) socket.receive({ type: 'phase', phase });
    await flush();
    expect(events).toEqual(phases.map((phase) => ({ type: 'phase', phase })));
    expect(socket.closed).toBe(false);
  });

  for (const phase of [undefined, null, 42, {}, [], 'connecting', 'error', 'Listening', ' listening', 'listening ', '__proto__']) {
    test(`rejects malformed or local-only wire phase ${JSON.stringify(phase)}`, async () => {
      const instance = client();
      const socket = sockets[0]!;
      const events: VoiceClientEvent[] = [];
      instance.onEvent((event) => { events.push(event); });
      await admitRadioSocket(socket);
      socket.receive(radioSession());
      await flush();
      events.length = 0;
      socket.receive({ type: 'phase', phase });
      await flush();
      expect(events.filter((event) => event.type === 'phase')).toEqual([]);
      expect(socket.closed).toBe(true);
      expect(events.filter((event) => event.type === 'error')).toEqual([
        { type: 'error', message: 'interaction_phase_invalid: unsupported Gateway phase' },
      ]);
    });
  }

  test('a stale phase callback cannot retire or publish into the successor', async () => {
    const instance = client();
    const predecessor = sockets[0]!;
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    await admitRadioSocket(predecessor);
    predecessor.receive(radioSession());
    await flush();
    predecessor.readyState = 3;
    instance.connect();
    const successor = sockets[1]!;
    successor.onopen?.();
    await admitRadioSocket(successor, 2);
    successor.receive(radioSession(radioReceipt, 'successor'));
    await flush();
    events.length = 0;
    predecessor.receive({ type: 'phase', phase: 'future_phase' });
    predecessor.receive({ type: 'phase', phase: 'speaking' });
    successor.receive({ type: 'phase', phase: 'armed' });
    await flush();
    expect(events).toEqual([{ type: 'phase', phase: 'armed' }]);
    expect(successor.closed).toBe(false);
  });

  test('rejects unsupported wire interaction phases', async () => {
    const instance = client();
    const socket = sockets[0]!;
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    await admitRadioSocket(socket);
    socket.receive(radioSession());
    await flush();
    events.length = 0;

    socket.receive({ type: 'phase', phase: 'future_phase' });
    await flush();

    expect(events.filter((event) => event.type === 'phase')).toEqual([]);
    expect(socket.closed).toBe(true);
    expect(events.filter((event) => event.type === 'error')).toEqual([
      { type: 'error', message: 'interaction_phase_invalid: unsupported Gateway phase' },
    ]);
  });
});

describe('authoritative radio receipt', () => {
  for (const [state, readyState] of [['CLOSING', 2], ['CLOSED', 3]] as const) {
    async function replaceClosingPredecessor() {
      const instance = client(); const predecessor = sockets[0]!;
      const events: VoiceClientEvent[] = [];
      instance.onEvent((event) => { events.push(event); });
      await admitRadioSocket(predecessor);
      predecessor.receive({ ...radioSession(radioReceipt, 'session-A'), model: 'confirmed-A-model' });
      await flush();
      expect(instance.getInteractionMode()).toEqual(radioReceipt);
      expect(events.filter((event) => event.type === 'session')).toHaveLength(1);
      expect(instance.switchModel('unacknowledged-model')).toBe(true);
      // Browser readyState changes before its queued close callback is delivered.
      // Do not disconnect, restart, or fire onclose before public connect().
      predecessor.readyState = readyState;
      instance.connect();
      expect(sockets).toHaveLength(2);
      const successor = sockets[1]!;
      expect(successor).not.toBe(predecessor);
      events.length = 0;
      return { instance, predecessor, successor, events };
    }

    test(`closing predecessor ${state}: connect immediately revokes session A receipt`, async () => {
      const { instance, predecessor } = await replaceClosingPredecessor();
      const immediatelyAfterConnect = instance.getInteractionMode();
      predecessor.onclose?.();
      expect(immediatelyAfterConnect).toBeNull();
    });

    test(`closing predecessor ${state}: successor model_changed cannot publish session A authority`, async () => {
      const { predecessor, successor, events } = await replaceClosingPredecessor();
      successor.onopen?.();
      await admitRadioSocket(successor, 2);
      expect(successor.sent.at(-1)).toMatchObject({ type: 'start_session' });
      successor.receive({ type: 'model_changed', model: 'premature-successor-model' });
      await flush();
      const published = events.filter((event) => event.type === 'model_changed' || event.type === 'session');
      predecessor.onclose?.();
      expect(published).toEqual([]);
    });

    test(`closing predecessor ${state}: session B generation 1 is admitted and survives late old close`, async () => {
      const { instance, predecessor, successor, events } = await replaceClosingPredecessor();
      successor.onopen?.();
      await admitRadioSocket(successor, 2);
      // The same policy isolates generation reset from policy-change validation.
      successor.receive({ ...radioSession(radioReceipt, 'session-B'), continuity_id: 'continuity-B', model: 'B-model' });
      await flush();
      const beforeLateClose = instance.getInteractionMode();
      const eventsBeforeLateClose = [...events];
      predecessor.onclose?.();
      await flush();
      // Deliver late close even on RED; this test is independent of the getter
      // and premature-model regressions, so neither can hide B's refusal.
      expect(eventsBeforeLateClose.filter((event) => event.type === 'session')).toEqual([
        { type: 'session', sessionId: 'session-B', continuityId: 'continuity-B', sessionName: 'gateway:operator:', model: 'B-model', interactionMode: radioReceipt },
      ]);
      expect(beforeLateClose).toEqual(radioReceipt);
      expect(instance.getInteractionMode()).toBe(beforeLateClose);
      expect(events).toEqual(eventsBeforeLateClose);
      expect(successor.closed).toBe(false);
      expect(instance.sendUtterance('B remains authorized')).toBe(true);
    });

    test(`closing predecessor ${state}: replacement preserves confirmed model and durable owner resume`, async () => {
      const { predecessor, successor } = await replaceClosingPredecessor();
      successor.onopen?.();
      await admitRadioSocket(successor, 2);
      expect(successor.sent[0]).toMatchObject({ type: 'hello', owner: {
        mode: 'resume', owner_id: receipt.owner_id, resume_token: receipt.resume_token,
      } });
      expect(successor.sent.at(-1)).toMatchObject({
        type: 'start_session', model: 'confirmed-A-model', interaction_mode: null,
      });
      expect(saved).toEqual({ ...receipt, lease_generation: 2 });
      const durableBeforeLateClose = saved;
      predecessor.onclose?.();
      expect(saved).toBe(durableBeforeLateClose);
      expect(successor.closed).toBe(false);
    });
  }

  test('valid explicit and default selection is sent and only receipts become live', async () => {
    for (const source of ['builtin_default', 'loadout_default', 'requested'] as const) {
      saved = null;
      const interactionMode = source === 'requested' ? 'radio' as const : undefined;
      const options = { clientId: 'radio', agent: 'agent', ownerStore: store, interactionMode };
      const instance = new VoiceGatewayClient(options); registerHarnessClient(instance);
      expect(instance.getInteractionMode()).toBeNull();
      const events: VoiceClientEvent[] = [];
      instance.onEvent((event) => { events.push(event); });
      instance.connect(); const socket = sockets.at(-1)!;
      await admitRadioSocket(socket);
      expect(socket.sent.at(-1)?.interaction_mode).toBe(interactionMode ?? null);
      expect(instance.getInteractionMode()).toBeNull();
      const policy = { ...radioReceipt, requested: interactionMode ?? null, source };
      socket.receive(radioSession(policy)); await flush();
      expect(instance.getInteractionMode()).toEqual(policy);
      expect(instance.getInteractionMode()).not.toBe(policy);
      expect(Object.isFrozen(instance.getInteractionMode())).toBe(true);
      expect(events.find((event) => event.type === 'session')).toMatchObject({ interactionMode: policy });
      const peer = registerHarnessClient(new VoiceGatewayClient(options));
      expect(peer.getInteractionMode()).toBeNull();
      instance.disconnect(); expect(instance.getInteractionMode()).toBeNull();
    }
  });

  test('socket close clears policy and a retired ready callback cannot publish a session', async () => {
    const instance = client(); const socket = sockets[0]!;
    const gate = deferred(); const events: VoiceClientEvent[] = [];
    instance.onEvent(async (event) => {
      events.push(event);
      if (event.type === 'ready') await gate.promise;
    });
    await admitRadioSocket(socket); socket.receive(radioSession()); await flush();
    expect(instance.getInteractionMode()).toEqual(radioReceipt);
    socket.close(); socket.onclose?.();
    expect(instance.getInteractionMode()).toBeNull();
    instance.connect(); const successor = sockets.at(-1)!;
    await admitRadioSocket(successor, 2);
    gate.resolve(); await flush();
    expect(events.some((event) => event.type === 'session')).toBe(false);
    successor.receive(radioSession()); await flush();
    expect(instance.getInteractionMode()).toEqual(radioReceipt);
    expect(events.filter((event) => event.type === 'session')).toHaveLength(1);
  });

  test('model callback cannot publish or change authority before session admission', async () => {
    const instance = client(); const socket = sockets[0]!;
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    await admitRadioSocket(socket);
    socket.receive({ type: 'model_changed', model: 'premature-model' }); await flush();
    expect(events.filter((event) => event.type === 'session' || event.type === 'model_changed')).toEqual([]);
    expect(instance.getInteractionMode()).toBeNull();
    instance.disconnect(); instance.connect();
    const successor = sockets.at(-1)!;
    await admitRadioSocket(successor, 2);
    expect(successor.sent.at(-1)).toMatchObject({ type: 'start_session', model: 'startup-model' });
  });

  test('model callback disconnect cannot publish a retired session', async () => {
    const instance = client(); const socket = sockets[0]!;
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => {
      events.push(event);
      if (event.type === 'model_changed') instance.disconnect();
    });
    await admitRadioSocket(socket); socket.receive(radioSession()); await flush();
    events.length = 0;
    socket.receive({ type: 'model_changed', model: 'confirmed-model' }); await flush();
    expect(events).toEqual([{ type: 'model_changed', model: 'confirmed-model' }]);
    expect(instance.getInteractionMode()).toBeNull();
    expect(instance.sendUtterance('retired')).toBe(false);
  });

  test('model callback continuation cannot mix predecessor model with successor admission', async () => {
    const instance = client(); const socket = sockets[0]!;
    const gate = deferred(); const entered = deferred(); const events: VoiceClientEvent[] = [];
    instance.onEvent(async (event) => {
      events.push(event);
      if (event.type === 'model_changed') { entered.resolve(); await gate.promise; }
    });
    await admitRadioSocket(socket); socket.receive(radioSession()); await flush();
    socket.receive({ type: 'model_changed', model: 'predecessor-model' });
    await entered.promise;
    socket.close(); socket.onclose?.();
    instance.connect(); const successor = sockets.at(-1)!;
    await admitRadioSocket(successor, 2);
    const successorPolicy = { ...radioReceipt, policy_digest: 'cd'.repeat(32) };
    successor.receive({ ...radioSession(successorPolicy, 'successor-session'), continuity_id: 'successor-continuity', model: 'successor-model' });
    await flush();
    const admitted = instance.getInteractionMode();
    const before = [...events];
    gate.resolve(); await flush();
    expect(events).toEqual(before);
    expect(instance.getInteractionMode()).toBe(admitted);
    expect(events.filter((event) => event.type === 'session').at(-1)).toMatchObject({
      sessionId: 'successor-session', continuityId: 'successor-continuity', model: 'successor-model', interactionMode: successorPolicy,
    });
    instance.disconnect(); instance.connect();
    await admitRadioSocket(sockets.at(-1)!, 3);
    expect(sockets.at(-1)!.sent.at(-1)).toMatchObject({ type: 'start_session', model: 'successor-model' });
  });

  test('model callback valid control publishes confirmed model with admitted receipt', async () => {
    const instance = client(); const socket = sockets[0]!;
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    await admitRadioSocket(socket); socket.receive(radioSession()); await flush();
    const admitted = instance.getInteractionMode();
    events.length = 0;
    socket.receive({ type: 'model_changed', model: 'confirmed-model' }); await flush();
    expect(events).toEqual([
      { type: 'model_changed', model: 'confirmed-model' },
      { type: 'session', sessionId: 'radio-one', continuityId: 'continuity', sessionName: 'gateway:operator:', model: 'confirmed-model', interactionMode: admitted },
    ]);
    expect(instance.getInteractionMode()).toBe(admitted);
    expect(Object.isFrozen(admitted)).toBe(true);
  });

  test('rejects malformed and incoherent receipts without publishing a session', async () => {
    const invalid: unknown[] = [null, [], {}, { ...radioReceipt, effective: 'open' },
      { ...radioReceipt, live: 'open' }, { ...radioReceipt, schema_version: 2 },
      { ...radioReceipt, policy_digest: 'bad' }, { ...radioReceipt, source: 'other' },
      { ...radioReceipt, source: 'requested' }, { ...radioReceipt, requested: 'radio' },
      { ...radioReceipt, apply_class: 'in_place' }, { ...radioReceipt, generation: 0 },
      { ...radioReceipt, generation: 1.5 }, { ...radioReceipt, generation: 2 ** 32 },
      { ...radioReceipt, generation: 2 }, { ...radioReceipt, extra: true }];
    for (const policy of invalid) {
      saved = null;
      const instance = client(); const socket = sockets.at(-1)!;
      const events: VoiceClientEvent[] = [];
      instance.onEvent((event) => { events.push(event); });
      await admitRadioSocket(socket); socket.receive(radioSession(policy)); await flush();
      expect(socket.closed).toBe(true);
      expect(instance.getInteractionMode()).toBeNull();
      expect(events.some((event) => event.type === 'ready' || event.type === 'session')).toBe(false);
    }
  });

  test('model rebind preserves policy, rotation increments it and reconnect resets it', async () => {
    const instance = client(); const socket = sockets[0]!;
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    await admitRadioSocket(socket); socket.receive(radioSession()); await flush();
    socket.receive({ type: 'model_changed', model: 'new-model' }); await flush();
    expect(instance.getInteractionMode()).toEqual(radioReceipt);
    socket.receive(radioSession()); await flush();
    socket.receive(radioSession({ ...radioReceipt, generation: 2 }, 'radio-two')); await flush();
    expect(instance.getInteractionMode()?.generation).toBe(2);
    expect(events.filter((event) => event.type === 'ready')).toHaveLength(1);
    instance.newSession(); expect(instance.getInteractionMode()).toBeNull();
    const successor = sockets.at(-1)!;
    await admitRadioSocket(successor, 2); successor.receive(radioSession()); await flush();
    expect(instance.getInteractionMode()).toEqual(radioReceipt);
    successor.receive({ type: 'session_ended' }); await flush();
    expect(instance.getInteractionMode()).toBeNull();
  });

  test('successors cannot change policy or misuse generation; refusal clears live state', async () => {
    for (const [session, policy] of [
      ['radio-one', { ...radioReceipt, generation: 2 }],
      ['radio-one', { ...radioReceipt, policy_digest: 'cd'.repeat(32) }],
      ['radio-two', radioReceipt],
      ['radio-two', { ...radioReceipt, generation: 3 }],
      ['radio-two', { ...radioReceipt, generation: 2, source: 'loadout_default' }],
      ['radio-two', { ...radioReceipt, generation: 2, policy_digest: 'cd'.repeat(32) }],
    ] as const) {
      saved = null;
      const instance = client(); const socket = sockets.at(-1)!;
      await admitRadioSocket(socket); socket.receive(radioSession()); await flush();
      socket.receive(radioSession(policy, session)); await flush();
      expect(socket.closed).toBe(true); expect(instance.getInteractionMode()).toBeNull();
    }
  });


  test('missing receipt fails closed before ready or session publication', async () => {
    const instance = client();
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    await admitRadioSocket(sockets[0]!);
    sockets[0]!.receive({ type: 'session_started', session_id: 'radio-one', continuity_id: 'continuity', model: null });
    await flush();
    expect(sockets[0]!.closed).toBe(true);
    expect(events.some((event) => event.type === 'ready' || event.type === 'session')).toBe(false);
    expect(instance.sendUtterance('must not send')).toBe(false);
  });
});

describe('durable owner handshake', () => {
  test('an explicit stale protocol option cannot restore the old handshake', async () => {
    const instance = new VoiceGatewayClient({ clientId: 'label', agent: 'agent', ownerStore: store, protocolVersion: PROTOCOL_VERSION - 1 });
    registerHarnessClient(instance); instance.connect(); sockets[0]!.onopen?.();
    sockets[0]!.receive({ ...hello, protocol_version: PROTOCOL_VERSION - 1 }); await flush();
    expect(sockets[0]!.sent).toEqual([]);
    expect(sockets[0]!.closed).toBe(true);
  });

  test('duplicate acceptance while saving cannot start a session', async () => {
    const gate = deferred();
    store.save = async () => { await gate.promise; };
    client(); sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    sockets[0]!.receive(accepted());
    gate.resolve(); await flush();
    expect(sockets[0]!.sent.map((event) => event.type)).toEqual(['hello']);
    expect(sockets[0]!.closed).toBe(true);
  });

  test('capability acceptance received before the client hello cannot be queued into authority', async () => {
    const gate = deferred();
    store.load = async () => { await gate.promise; return null; };
    client(); sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted());
    gate.resolve(); await flush();
    expect(sockets[0]!.sent).toEqual([]);
    expect(sockets[0]!.closed).toBe(true);
    expect(writes).toEqual([]);
  });

  test('session storage acquisition, read, and write exceptions are safe terminal holds', async () => {
    for (const failure of ['acquire', 'read', 'write']) {
      Object.defineProperty(window, 'sessionStorage', { configurable: true, get() {
        if (failure === 'acquire') throw new Error(receipt.resume_token);
        return {
          getItem() { if (failure === 'read') throw new Error(receipt.resume_token); return null; },
          setItem() { throw new Error(receipt.resume_token); },
        };
      } });
      store = core.createSessionOwnerStore('window-a');
      const events: VoiceClientEvent[] = [];
      const instance = client(); instance.onEvent((event) => { events.push(event); });
      const socket = sockets.at(-1)!;
      socket.receive(hello); await flush();
      if (failure === 'write') { socket.receive(accepted()); await flush(); }
      expect(socket.sent.map((event) => event.type)).toEqual(failure === 'write' ? ['hello'] : []);
      expect(socket.closed).toBe(true);
      expect(JSON.stringify(events)).not.toContain(receipt.resume_token);
      instance.dispose();
    }
  });

  test('a hung custom store times out without releasing its write fence', async () => {
    const originalSetTimeout = globalThis.setTimeout;
    let expire!: () => void;
    Object.defineProperty(globalThis, 'setTimeout', { configurable: true, value: (fn: () => void, delay: number) => {
      if (delay === 10000) { expire = fn; return 0; }
      return originalSetTimeout(fn, delay);
    } });
    const gate = deferred();
    let loads = 0;
    store.load = () => { loads += 1; return saved; };
    store.save = async (_gateway, value) => { await gate.promise; saved = { ...value }; };
    try {
      const instance = client(); sockets[0]!.receive(hello); await flush();
      sockets[0]!.receive(accepted()); await flush();
      expire(); await flush();
      expect(sockets[0]!.closed).toBe(true);
      instance.connect(); expect(sockets).toHaveLength(1);
      gate.resolve(); await flush();
      instance.connect(); expect(sockets).toHaveLength(1);
      expect(loads).toBe(1);
      expect(sockets[0]!.sent.map((event) => event.type)).toEqual(['hello']);
    } finally {
      gate.resolve();
      Object.defineProperty(globalThis, 'setTimeout', { configurable: true, value: originalSetTimeout });
    }
  });

  test('invalid endpoint credentials or fragments are refused before transport construction', () => {
    for (const url of [`ws://user:${receipt.resume_token}@localhost/`, `ws://localhost/#${receipt.resume_token}`, 'https://localhost/']) {
      const events: VoiceClientEvent[] = [];
      const instance = new VoiceGatewayClient({ clientId: 'label', agent: 'agent', url, ownerStore: store });
      registerHarnessClient(instance); instance.onEvent((event) => { events.push(event); });
      expect(() => instance.connect()).not.toThrow();
      expect(sockets).toHaveLength(0);
      expect(JSON.stringify(events)).not.toContain(receipt.resume_token);
    }
  });

  test('urgent reset before admission is safe revocation without a credential leak', async () => {
    const events: VoiceClientEvent[] = [];
    client().onEvent((event) => { events.push(event); });
    sockets[0]!.receive({ type: 'audio_reset', reason: receipt.resume_token }); await flush();
    expect(events.map((event) => event.type)).toEqual(['audio_reset']);
    expect(sockets[0]!.sent).toEqual([]);
    expect(JSON.stringify(events)).not.toContain(receipt.resume_token);
  });

  test('a delayed load on a retired socket cannot send a hello', async () => {
    const gate = deferred();
    store.load = async () => { await gate.promise; return receipt; };
    const instance = client(); sockets[0]!.receive(hello); await flush();
    instance.disconnect(); instance.connect(); sockets[1]!.onopen?.();
    gate.resolve(); await flush();
    expect(sockets[0]!.sent).toEqual([]); expect(sockets[1]!.sent).toEqual([]);
  });

  test('pending receipt persistence cannot admit premature ready events', async () => {
    const gate = deferred();
    store.save = async () => { await gate.promise; };
    const events: VoiceClientEvent[] = [];
    client().onEvent((event) => { events.push(event); });
    sockets[0]!.receive(hello); await flush(); sockets[0]!.receive(accepted()); await flush();
    sockets[0]!.receive({ type: 'session_started', session_id: 'early', continuity_id: 'early', model: null, interaction_mode: radioReceipt });
    gate.resolve(); await flush();
    expect(sockets[0]!.sent.map((event) => event.type)).toEqual(['hello']);
    expect(events.some((event) => event.type === 'ready')).toBe(false);
  });

  test('exports a closed generated-contract receipt validator', () => {
    const validate = core.isClientOwnerReceipt;
    expect(typeof validate).toBe('function');
    expect(validate(receipt)).toBe(true);
    for (const value of [null, [], {}, { ...receipt, extra: true }, { ...receipt, lease_generation: 0 },
      { ...receipt, lease_generation: 2 ** 32 }, { ...receipt, lease_generation: 1.5 },
      { ...receipt, owner_id: receipt.owner_id.toUpperCase() },
      { ...receipt, owner_id: receipt.owner_id.replace('-4f04-', '-1f04-') },
      { ...receipt, resume_token: 'not-a-token' }]) expect(validate(value)).toBe(false);
  });

  test('never leaks credentials echoed by errors or storage exceptions', async () => {
    const events: VoiceClientEvent[] = [];
    const traces: unknown[] = [];
    const instance = client();
    instance.onEvent((event) => { events.push(event); });
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    sockets[0]!.receive({ type: 'error', code: 'bad_request', message: receipt.resume_token }); await flush();
    expect(JSON.stringify({ events, traces })).not.toContain(receipt.resume_token);
  });

  test('corrupted session storage never becomes fresh ownership', async () => {
    Object.defineProperty(window, 'sessionStorage', { configurable: true, value: {
      getItem: () => '{bad json', setItem() { throw new Error('must not write'); },
    } });
    store = core.createSessionOwnerStore('window-a');
    client(); sockets[0]!.receive(hello); await flush();
    expect(sockets[0]!.sent).toEqual([]);
    expect(sockets[0]!.closed).toBe(true);
  });

  test.each(['online', 'visibilitychange'])('capacity retry timer owns automatic %s wakeups and ignores stale callbacks', async (wake) => {
    const timers: Array<() => void> = []; const cancelled: number[] = []; const wakeups: Record<string, () => void> = {};
    Object.assign(window, {
      addEventListener: (name: string, fn: () => void) => { wakeups[name] = fn; },
      setTimeout: (fn: () => void) => { timers.push(fn); return timers.length; },
      clearTimeout: (id: number) => { cancelled.push(id); },
    });
    Object.assign(document, { addEventListener: window.addEventListener });
    const instance = client();
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive({ type: 'error', code: 'owner_attachment_capacity', message: 'draining' }); await flush();
    wakeups[wake]!(); expect(sockets).toHaveLength(1); expect(cancelled).not.toContain(1);
    timers[0]!(); sockets[1]!.onopen?.();
    sockets[1]!.receive(hello); await flush();
    sockets[1]!.receive({ type: 'error', code: 'owner_attachment_capacity', message: 'draining' }); await flush();
    timers[0]!(); expect(sockets).toHaveLength(2);
    instance.connect(); expect(sockets).toHaveLength(3); expect(cancelled).toContain(2);
    instance.disconnect(); timers[1]!(); expect(sockets).toHaveLength(3);
    wakeups[wake]!(); expect(sockets).toHaveLength(4);
    instance.dispose(); timers[1]!(); wakeups[wake]!(); expect(sockets).toHaveLength(4);
  });

  test.each(['current', 'stale', 'invalid'])('capacity retry delays reset only after durable current acceptance: %s', async (outcome) => {
    const timers: Array<{ fire: () => void; delay: number }> = [];
    Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fire: () => void, delay: number) => { timers.push({ fire, delay }); return timers.length; } });
    const instance = client();
    for (const delay of [1000, 2000, 4000, 8000, 15000, 15000]) {
      const socket = sockets.at(-1)!;
      socket.receive(hello); await flush();
      socket.receive({ type: 'error', code: retryCodes[timers.length % 2], message: 'draining' }); await flush();
      expect(timers.at(-1)!.delay).toBe(delay);
      timers.at(-1)!.fire(); sockets.at(-1)!.onopen?.();
    }
    const socket = sockets.at(-1)!;
    socket.receive(hello); await flush();
    if (outcome === 'invalid') {
      socket.receive({ ...accepted(), binary_audio: false }); await flush();
      expect(timers.at(-1)!.delay).toBe(15000); expect(writes).toEqual([]);
      return;
    }
    const gate = deferred(); const save = store.save;
    store.save = async (gateway, value) => { await gate.promise; await save(gateway, value); };
    socket.receive(accepted()); await flush();
    expect(socket.sent.map((event) => event.type)).toEqual(['hello']);
    if (outcome === 'stale') {
      instance.disconnect(); instance.connect(); sockets.at(-1)!.onopen?.();
      sockets.at(-1)!.receive(hello); await flush();
    }
    gate.resolve(); await flush();
    expect(writes).toHaveLength(1);
    try {
      // backoff resets only after a durable current bind survives 30 s.
      setSystemTime(new Date(Date.now() + 30_000));
      sockets.at(-1)!.receive({ type: 'error', code: 'owner_attachment_capacity', message: 'draining' }); await flush();
      expect(timers.at(-1)!.delay).toBe(outcome === 'current' ? 1000 : 15000);
    } finally {
      setSystemTime();
    }
  });

  test.each(retryCodes)('%s retains credentials and retries resume through the bounded reconnect timer', async (code) => {
    const timers: Array<() => void> = [];
    Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
    saved = { ...receipt };
    const events: VoiceClientEvent[] = [];
    client().onEvent((event) => { events.push(event); });
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive({ type: 'error', code, message: receipt.resume_token }); await flush();
    expect(sockets[0]!.closed).toBe(true);
    expect(timers).toHaveLength(1);
    timers[0]!(); sockets[1]!.onopen?.();
    sockets[1]!.receive(hello); await flush();
    expect(sockets[1]!.sent[0]).toMatchObject({ owner: { mode: 'resume', owner_id: receipt.owner_id } });
    expect(saved).toEqual(receipt); expect(writes).toEqual([]);
    sockets[1]!.receive(accepted({ ...receipt, lease_generation: 2 })); await flush();
    expect(sockets[1]!.sent.at(-1)).toMatchObject({ type: 'start_session', model: 'startup-model' });
    expect(events).toContainEqual({ type: 'error', message: `${code}: retrying existing ownership` });
    expect(JSON.stringify(events)).not.toContain(receipt.resume_token);
  });

  describe('refused resume falls back to fresh ownership once', () => {
    const fresh = { owner_id: 'aa8b1621-112e-4f04-ab43-ec9d56344102', resume_token: '02'.repeat(32), lease_generation: 1 };
    const withClear = () => {
      const cleared: string[] = [];
      Object.assign(store, { clear: (gateway: string) => { cleared.push(gateway); saved = null; } });
      return cleared;
    };
    test.each(['owner_refused', 'owner_expired'])('%s on resume clears the receipt and admits fresh', async (code) => {
      const timers: Array<() => void> = [];
      Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
      const cleared = withClear();
      saved = { ...receipt };
      const events: VoiceClientEvent[] = [];
      client().onEvent((event) => { events.push(event); });
      sockets[0]!.receive(hello); await flush();
      expect(sockets[0]!.sent[0]).toMatchObject({ owner: { mode: 'resume' } });
      sockets[0]!.receive({ type: 'error', code, message: 'client owner admission refused' }); await flush();
      expect(cleared).toEqual(['ws://127.0.0.1:8780/']);
      expect(saved).toBeNull();
      expect(sockets[0]!.closed).toBe(true);
      expect(timers).toHaveLength(1);
      expect(events).toContainEqual({ type: 'error', message: `owner_resume_refused_fresh_fallback: ${code}; admitting fresh ownership` });
      timers[0]!(); sockets[1]!.onopen?.();
      sockets[1]!.receive(hello); await flush();
      expect(sockets[1]!.sent[0]).toMatchObject({ type: 'hello', owner: { mode: 'fresh' } });
      sockets[1]!.receive(accepted(fresh)); await flush();
      expect(saved).toEqual(fresh);
      expect(sockets[1]!.sent.at(-1)).toMatchObject({ type: 'start_session' });
    });
    test('a refused FRESH hello still holds (no second fallback)', async () => {
      const timers: Array<() => void> = [];
      Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
      const cleared = withClear();
      client();
      sockets[0]!.receive(hello); await flush();
      expect(sockets[0]!.sent[0]).toMatchObject({ owner: { mode: 'fresh' } });
      sockets[0]!.receive({ type: 'error', code: 'owner_refused', message: 'x' }); await flush();
      expect(cleared).toEqual([]);
      expect(sockets[0]!.closed).toBe(true);
      expect(timers).toHaveLength(0);
      expect(sockets).toHaveLength(1);
    });
    test('a fresh hello refused after the fallback holds', async () => {
      const timers: Array<() => void> = [];
      Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
      withClear(); saved = { ...receipt };
      client();
      sockets[0]!.receive(hello); await flush();
      sockets[0]!.receive({ type: 'error', code: 'owner_refused', message: 'x' }); await flush();
      timers[0]!(); sockets[1]!.onopen?.();
      sockets[1]!.receive(hello); await flush();
      sockets[1]!.receive({ type: 'error', code: 'owner_refused', message: 'x' }); await flush();
      expect(timers).toHaveLength(1);
      expect(sockets).toHaveLength(2);
    });
    test('a store without clear, or whose clear fails, holds and keeps the receipt', async () => {
      for (const mode of ['absent', 'throws']) {
        saved = { ...receipt };
        if (mode === 'throws') Object.assign(store, { clear: () => { throw new Error(receipt.resume_token); } });
        else delete (/* SAFETY: test double supplies fields exercised by this case */ store as { clear?: unknown }).clear;
        const timers: Array<() => void> = [];
        Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
        const events: VoiceClientEvent[] = [];
        const instance = client(); instance.onEvent((event) => { events.push(event); });
        const socket = sockets.at(-1)!;
        socket.receive(hello); await flush();
        socket.receive({ type: 'error', code: 'owner_expired', message: 'x' }); await flush();
        expect(saved).toEqual(receipt);
        expect(socket.closed).toBe(true);
        expect(timers).toHaveLength(0);
        expect(JSON.stringify(events)).not.toContain(receipt.resume_token);
        instance.dispose();
      }
    });
    test('the web-storage store clears only its own key', () => {
      const items = new Map<string, string>();
      const web = core.createWebStorageOwnerStore(() => ({
        getItem: (k: string) => items.get(k) ?? null, setItem: (k: string, v: string) => { items.set(k, v); },
        removeItem: (k: string) => { items.delete(k); },
      }), 'scope');
      web.save('ws://a/', receipt); web.save('ws://b/', receipt);
      web.clear!('ws://a/');
      expect(web.load('ws://a/')).toBeNull();
      expect(web.load('ws://b/')).toEqual(receipt);
    });
  });

  test.each(retryCodes.flatMap((code) => [null, 'alternate'].map((voice) => [code, voice] as const)))('%s preserves pending profile selection with voice %s', async (code, voice) => {
    const timers: Array<() => void> = [];
    Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
    const instance = client();
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    sockets[0]!.receive({
      type: 'voice_profiles_available', personas: [], current_persona: 'original',
      current_voice: 'default', current_voice_label: 'Default', voice_source: 'persona',
      voice_selection_locked: false,
    }); await flush();
    sockets[0]!.receive(radioSession()); await flush();
    sockets[0]!.receive({ type: 'model_changed', model: 'current-model' }); await flush();
    expect(instance.switchModel('unacknowledged-model')).toBe(true);
    expect(voice === null ? instance.switchPersona('replacement')
      : instance.switchPersonaVoice('replacement', voice)).toBe(true);
    const pending = sockets[1]!;
    pending.onopen?.(); pending.receive(hello); await flush();
    pending.receive({ type: 'error', code, message: 'predecessor draining' }); await flush();
    expect(pending.closed).toBe(true);
    expect(pending.sent.map((event) => event.type)).toEqual(['hello']);
    expect(timers).toHaveLength(1);
    timers[0]!();
    const retry = sockets[2]!;
    retry.onopen?.(); retry.receive(hello); await flush();
    expect(retry.sent[0]).toMatchObject({ owner: { mode: 'resume', owner_id: receipt.owner_id } });
    retry.receive(accepted({ ...receipt, lease_generation: 2 })); await flush();
    expect(retry.sent.at(-1)).toMatchObject({ type: 'start_session', persona: 'replacement', voice, model: 'current-model' });
    expect(retry.sent.map((event) => event.type)).toEqual(['hello', 'start_session']);

    // Actual profile refusal still restores the last confirmed selection.
    retry.receive({ type: 'error', code: 'tts_adapter_failed', message: 'invalid profile' }); await flush();
    const recovery = sockets[3]!;
    recovery.onopen?.(); recovery.receive(hello); await flush();
    recovery.receive(accepted({ ...receipt, lease_generation: 3 })); await flush();
    expect(recovery.sent.at(-1)).toMatchObject({ type: 'start_session', persona: 'original', voice: 'default' });
  });

  test.each(retryCodes.flatMap((code) => [null, 'alternate'].map((voice) => [code, voice] as const)))('typed pending profile survives %s until confirmation with voice %s', async (code, voice) => {
    const timers: Array<() => void> = [];
    Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
    const events: VoiceClientEvent[] = [];
    const instance = client();
    instance.onEvent((event) => { events.push(event); });
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    expect(voice === null ? instance.switchPersona('replacement')
      : instance.switchPersonaVoice('replacement', voice)).toBe(true);
    const requested = { type: 'pending_profile_selection', selection: { persona: 'replacement', voice } } satisfies VoiceClientEvent;
    expect(events).toEqual([requested]);
    const pending = sockets[1]!;
    pending.onopen?.(); pending.receive(hello); await flush();
    pending.receive({ type: 'audio_reset', reason: 'interrupted' }); await flush();
    pending.receive({ type: 'error', code, message: 'draining' }); await flush();
    // the retirement's backoff says its attempt before the disconnect.
    expect(events).toEqual([requested, { type: 'audio_reset', reason: 'interrupted' },
      { type: 'reconnecting', attempt: 1, delayMs: expect.any(Number) },
      { type: 'disconnected' }, { type: 'error', message: `${code}: retrying existing ownership` }]);
    // Browser callbacks from the retired busy socket must not clear the projection.
    pending.onclose?.();
    timers[0]!();
    const retry = sockets[2]!;
    retry.onopen?.(); retry.receive(hello); await flush();
    retry.receive(accepted({ ...receipt, lease_generation: 2 })); await flush();
    expect(retry.sent.at(-1)).toMatchObject({ type: 'start_session', persona: 'replacement', voice });
    const beforeConfirmation = events.length;
    retry.receive({ type: 'voice_profiles_available', personas: [], current_persona: 'replacement',
      current_voice: voice ?? 'resolved-default', current_voice_label: 'Selected', voice_source: 'persona',
      voice_selection_locked: false }); await flush();
    expect(events.slice(beforeConfirmation).map((event) => event.type)).toEqual([
      'pending_profile_selection', 'voice_profiles_available',
    ]);
    expect(events[beforeConfirmation]).toEqual({ type: 'pending_profile_selection', selection: null });
    expect(events.at(-1)).toMatchObject({ currentPersona: 'replacement', currentVoice: voice ?? 'resolved-default' });
    // Previously delivered request snapshots must not mutate on settlement.
    expect(events[0]).toEqual(requested);
  });

  test.each(['tts_adapter_failed', 'owner_invalid'])('typed pending profile clears after busy then real rejection %s', async (code) => {
    const timers: Array<() => void> = [];
    Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
    const instance = client();
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    sockets[0]!.receive({ type: 'voice_profiles_available', personas: [], current_persona: 'original',
      current_voice: 'default', current_voice_label: 'Default', voice_source: 'persona', voice_selection_locked: false }); await flush();
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    expect(instance.switchPersonaVoice('replacement', 'alternate')).toBe(true);
    const pending = sockets[1]!;
    pending.onopen?.(); pending.receive(hello); await flush();
    pending.receive({ type: 'error', code: 'owner_busy', message: 'draining' }); await flush();
    expect(events.map((event) => event.type)).toEqual(['pending_profile_selection', 'reconnecting', 'disconnected', 'error']);
    timers[0]!();
    const retry = sockets[2]!;
    retry.onopen?.(); retry.receive(hello); await flush();
    retry.receive(accepted({ ...receipt, lease_generation: 2 })); await flush();
    expect(retry.sent.at(-1)).toMatchObject({ persona: 'replacement', voice: 'alternate' });
    const beforeRejection = events.length;
    retry.receive({ type: 'error', code, message: 'refused' }); await flush();
    expect(events[beforeRejection]).toEqual({ type: 'pending_profile_selection', selection: null });
    expect(events.slice(beforeRejection).map((event) => event.type)).toEqual(code === 'owner_invalid'
      ? ['pending_profile_selection', 'disconnected', 'error'] : ['pending_profile_selection', 'error']);
    if (code === 'owner_invalid') {
      expect(retry.closed).toBe(true);
      instance.connect();
      expect(sockets).toHaveLength(3);
      expect(timers).toHaveLength(1);
    } else {
      const recovery = sockets[3]!;
      recovery.onopen?.(); recovery.receive(hello); await flush();
      recovery.receive(accepted({ ...receipt, lease_generation: 3 })); await flush();
      expect(recovery.sent.at(-1)).toMatchObject({ persona: 'original', voice: 'default' });
    }
  });

  test('rejects token substitution and unknown or missing receipt fields', async () => {
    for (const owner of [undefined, { ...receipt, extra: true }, { ...receipt, resume_token: '02'.repeat(32), lease_generation: 2 }]) {
      saved = { ...receipt };
      const instance = client(); const socket = sockets.at(-1)!;
      socket.receive(hello); await flush();
      const event = accepted(owner); if (owner === undefined) delete (/* SAFETY: test double supplies fields exercised by this case */ event as { owner?: unknown }).owner;
      socket.receive(event); await flush();
      expect(socket.closed).toBe(true);
      expect(socket.sent.map((event) => event.type)).toEqual(['hello']);
      expect(writes).toEqual([]);
      instance.dispose();
    }
  });

  test('rejects an old protocol and duplicate hello', async () => {
    client(); sockets[0]!.receive({ ...hello, protocol_version: PROTOCOL_VERSION - 1 }); await flush();
    expect(sockets[0]!.sent).toEqual([]); expect(sockets[0]!.closed).toBe(true);
    client(); sockets[1]!.receive(hello); await flush();
    sockets[1]!.receive(hello); await flush();
    expect(sockets[1]!.sent).toHaveLength(1); expect(sockets[1]!.closed).toBe(true);
  });

  test('gates all public work before admission', () => {
    const instance = client();
    expect(instance.sendUtterance('work')).toBe(false);
    expect(instance.speakText('work')).toBe(false);
    expect(instance.sendAudioPcm16(new ArrayBuffer(2))).toBe(false);
    expect(instance.sendVadHint(true)).toBe(false);
    expect(instance.switchModel('model')).toBe(false);
    expect(instance.switchPersona('persona')).toBe(false);
    expect(instance.switchPersonaVoice('persona', 'voice')).toBe(false);
    expect(instance.reportAudioPlaybackObserved({ turnId: 't', playbackId: 'p' }, true)).toBe(false);
    expect(instance.finishAudioPlayback('t', 'p')).toBe(false);
    instance.interrupt();
    expect(sockets).toHaveLength(1);
    expect(sockets[0]!.sent).toEqual([]);
  });

  test('pre-admission session events cannot publish ready or control traffic', async () => {
    const events: VoiceClientEvent[] = [];
    client().onEvent((event) => { events.push(event); });
    sockets[0]!.receive({ type: 'session_started', session_id: 'unauthorized', continuity_id: 'c', model: null, interaction_mode: radioReceipt });
    sockets[0]!.receive({ type: 'frontend_tool_call', name: 'tool' });
    await flush();
    expect(events.some((event) => event.type === 'ready' || event.type === 'session')).toBe(false);
    expect(sockets[0]!.sent).toEqual([]);
    expect(sockets[0]!.closed).toBe(true);
  });

  test('the session store separates same-label instances and canonical endpoint routes', async () => {
    const makeStore = core.createSessionOwnerStore;
    expect(typeof makeStore).toBe('function');
    const entries = new Map<string, string>();
    Object.defineProperty(window, 'sessionStorage', { configurable: true, value: {
      getItem: (key: string) => entries.get(key) ?? null,
      setItem: (key: string, value: string) => { entries.set(key, value); },
    } });
    store = makeStore('window-a');
    const first = client('ws://LOCALHOST:80/voice?route=a');
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    first.dispose();
    store = makeStore('window-a');
    client('ws://localhost/voice?route=a');
    sockets[1]!.receive(hello); await flush();
    expect(sockets[1]!.sent[0]).toMatchObject({ owner: { mode: 'resume', owner_id: receipt.owner_id } });
    store = makeStore('window-b');
    client('ws://localhost/voice?route=a');
    sockets[2]!.receive(hello); await flush();
    expect(sockets[2]!.sent[0]).toMatchObject({ owner: { mode: 'fresh' } });
    store = makeStore('window-a');
    client('ws://localhost/voice?route=b');
    sockets[3]!.receive(hello); await flush();
    expect(sockets[3]!.sent[0]).toMatchObject({ owner: { mode: 'fresh' } });
  });

  test('the default store fails closed when sessionStorage is unavailable', async () => {
    const instance = new VoiceGatewayClient({ clientId: 'label', agent: 'agent' });
    registerHarnessClient(instance); instance.connect(); sockets[0]!.onopen?.();
    sockets[0]!.receive(hello); await flush();
    expect(sockets[0]!.sent).toEqual([]);
    expect(sockets[0]!.closed).toBe(true);
    instance.connect();
    expect(sockets).toHaveLength(1);
  });

  test('a successor load waits for the old save and resumes its durable generation', async () => {
    const gate = deferred();
    store.save = async (_gateway, value) => { await gate.promise; saved = { ...value }; };
    const instance = client();
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    instance.disconnect(); instance.connect(); sockets[1]!.onopen?.();
    sockets[1]!.receive(hello); await flush();
    expect(sockets[1]!.sent).toEqual([]);
    gate.resolve(); await flush();
    expect(sockets[1]!.sent[0]).toMatchObject({ owner: { mode: 'resume', resume_token: receipt.resume_token } });
    sockets[1]!.receive(accepted({ ...receipt, lease_generation: 2 })); await flush();
    expect(saved?.lease_generation).toBe(2);
    expect(sockets[0]!.sent.map((event) => event.type)).toEqual(['hello']);
    expect(sockets[1]!.sent.map((event) => event.type)).toEqual(['hello', 'start_session']);
  });

  test('a failed stale save holds the successor instead of loading fresh', async () => {
    const gate = deferred();
    store.save = async () => { await gate.promise; throw new Error(receipt.resume_token); };
    const instance = client();
    sockets[0]!.receive(hello); await flush();
    sockets[0]!.receive(accepted()); await flush();
    instance.disconnect(); instance.connect(); sockets[1]!.onopen?.();
    sockets[1]!.receive(hello); await flush();
    gate.resolve(); await flush();
    expect(sockets[1]!.sent).toEqual([]);
    expect(sockets[1]!.closed).toBe(true);
    instance.connect(); expect(sockets).toHaveLength(2);
  });

  test('declares fresh ownership independently of the client label', async () => {
    client();
    sockets[0].receive(hello);
    await flush();
    expect(sockets[0].sent).toHaveLength(1);
    expect(sockets[0].sent[0]).toMatchObject({ type: 'hello', client: 'same-label', owner: { mode: 'fresh' } });
  });

  test('persists the accepted receipt before permitting start_session or microphone input', async () => {
    const gate = deferred();
    store.save = async (gateway, value) => { await gate.promise; writes.push({ gateway, receipt: value }); };
    const instance = client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted());
    await flush();
    expect(sockets[0].sent.map((event) => event.type)).toEqual(['hello']);
    expect(instance.sendAudioPcm16(new ArrayBuffer(2))).toBe(false);
    expect(instance.sendUtterance('not admitted')).toBe(false);
    gate.resolve();
    await flush();
    expect(writes).toEqual([{ gateway: 'ws://127.0.0.1:8780/', receipt }]);
    expect(sockets[0].sent.map((event) => event.type)).toEqual(['hello', 'start_session']);
  });

  test('resumes a persisted owner after the client object is recreated', async () => {
    const first = client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted());
    await flush();
    first.dispose();
    client();
    sockets[1].receive(hello);
    await flush();
    expect(sockets[1].sent[0]).toMatchObject({ owner: {
      mode: 'resume', owner_id: receipt.owner_id, resume_token: receipt.resume_token,
    } });
    sockets[1].receive(accepted({ ...receipt, lease_generation: 2 }));
    await flush();
    expect(sockets[1].sent.map((event) => event.type)).toEqual(['hello', 'start_session']);
  });

  test('does not silently mint a fresh owner when durable load fails', async () => {
    store.load = () => { throw new Error('storage unavailable'); };
    client();
    sockets[0].receive(hello);
    await flush();
    expect(sockets[0].sent).toEqual([]);
    expect(sockets[0].closed).toBe(true);
  });

  test('does not publish a session when durable save fails', async () => {
    store.save = async () => { throw new Error('quota exceeded'); };
    client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted());
    await flush();
    expect(sockets[0].sent.map((event) => event.type)).toEqual(['hello']);
    expect(sockets[0].closed).toBe(true);
  });

  test('rejects an incomplete owner receipt before saving or starting', async () => {
    client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted({ owner_id: receipt.owner_id }));
    await flush();
    expect(writes).toEqual([]);
    expect(sockets[0].sent.map((event) => event.type)).toEqual(['hello']);
    expect(sockets[0].closed).toBe(true);
  });

  test('rejects an owner substitution on resume', async () => {
    saved = { ...receipt };
    client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted({ ...receipt, owner_id: 'a98b1621-112e-4f04-ab43-ec9d56344101', lease_generation: 2 }));
    await flush();
    expect(writes).toEqual([]);
    expect(sockets[0].sent.map((event) => event.type)).toEqual(['hello']);
    expect(sockets[0].closed).toBe(true);
  });

  test('rejects a replayed lease generation on resume', async () => {
    saved = { ...receipt };
    client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted(receipt));
    await flush();
    expect(writes).toEqual([]);
    expect(sockets[0].sent.map((event) => event.type)).toEqual(['hello']);
    expect(sockets[0].closed).toBe(true);
  });

  test.each(['owner_resume_rejected', 'owner_invalid', 'owner_refused', 'owner_unknown', 'owner_capacity',
    'owner_expired', 'owner_generation_exhausted', 'owner_store_unavailable', 'owner_busy_extra',
    'owner_attachment_capacity_extra'])('%s never turns a rejected resume into a fresh hello', async (code) => {
    const timers: Array<() => void> = [];
    Object.defineProperty(window, 'setTimeout', { configurable: true, value: (fn: () => void) => { timers.push(fn); return timers.length; } });
    saved = { ...receipt };
    const instance = client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive({ type: 'error', code, message: 'resume refused' });
    await flush();
    expect(sockets[0].closed).toBe(true);
    expect(sockets[0].sent).toHaveLength(1);
    expect(sockets[0].sent[0]).toMatchObject({ owner: { mode: 'resume' } });
    expect(saved).toEqual(receipt);
    instance.connect(); expect(sockets).toHaveLength(1); expect(timers).toEqual([]);
  });

  test('a completed stale save cannot start a successor connection', async () => {
    const gate = deferred();
    store.save = async () => { await gate.promise; };
    const instance = client();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted());
    await flush();
    instance.disconnect();
    instance.connect();
    sockets[1].onopen?.();
    gate.resolve();
    await flush();
    expect(sockets[0].sent.map((event) => event.type)).toEqual(['hello']);
    expect(sockets[1].sent).toEqual([]);
  });

  test.each(retryCodes)('never exposes the resume token in user events or trace callbacks for %s', async (code) => {
    const events: VoiceClientEvent[] = [];
    const traces: unknown[] = [];
    const options = { clientId: 'same-label', agent: 'operator', ownerStore: store,
      onTrace: (...args: unknown[]) => { traces.push(args); } };
    const instance = new VoiceGatewayClient(options);
    registerHarnessClient(instance);
    instance.onEvent((event) => { events.push(event); });
    instance.connect();
    sockets[0].onopen?.();
    sockets[0].receive(hello);
    await flush();
    sockets[0].receive(accepted());
    await flush();
    expect(JSON.stringify({ events, traces })).not.toContain(receipt.resume_token);
    expect(writes).toHaveLength(1);
    sockets[0].receive({ type: 'error', code, message: receipt.resume_token }); await flush();
    expect(JSON.stringify({ events, traces })).not.toContain(receipt.resume_token);
  });
});

describe('two-client session admission isolation', () => {
  async function admittedPair() {
    const peers: Array<{
      instance: VoiceGatewayClient;
      socket: HarnessSocket;
      events: VoiceClientEvent[];
      ownerStore: ReturnType<typeof independentStore>;
      owner: Receipt;
      policy: InteractionModeReceipt;
    }> = [];
    for (const [id, owner] of [
      ['A', receipt],
      ['B', { owner_id: 'c47e8a90-23b1-4d6c-9f01-88aa11bb22cc', resume_token: 'ab'.repeat(32), lease_generation: 1 }],
    ] as const) {
      const ownerStore = independentStore();
      const events: VoiceClientEvent[] = [];
      const instance = new VoiceGatewayClient({
        clientId: 'same-composition', agent: 'operator', url: 'ws://127.0.0.1:8780/', ownerStore,
        // Requested policy is per client even when both resolve to radio.
        ...(id === 'A' ? { interactionMode: 'radio' as const } : {}),
      });
      const policy = id === 'A'
        ? { ...radioReceipt, requested: 'radio' as const, source: 'requested' as const }
        : radioReceipt;
      registerHarnessClient(instance);
      instance.onEvent((event) => { events.push(event); });
      instance.connect();
      const socket = sockets.at(-1)!;
      socket.onopen?.();
      await admitRadioSocket(socket, 1, owner);
      socket.receive({ ...radioSession(policy, `session-${id}`), continuity_id: `continuity-${id}`, model: 'initial-model' });
      await flush();
      expect(instance.getInteractionMode()).toEqual(policy);
      expect(socket.closed).toBe(false);
      events.length = 0;
      peers.push({ instance, socket, events, ownerStore, owner, policy });
    }
    return { a: peers[0]!, b: peers[1]! };
  }

  function independentStore(initial: Receipt | null = null) {
    let saved: Receipt | null = initial ? { ...initial } : null;
    return {
      load: () => saved,
      save: (_gateway: string, value: Receipt) => { saved = { ...value }; },
      peek: () => saved,
    };
  }

  test('same Gateway rebind keeps peer binary metadata and policy untouched', async () => {
    const { a, b } = await admittedPair();
    const peerPolicy = b.instance.getInteractionMode();
    const peerOwner = b.ownerStore.peek();
    const peerSent = [...b.socket.sent];
    const pcm = new Uint8Array([1, 0, 255, 127]);
    b.socket.receive({ type: 'audio_chunk', turn_id: 'B-turn', index: '7', byte_len: pcm.byteLength, sample_rate_hz: 24000, channels: 1 });
    await flush();

    expect(a.instance.switchModel('next-model')).toBe(true);
    expect(a.socket.sent.at(-1)).toEqual({ type: 'switch_model', model: 'next-model' });
    expect(b.socket.sent).toEqual(peerSent);
    // Actual Gateway order: new continuity on the same session, then model ack.
    a.socket.receive({ ...radioSession(a.policy, 'session-A'), continuity_id: 'continuity-A-next', model: 'next-model' });
    a.socket.receive({ type: 'model_changed', model: 'next-model' });
    await flush();
    expect(a.events.filter((event) => event.type === 'session')).toHaveLength(2);
    for (const event of a.events.filter((event) => event.type === 'session')) {
      expect(event).toMatchObject({ sessionId: 'session-A', continuityId: 'continuity-A-next', model: 'next-model', interactionMode: a.policy });
    }
    expect(a.events.some((event) => event.type === 'ready' || event.type === 'error')).toBe(false);
    expect(b.events).toEqual([]);

    b.socket.onmessage?.(/* SAFETY: test fixture narrows runtime value to asserted type */ { data: pcm.buffer } as MessageEvent);
    await flush();
    const audio = b.events.filter((event) => event.type === 'audio_pcm');
    expect(audio).toHaveLength(1);
    expect(audio[0]).toMatchObject({ turnId: 'B-turn', playbackId: '7', sample_rate: 24000 });
    expect(new Uint8Array(Buffer.from(audio[0]!.chunk, 'base64'))).toEqual(pcm);
    expect(a.events.some((event) => event.type === 'audio_pcm')).toBe(false);
    expect(b.instance.getInteractionMode()).toBe(peerPolicy);
    expect(b.ownerStore.peek()).toBe(peerOwner);
    expect(b.socket.closed).toBe(false);
    expect(b.instance.sendUtterance('B after A rebind')).toBe(true);
    expect(b.socket.sent.slice(peerSent.length)).toEqual([{ type: 'text_utterance', text: 'B after A rebind' }]);
  });

  test.each(['owner substitution', 'mode generation'] as const)('same Gateway rejected reconnect contains %s to A', async (fault) => {
    const { a, b } = await admittedPair();
    const peerPolicy = b.instance.getInteractionMode();
    const peerOwner = b.ownerStore.peek();
    const peerSent = [...b.socket.sent];
    a.instance.disconnect();
    a.instance.connect();
    const successor = sockets.at(-1)!;
    successor.onopen?.();
    successor.receive(hello);
    await flush();
    expect(successor.sent[0]).toMatchObject({ owner: { mode: 'resume', owner_id: a.owner.owner_id } });
    successor.receive(accepted({ ...(fault === 'owner substitution' ? b.owner : a.owner), lease_generation: 2 }));
    await flush();
    if (fault === 'mode generation') {
      successor.receive(radioSession({ ...a.policy, generation: 2 }, 'A-rejected'));
      await flush();
    }
    expect(successor.closed).toBe(true);
    expect(a.instance.getInteractionMode()).toBeNull();
    expect(a.instance.sendUtterance('A refused')).toBe(false);
    expect(a.events.some((event) => event.type === 'session' || event.type === 'ready')).toBe(false);
    expect(a.events.some((event) => event.type === 'error')).toBe(true);
    expect(a.ownerStore.peek()?.owner_id).toBe(a.owner.owner_id);
    expect(b.events).toEqual([]);
    expect(b.instance.getInteractionMode()).toBe(peerPolicy);
    expect(b.ownerStore.peek()).toBe(peerOwner);
    expect(b.socket.closed).toBe(false);
    expect(b.instance.sendUtterance('B after A refusal')).toBe(true);
    expect(b.socket.sent.slice(peerSent.length)).toEqual([{ type: 'text_utterance', text: 'B after A refusal' }]);
    expect(successor.sent.some((event) => event.type === 'text_utterance')).toBe(false);
  });

  test('same Gateway URL and composition keep distinct owner receipts, generations, and sockets', async () => {
    const gatewayUrl = 'ws://127.0.0.1:8780/';
    const receiptA: Receipt = {
      owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101',
      resume_token: '01'.repeat(32),
      lease_generation: 1,
    };
    const receiptB: Receipt = {
      owner_id: 'c47e8a90-23b1-4d6c-9f01-88aa11bb22cc',
      resume_token: 'ab'.repeat(32),
      lease_generation: 1,
    };
    const storeA = independentStore();
    const storeB = independentStore();
    const eventsA: VoiceClientEvent[] = [];
    const eventsB: VoiceClientEvent[] = [];
    const clientA = new VoiceGatewayClient({
      clientId: 'same-composition', agent: 'operator', url: gatewayUrl, ownerStore: storeA,
    });
    const clientB = new VoiceGatewayClient({
      clientId: 'same-composition', agent: 'operator', url: gatewayUrl, ownerStore: storeB,
    });
    registerHarnessClient(clientA);
    registerHarnessClient(clientB);
    clientA.onEvent((event) => { eventsA.push(event); });
    clientB.onEvent((event) => { eventsB.push(event); });
    clientA.connect();
    const socketA = sockets.at(-1)!;
    socketA.onopen?.();
    clientB.connect();
    const socketB = sockets.at(-1)!;
    socketB.onopen?.();
    expect(socketA).not.toBe(socketB);
    expect(socketA.url).toBe(gatewayUrl);
    expect(socketB.url).toBe(gatewayUrl);
    expect(socketA.url).toBe(socketB.url);

    await admitRadioSocket(socketA, 1, receiptA);
    socketA.receive(radioSession({ ...radioReceipt, generation: 1 }, 'session-A'));
    await flush();
    await admitRadioSocket(socketB, 1, receiptB);
    socketB.receive(radioSession({ ...radioReceipt, generation: 1 }, 'session-B'));
    await flush();

    expect(storeA.peek()).toEqual(receiptA);
    expect(storeB.peek()).toEqual(receiptB);

    eventsA.length = 0;
    eventsB.length = 0;
    socketB.receive({ type: 'phase', phase: 'listening' });
    socketB.receive({ type: 'model_changed', model: 'peer-B-model' });
    socketA.receive({ type: 'phase', phase: 'speaking' });
    socketA.receive({ type: 'model_changed', model: 'peer-A-model' });
    socketA.receive({ type: 'error', code: 'fixture_failure', message: 'A pending recovery' });
    socketA.receive({ type: 'phase', phase: 'interrupted' });
    await flush();

    expect(eventsB.filter((event) => event.type === 'phase')).toEqual([{ type: 'phase', phase: 'listening' }]);
    expect(eventsB.filter((event) => event.type === 'model_changed')).toEqual([{ type: 'model_changed', model: 'peer-B-model' }]);
    expect(eventsB.some((event) => event.type === 'error')).toBe(false);
    expect(eventsB.some((event) => event.type === 'disconnected')).toBe(false);
    expect(clientB.getInteractionMode()).toEqual(radioReceipt);
    expect(eventsA.filter((event) => event.type === 'phase')).toEqual([
      { type: 'phase', phase: 'speaking' },
      { type: 'phase', phase: 'interrupted' },
    ]);

    const snapshotB = [...eventsB];
    const modeB = clientB.getInteractionMode();
    const receiptBBeforeReconnect = storeB.peek();
    const sentBBeforeReconnect = socketB.sent.length;
    clientA.disconnect();
    clientA.connect();
    const successorA = sockets.at(-1)!;
    successorA.onopen?.();
    successorA.receive(hello);
    await flush();
    const helloA = successorA.sent.find((event) => event.type === 'hello');
    expect(helloA?.owner).toEqual({
      mode: 'resume',
      owner_id: receiptA.owner_id,
      resume_token: receiptA.resume_token,
    });
    successorA.receive(accepted({ ...receiptA, lease_generation: 2 }));
    await flush();
    // Owner lease advances on reconnect; session policy starts at generation 1
    // on the new transport. Do not mistake a rejected A for successful isolation.
    successorA.receive(radioSession(radioReceipt, 'session-A-successor'));
    successorA.receive({ type: 'phase', phase: 'idle' });
    await flush();

    expect(storeA.peek()?.lease_generation).toBe(2);
    expect(successorA.closed).toBe(false);
    expect(clientA.getInteractionMode()).toEqual(radioReceipt);
    expect(eventsA.filter((event) => event.type === 'session').at(-1)).toMatchObject({
      sessionId: 'session-A-successor', interactionMode: radioReceipt,
    });
    expect(clientA.sendUtterance('A resumed')).toBe(true);
    expect(successorA.sent.at(-1)).toEqual({ type: 'text_utterance', text: 'A resumed' });
    expect(storeB.peek()).toEqual(receiptBBeforeReconnect);
    expect(clientB.getInteractionMode()).toBe(modeB);
    expect(eventsB).toEqual(snapshotB);
    expect(clientB.sendUtterance('B remains authorized')).toBe(true);
    expect(socketB.closed).toBe(false);
    expect(successorA.sent.some((event) => event.type === 'text_utterance' && event.text === 'B remains authorized')).toBe(false);
    expect(socketB.sent.slice(sentBBeforeReconnect)).toEqual([
      { type: 'text_utterance', text: 'B remains authorized' },
    ]);
    expect(JSON.stringify(eventsB)).not.toContain('peer-A-model');
    expect(JSON.stringify(eventsB)).not.toContain('session-A');
  });
});

// browser dictation whose socket dropped while it was being
// transcribed is queued (bounded: BROWSER_DICTATION_QUEUE) and sent, as one
// flagged typed turn, once the reconnected session is bound.
describe('browser dictation offline queue', () => {
  test('queued while the gateway is away, flushed once on the next session', async () => {
    const instance = client();
    await admitRadioSocket(sockets[0]!); sockets[0]!.receive(radioSession()); await flush();
    expect(instance.sendBrowserDictation('first words')).toBe('sent');
    const dictated = (socket: HarnessSocket) => socket.sent.filter((frame) => frame.type === 'text_utterance');
    expect(dictated(sockets[0]!)).toEqual([{ type: 'text_utterance', text: 'first words', stt_source: 'browser' }]);

    sockets[0]!.readyState = 3; sockets[0]!.onclose?.(); await flush();
    expect(instance.sendBrowserDictation('turn the lights')).toBe('queued');
    expect(instance.sendBrowserDictation('off in the kitchen')).toBe('queued');
    expect(dictated(sockets[0]!)).toHaveLength(1);

    instance.connect(); sockets[1]!.onopen?.();
    await admitRadioSocket(sockets[1]!, 2);
    expect(dictated(sockets[1]!)).toEqual([]);
    sockets[1]!.receive(radioSession(radioReceipt, 'radio-two')); await flush();
    expect(dictated(sockets[1]!)).toEqual([
      { type: 'text_utterance', text: 'turn the lights off in the kitchen', stt_source: 'browser' },
    ]);
    // Sent once: a later session sends nothing more.
    sockets[1]!.receive(radioSession(radioReceipt, 'radio-three')); await flush();
    expect(dictated(sockets[1]!)).toHaveLength(1);
  });
});
