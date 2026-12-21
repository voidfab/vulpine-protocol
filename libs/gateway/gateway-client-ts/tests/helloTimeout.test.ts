import { afterEach, beforeEach, expect, setSystemTime, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import { VoiceGatewayClient, type VoiceClientEvent } from '../src/index';
import {
  HARNESS_SOCKET_STATES,
  flushHarnessTick as flush,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessJsonRecord as JsonRecord,
} from './clientHarness';

// (ledgers 862, 863, 884; IDEAS and NOT DONE): the
// link tells the truth. A socket that is accepted and never says hello is timed
// out (`helloTimeoutMs`, default 5 s) and redialed on the backoff, not held
// unlinked; a connection failure before any session is a typed `error`
// (`unreachable` or `no_hello`), never a refusal; and every scheduled redial is
// a `reconnecting` event (attempt k, the wait) a skin can show. The fakes are a
// socket and one clock for the reconnect, liveness and hello timers (the
// livenessTimers seam), as tests/livenessWatchdog.test.ts has them.

type Receipt = { owner_id: string; resume_token: string; lease_generation: number };
const receipt: Receipt = {
  owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101',
  resume_token: '01'.repeat(32),
  lease_generation: 1,
};
const hello = { type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true };
const accepted = (lease_generation: number) => ({
  type: 'capabilities_accepted', input_sample_rate_hz: 24000,
  input_channels: 1, binary_audio: true, owner: { ...receipt, lease_generation },
});
const T0 = 1_800_000_000_000;

type Timer = { id: number; fn: () => void; delay: number; due: number; cleared: boolean };
let timers: Timer[];
let clock: number;
let traces: Array<{ event: string; data?: JsonRecord }>;
let events: VoiceClientEvent[];

function schedule(fn: () => void, delay = 0) {
  const timer = { id: timers.length + 1, fn, delay, due: clock + delay, cleared: false };
  timers.push(timer);
  return timer.id;
}
function cancel(id?: unknown) { const timer = timers.find((row) => row.id === id); if (timer) timer.cleared = true; }

/** Move the fake clock forward, firing every live timer that falls due, in order. */
function advance(ms: number) {
  const until = clock + ms;
  for (;;) {
    const next = timers.filter((timer) => !timer.cleared && timer.due <= until).sort((a, b) => a.due - b.due)[0];
    if (!next) break;
    clock = next.due;
    setSystemTime(new Date(clock));
    next.cleared = true;
    next.fn();
  }
  clock = until;
  setSystemTime(new Date(clock));
}

function client(options: { helloTimeoutMs?: number; routes?: string[]; livenessProbeIdleMs?: number } = {}) {
  const result = registerHarnessClient(new VoiceGatewayClient({
    clientId: 'hello-timeout', agent: 'operator', model: 'm', url: 'ws://127.0.0.1:8780',
    ownerStore: { load: () => null, save: () => {} },
    onTrace: (event, data) => { traces.push({ event, data }); },
    livenessTimers: { set: schedule, clear: cancel },
    // Full jitter: each wait is its whole backoff step (1, 2, 4, 8 s ...).
    reconnectJitter: () => 1,
    ...options,
  }));
  result.onEvent((event) => { events.push(event); });
  result.connect();
  return result;
}

const ofType = <T extends VoiceClientEvent['type']>(type: T) =>
  events.filter((event): event is Extract<VoiceClientEvent, { type: T }> => event.type === type);
const pendingTimers = () => timers.filter((timer) => !timer.cleared);

beforeEach(() => {
  timers = [];
  clock = T0;
  setSystemTime(new Date(clock));
  traces = [];
  events = [];
  installHarnessGlobals({
    initialReadyState: HARNESS_SOCKET_STATES.CONNECTING,
    setTimeout: schedule,
    clearTimeout: cancel,
  });
});
afterEach(() => {
  restoreHarnessGlobals();
  setSystemTime();
});

test('a silent accept is timed out at 5 s and redialed once per backoff step', () => {
  client();
  for (const [index, step] of [1_000, 2_000, 4_000].entries()) {
    const socket = harnessSockets()[index]!;
    socket.open();
    advance(4_999);
    expect(socket.lastClose).toBeNull();
    advance(1);
    expect(socket.lastClose).toEqual({ code: 4015, reason: 'gateway never said hello' });
    expect(harnessSockets()).toHaveLength(index + 1);
    expect(ofType('reconnecting').at(-1)).toEqual({ type: 'reconnecting', attempt: index + 1, delayMs: step });
    // One dial per step: nothing before the wait is up, the next socket at it.
    advance(step - 1);
    expect(harnessSockets()).toHaveLength(index + 1);
    advance(1);
    expect(harnessSockets()).toHaveLength(index + 2);
  }
  expect(traces.filter((row) => row.event === 'gateway_hello_timeout')).toHaveLength(3);
  expect(traces.find((row) => row.event === 'gateway_hello_timeout')?.data).toMatchObject({ ms: 5_000, timeout_ms: 5_000 });
  // Each timeout is said as `no_hello`, never as a refusal.
  const errors = ofType('error');
  expect(errors).toHaveLength(3);
  for (const error of errors) {
    expect(error.reason).toBe('no_hello');
    expect(error.code).toBeUndefined();
    expect(error.message).toBe('Rust Voice Gateway at ws://127.0.0.1:8780 took the socket but never said hello');
  }
});

test('a hello at 4.9 s keeps the link; the liveness watchdog then arms as before', async () => {
  client();
  const socket = harnessSockets()[0]!;
  socket.open();
  advance(4_900);
  socket.receive(hello); await flush();
  advance(1_000);
  expect(socket.lastClose).toBeNull();
  expect(traces.some((row) => row.event === 'gateway_hello_timeout')).toBe(false);
  socket.receive(accepted(1)); await flush();
  // The hello timer is gone; the one live timer is the liveness probe at 5 s idle.
  expect(pendingTimers().map((timer) => timer.delay)).toEqual([5_000]);
  advance(5_000);
  expect(socket.sent.filter((frame) => frame.type === 'get_state')).toHaveLength(1);
  expect(ofType('error')).toHaveLength(0);
  expect(ofType('reconnecting')).toHaveLength(0);
});

test('helloTimeoutMs 0 turns the timeout off', () => {
  client({ helloTimeoutMs: 0 });
  harnessSockets()[0]!.open();
  expect(pendingTimers()).toHaveLength(0);
  advance(60_000);
  expect(harnessSockets()[0]!.lastClose).toBeNull();
  expect(harnessSockets()).toHaveLength(1);
});

test('a dial nothing answers is `unreachable`, said once, with the attempt and its wait', () => {
  client();
  harnessSockets()[0]!.refuse();
  expect(ofType('error')).toEqual([{
    type: 'error', message: 'Could not connect to Rust Voice Gateway at ws://127.0.0.1:8780', reason: 'unreachable',
  }]);
  expect(ofType('reconnecting')).toEqual([{ type: 'reconnecting', attempt: 1, delayMs: 1_000 }]);
  expect(events.map((event) => event.type)).toEqual(['error', 'reconnecting', 'disconnected']);
  advance(1_000);
  harnessSockets()[1]!.refuse();
  expect(ofType('reconnecting').at(-1)).toEqual({ type: 'reconnecting', attempt: 2, delayMs: 2_000 });
});

test('a relay that takes the socket and closes before any hello is `no_hello`, with no error event of its own', () => {
  client();
  harnessSockets()[0]!.open();
  harnessSockets()[0]!.hangUp();
  expect(ofType('error').map((error) => error.reason)).toEqual(['no_hello']);
  expect(events.map((event) => event.type)).toEqual(['error', 'reconnecting', 'disconnected']);
});

test('the attempt resets when a bound session survives the stable uptime window', async () => {
  client({ livenessProbeIdleMs: 0 });
  harnessSockets()[0]!.refuse();
  advance(1_000);
  harnessSockets()[1]!.refuse();
  expect(ofType('reconnecting').map((event) => event.attempt)).toEqual([1, 2]);
  advance(2_000);
  const third = harnessSockets()[2]!;
  third.open();
  third.receive(hello); await flush();
  third.receive(accepted(1)); await flush();
  advance(30_000);
  third.hangUp();
  // Bound for 30 s, then dropped: attempt 1 again, on the first step; and no typed failure (a hello came).
  expect(ofType('reconnecting').at(-1)).toEqual({ type: 'reconnecting', attempt: 1, delayMs: 1_000 });
  expect(ofType('error').map((error) => error.reason)).toEqual(['unreachable', 'unreachable']);
});

test('a route race whose open routes stay silent fails as `no_hello` and redials', () => {
  client({ routes: ['ws://127.0.0.1:8780', 'ws://192.168.1.20:8780'] });
  expect(harnessSockets()).toHaveLength(2);
  harnessSockets()[0]!.open();
  advance(4_999);
  expect(ofType('error')).toHaveLength(0);
  advance(1);
  expect(harnessSockets().map((socket) => socket.lastClose?.code)).toEqual([4015, 4015]);
  expect(ofType('error').map((error) => error.reason)).toEqual(['no_hello']);
  expect(ofType('reconnecting')).toEqual([{ type: 'reconnecting', attempt: 1, delayMs: 1_000 }]);
  expect(traces.find((row) => row.event === 'gateway_hello_timeout')?.data).toMatchObject({ routes: 2 });
  // The second route's late failure is the closed race's: nothing more is said.
  harnessSockets()[1]!.refuse();
  expect(ofType('error')).toHaveLength(1);
  advance(1_000);
  expect(harnessSockets()).toHaveLength(4);
});

test('a route race nothing answers is `unreachable`; a winner disarms the race timer', async () => {
  client({ routes: ['ws://127.0.0.1:8780', 'ws://192.168.1.20:8780'] });
  harnessSockets()[0]!.refuse();
  harnessSockets()[1]!.refuse();
  expect(ofType('error').map((error) => error.reason)).toEqual(['unreachable']);
  advance(1_000);
  const [lan, relay] = [harnessSockets()[2]!, harnessSockets()[3]!];
  relay.open();
  advance(2_000);
  relay.receive(hello); await flush();
  expect(lan.lastClose).toEqual({ code: 1000, reason: 'route lost' });
  advance(10_000);
  expect(relay.lastClose).toBeNull();
  expect(traces.some((row) => row.event === 'gateway_hello_timeout')).toBe(false);
});

test('a disconnect clears the hello timer', () => {
  const voice = client();
  harnessSockets()[0]!.open();
  voice.disconnect();
  expect(pendingTimers()).toHaveLength(0);
  advance(10_000);
  expect(harnessSockets()).toHaveLength(1);
  expect(ofType('error')).toHaveLength(0);
});
