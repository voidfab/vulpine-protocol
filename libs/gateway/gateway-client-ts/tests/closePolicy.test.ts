import { afterEach, beforeEach, describe, expect, setSystemTime, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import {
  DEFAULT_RECONNECT_STABLE_UPTIME_MS,
  DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD,
  FATAL_GATEWAY_CLOSE_CODES,
  GATEWAY_CLOSE_CODES,
  INITIAL_CLOSE_POLICY_STATE,
  INITIAL_LINK_STATE,
  VoiceGatewayClient,
  classifyGatewayClose,
  evaluateGatewayClose,
  hasStableBoundUptime,
  isFatalGatewayCloseCode,
  linkWord,
  reduceLinkState,
  voiceEventDiagnosticData,
  type LinkRefusedEvent,
  type VoiceClientEvent,
} from '../src/index';
import {
  HARNESS_SOCKET_STATES,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessSocket,
} from './clientHarness';

const T0 = 1_800_000_000_000;
const OWNER = {
  owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101',
  resume_token: '01'.repeat(32),
};

type TimerEntry = { id: number; fn: () => void; ms: number; due: number; cleared: boolean };

let sockets: readonly HarnessSocket[];
let timers: TimerEntry[];
let waits: number[];
let clock: number;
let windowListeners: Map<string, Set<() => void>>;
let documentListeners: Map<string, Set<() => void>>;
let visibilityState: 'visible' | 'hidden';
let savedOwner: { owner_id: string; resume_token: string; lease_generation: number } | null;

const flush = async () => {
  for (let i = 0; i < 8; i += 1) await Promise.resolve();
};

function schedule(fn: () => void, ms = 0) {
  const entry: TimerEntry = { id: timers.length + 1, fn, ms, due: clock + ms, cleared: false };
  timers.push(entry);
  return entry.id;
}

function cancel(id?: unknown) {
  const entry = timers.find((item) => item.id === id);
  if (entry) entry.cleared = true;
}

function scheduleReconnectTimer(fn: () => void, ms = 0) {
  waits.push(ms);
  return schedule(fn, ms);
}

function pendingTimers() {
  return timers.filter((entry) => !entry.cleared);
}

function advance(ms: number) {
  const until = clock + ms;
  for (;;) {
    const next = pendingTimers()
      .filter((entry) => entry.due <= until)
      .sort((a, b) => a.due - b.due)[0];
    if (!next) break;
    clock = next.due;
    setSystemTime(new Date(clock));
    next.cleared = true;
    next.fn();
  }
  clock = until;
  setSystemTime(new Date(clock));
}

function emitWindowEvent(name: string) {
  for (const listener of windowListeners.get(name) ?? []) listener();
}

function emitVisibility(state: 'visible' | 'hidden') {
  visibilityState = state;
  for (const listener of documentListeners.get('visibilitychange') ?? []) listener();
}

function createClient(options: {
  livenessProbeIdleMs?: number;
  livenessTimeoutMs?: number;
  reconnectStableUptimeMs?: number;
  refusalStandDownThreshold?: number;
} = {}) {
  const events: VoiceClientEvent[] = [];
  const gateway = registerHarnessClient(new VoiceGatewayClient({
    clientId: 'close-policy-test',
    agent: 'operator',
    model: 'm',
    url: 'ws://127.0.0.1:8780',
    ownerStore: {
      load: () => savedOwner,
      save: (_gw, value) => {
        savedOwner = { ...value };
      },
    },
    livenessProbeIdleMs: options.livenessProbeIdleMs ?? 0,
    ...(options.livenessTimeoutMs !== undefined ? { livenessTimeoutMs: options.livenessTimeoutMs } : {}),
    livenessTimers: { set: schedule, clear: cancel },
    reconnectJitter: () => 0.999999,
    ...(options.reconnectStableUptimeMs !== undefined ? { reconnectStableUptimeMs: options.reconnectStableUptimeMs } : {}),
    ...(options.refusalStandDownThreshold !== undefined ? { refusalStandDownThreshold: options.refusalStandDownThreshold } : {}),
  }));
  gateway.onEvent((event) => {
    events.push(event);
  });
  gateway.connect();
  return { gateway, events };
}

async function bindSocket(socket: HarnessSocket, leaseGeneration: number) {
  socket.open();
  socket.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true });
  await flush();
  socket.receive({
    type: 'capabilities_accepted',
    input_sample_rate_hz: 24000,
    input_channels: 1,
    binary_audio: true,
    owner: { ...OWNER, lease_generation: leaseGeneration },
  });
  await flush();
}

beforeEach(() => {
  timers = [];
  waits = [];
  clock = T0;
  setSystemTime(new Date(clock));
  windowListeners = new Map();
  documentListeners = new Map();
  visibilityState = 'visible';
  savedOwner = null;
  installHarnessGlobals({
    initialReadyState: HARNESS_SOCKET_STATES.CONNECTING,
    setTimeout: scheduleReconnectTimer,
    clearTimeout: cancel,
    onWindowAddEventListener(name, fn) {
      const set = windowListeners.get(name) ?? new Set<() => void>();
      set.add(fn);
      windowListeners.set(name, set);
    },
    onWindowRemoveEventListener(name, fn) {
      windowListeners.get(name)?.delete(fn);
    },
    onDocumentAddEventListener(name, fn) {
      const set = documentListeners.get(name) ?? new Set<() => void>();
      set.add(fn);
      documentListeners.set(name, set);
    },
    onDocumentRemoveEventListener(name, fn) {
      documentListeners.get(name)?.delete(fn);
    },
    getVisibilityState: () => visibilityState,
  });
  sockets = harnessSockets();
});

afterEach(() => {
  restoreHarnessGlobals();
  setSystemTime();
});

describe('named gateway close codes and pure close policy', () => {
  test('classifies named 44xx/4500 codes and separates fatal from retryable codes', () => {
    expect(GATEWAY_CLOSE_CODES).toEqual({
      protocolError: 4400,
      unauthorized: 4401,
      forbidden: 4403,
      heartbeatTimeout: 4408,
      superseded: 4409,
      protocolMismatch: 4426,
      rateLimited: 4429,
      internalError: 4500,
    });
    expect(FATAL_GATEWAY_CLOSE_CODES).toEqual([4401, 4403, 4409, 4426]);
    expect(DEFAULT_REFUSAL_STAND_DOWN_THRESHOLD).toBe(2);
    expect(DEFAULT_RECONNECT_STABLE_UPTIME_MS).toBe(30_000);

    expect(classifyGatewayClose(4400)).toBe('protocol_error');
    expect(classifyGatewayClose(4401)).toBe('unauthorized');
    expect(classifyGatewayClose(4403)).toBe('forbidden');
    expect(classifyGatewayClose(4408)).toBe('heartbeat_timeout');
    expect(classifyGatewayClose(4409, 'superseded')).toBe('superseded');
    expect(classifyGatewayClose(4409, 'write_stalled')).toBeNull();
    expect(classifyGatewayClose(4426)).toBe('protocol_mismatch');
    expect(classifyGatewayClose(4429)).toBe('rate_limited');
    expect(classifyGatewayClose(4500)).toBe('internal_error');
    expect(classifyGatewayClose(1000)).toBeNull();
    expect(classifyGatewayClose(1006)).toBeNull();

    for (const code of [4401, 4403, 4409, 4426]) {
      expect(isFatalGatewayCloseCode(code)).toBe(true);
    }
    expect(isFatalGatewayCloseCode(4409, 'write_stalled')).toBe(false);
    for (const code of [4400, 4408, 4429, 4500, 1000, 1006, 1012, undefined]) {
      expect(isFatalGatewayCloseCode(code)).toBe(false);
    }
  });

  test('sanitizes untrusted wire close reasons and checks stable bound uptime safely', () => {
    const outcome = evaluateGatewayClose(INITIAL_CLOSE_POLICY_STATE, {
      code: 4409,
      reason: `\u001b[31mreplaced\r\nby\tpeer\u0007 ${'x'.repeat(200)}`,
      heartbeatFastRetryUsed: false,
    });
    expect(outcome.action).toBe('stand_down');
    if (outcome.action === 'stand_down') {
      expect(outcome.refused.detail.length).toBeLessThanOrEqual(123);
      expect(outcome.refused.detail).not.toMatch(new RegExp(`[${String.fromCharCode(0x00)}-${String.fromCharCode(0x1f)}${String.fromCharCode(0x7f)}]`));
    }

    expect(hasStableBoundUptime(null, T0 + 60_000)).toBe(false);
    expect(hasStableBoundUptime(T0, T0 + 2_000)).toBe(false);
    expect(hasStableBoundUptime(T0, T0 + 29_999)).toBe(false);
    expect(hasStableBoundUptime(T0, T0 + 30_000)).toBe(true);
    expect(hasStableBoundUptime(T0, T0 - 5_000)).toBe(false);
    expect(hasStableBoundUptime(T0, T0, 0)).toBe(true);
  });
});

describe('VoiceGatewayClient refused stand-down', () => {
  test('stands down after two consecutive auth refusals until user reconnect or online event', () => {
    const { gateway, events } = createClient();

    // First refusal retries once on normal backoff.
    sockets[0]!.open();
    sockets[0]!.closeWith(4401, 'token revoked');
    expect(gateway.refused).toBeNull();
    expect(waits).toEqual([1000]);
    expect(events.some((event) => event.type === 'refused')).toBe(false);
    expect(events.some((event) => event.type === 'error' && event.reason === 'no_hello')).toBe(false);

    // Second consecutive refusal (even 4403 after 4401) enters refused stand-down.
    advance(1000);
    expect(sockets).toHaveLength(2);
    sockets[1]!.open();
    sockets[1]!.closeWith(4403, 'access denied');
    expect(pendingTimers()).toHaveLength(0);
    expect(waits).toEqual([1000]);
    expect(gateway.refused).toEqual({
      code: 4403,
      reason: 'forbidden',
      detail: 'access denied',
      refusals: 2,
      retryOnOnline: true,
    });
    const refusedEvent = events.find((event): event is LinkRefusedEvent => event.type === 'refused');
    expect(refusedEvent).toEqual({
      type: 'refused',
      code: 4403,
      reason: 'forbidden',
      detail: 'access denied',
      refusals: 2,
      retryOnOnline: true,
    });
    expect(voiceEventDiagnosticData(refusedEvent!)).toEqual({
      code: 4403,
      reason: 'forbidden',
      refusals: 2,
      retryOnOnline: true,
    });

    // Tab visibility and automatic connect() stay stood down.
    gateway.connect();
    emitVisibility('visible');
    expect(sockets).toHaveLength(2);

    // Network online event lifts stand-down and dials once with fresh backoff.
    emitWindowEvent('online');
    expect(gateway.refused).toBeNull();
    expect(sockets).toHaveLength(3);
  });

  test('a superseded close (4409) stands down immediately until user reconnect or online', async () => {
    const { gateway, events } = createClient();
    await bindSocket(sockets[0]!, 1);
    events.length = 0;

    sockets[0]!.closeWith(4409, 'superseded by newer client');
    expect(pendingTimers()).toHaveLength(0);
    expect(waits).toEqual([]);
    expect(gateway.refused).toEqual({
      code: 4409,
      reason: 'superseded',
      detail: 'superseded by newer client',
      refusals: 1,
      retryOnOnline: true,
    });
    expect(events.map((event) => event.type)).toEqual(['refused', 'disconnected']);

    emitVisibility('visible');
    gateway.connect();
    expect(sockets).toHaveLength(1);

    // User reconnect lifts stand-down and dials immediately.
    gateway.reconnect();
    expect(gateway.refused).toBeNull();
    expect(sockets).toHaveLength(2);
  });

  test('protocol_mismatch (4426) is fatal no-retry and ignores online until explicit user reconnect', () => {
    const { gateway, events } = createClient();
    sockets[0]!.open();
    sockets[0]!.closeWith(4426, 'protocol_mismatch');
    expect(pendingTimers()).toHaveLength(0);
    expect(gateway.refused).toEqual({
      code: 4426,
      reason: 'protocol_mismatch',
      detail: 'protocol_mismatch',
      refusals: 1,
      retryOnOnline: false,
    });
    expect(events.map((event) => event.type)).toEqual(['refused', 'disconnected']);

    emitWindowEvent('online');
    emitVisibility('visible');
    gateway.connect();
    expect(sockets).toHaveLength(1);

    gateway.reconnect();
    expect(gateway.refused).toBeNull();
    expect(sockets).toHaveLength(2);
  });

  test('rate_limited (4429) retries with backoff and non-refusal/bind resets consecutive refusals', async () => {
    const { gateway } = createClient();

    // 4429 retries with normal backoff, never standing down even when repeated.
    sockets[0]!.open();
    sockets[0]!.closeWith(4429, 'rate_limited');
    advance(1000);
    sockets[1]!.open();
    sockets[1]!.closeWith(4429, 'rate_limited');
    expect(gateway.refused).toBeNull();
    expect(waits).toEqual([1000, 2000]);

    // A single 4401 followed by a non-refusal drop resets consecutive refusals.
    advance(2000);
    sockets[2]!.open();
    sockets[2]!.closeWith(4401, 'unauthorized');
    expect(gateway.refused).toBeNull();
    advance(4000);
    sockets[3]!.drop();
    advance(8000);
    sockets[4]!.open();
    sockets[4]!.closeWith(4401, 'unauthorized');
    expect(gateway.refused).toBeNull();

    // A bind also resets consecutive refusals.
    advance(15_000);
    await bindSocket(sockets[5]!, 1);
    sockets[5]!.closeWith(4401, 'unauthorized');
    expect(gateway.refused).toBeNull();
  });
});

describe('30 s uptime backoff reset (clipx rule)', () => {
  test('a bind dropped at 2 s keeps backoff climbing; surviving 30 s resets it', async () => {
    const { events } = createClient();

    // First dial binds, dies after 2 s -> first backoff step (1 s), next step becomes 2 s.
    await bindSocket(sockets[0]!, 1);
    advance(2_000);
    sockets[0]!.closeWith(1006, '', false);
    expect(waits).toEqual([1000]);

    // Second dial binds, dies after 2 s -> delay MUST climb to 2 s (not reset to 1 s!).
    advance(1_000);
    await bindSocket(sockets[1]!, 2);
    advance(2_000);
    sockets[1]!.closeWith(1006, '', false);
    expect(waits).toEqual([1000, 2000]);

    // Third dial binds, dies after 29.999 s -> still under 30 s, climbs to 4 s.
    advance(2_000);
    await bindSocket(sockets[2]!, 3);
    advance(29_999);
    sockets[2]!.closeWith(1006, '', false);
    expect(waits).toEqual([1000, 2000, 4000]);

    // Fourth dial binds and survives 30 s -> backoff resets to 1 s / attempt 1.
    advance(4_000);
    await bindSocket(sockets[3]!, 4);
    advance(30_000);
    sockets[3]!.closeWith(1006, '', false);
    expect(waits).toEqual([1000, 2000, 4000, 1000]);
    const reconnecting = events.filter((event) => event.type === 'reconnecting');
    expect(reconnecting.map((event) => ({ attempt: event.attempt, delayMs: event.delayMs }))).toEqual([
      { attempt: 1, delayMs: 1000 },
      { attempt: 2, delayMs: 2000 },
      { attempt: 3, delayMs: 4000 },
      { attempt: 1, delayMs: 1000 },
    ]);
  });

  test('liveness retirement resets backoff only after 30 s of bound uptime', async () => {
    createClient({ livenessProbeIdleMs: 5_000, livenessTimeoutMs: 15_000 });

    // Bind then go silent immediately: retired at 20 s (< 30 s) -> delay 1000, climbs to 2000.
    await bindSocket(sockets[0]!, 1);
    advance(20_000);
    expect(sockets[0]!.lastClose).toEqual({ code: 4014, reason: 'gateway silent' });
    expect(waits).toEqual([1000]);

    // Second dial binds, goes silent immediately: retired at 20 s (< 30 s) -> delay climbs to 2000.
    advance(1_000);
    await bindSocket(sockets[1]!, 2);
    advance(20_000);
    expect(waits).toEqual([1000, 2000]);

    // Third dial binds, receives a frame at 15 s, then goes silent and retires at 35 s (>= 30 s) -> resets to 1000!
    advance(2_000);
    await bindSocket(sockets[2]!, 3);
    advance(15_000);
    sockets[2]!.receive({ type: 'audio_reset', reason: 'keepalive' });
    await flush();
    advance(20_000);
    expect(waits).toEqual([1000, 2000, 1000]);
  });
});

describe('linkState refused reduction', () => {
  test('reduces refused stand-down into linkWord and clears it on reconnect or bind', () => {
    const refused = reduceLinkState(
      INITIAL_LINK_STATE,
      { type: 'refused', code: 4409, reason: 'superseded', detail: 'superseded', refusals: 1, retryOnOnline: true },
      T0,
    );
    expect(refused.refused).toBe('superseded');
    expect(linkWord(refused, T0)).toBe('refused');

    const afterDisconnect = reduceLinkState(refused, { type: 'disconnected' }, T0 + 10);
    expect(afterDisconnect.refused).toBe('superseded');
    expect(linkWord(afterDisconnect, T0 + 10)).toBe('refused');

    const retrying = reduceLinkState(afterDisconnect, { type: 'reconnecting', attempt: 1, delayMs: 1000 }, T0 + 20);
    expect(retrying.refused).toBeUndefined();
    expect(linkWord(retrying, T0 + 20)).toBe('reconnecting · attempt 1, next in 1 s');

    const bound = reduceLinkState(refused, { type: 'ready' }, T0 + 30);
    expect(bound).toEqual({ linked: true, attempt: 0, delayMs: 0, scheduledAtMs: null, reason: null });
    expect(linkWord(bound, T0 + 30)).toBe('linked');
  });
});
