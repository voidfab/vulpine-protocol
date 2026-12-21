import { afterEach, beforeEach, expect, setSystemTime, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import { VoiceGatewayClient, type VoiceClientEvent } from '../src/index';
import {
  flushHarnessTick as flush,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessJsonRecord as JsonRecord,
} from './clientHarness';

// (after pipecat's reconnectingWebSocket.ts:310-335):
// a phone that wakes with a half-open socket must not keep showing
// "connected". The Client Core probes with the existing `get_state` after 5 s
// with nothing received, and closes + reconnects (so the owner Resume re-binds)
// when no frame answers within 15 s of the probe. These fakes are a socket
// and a clock (one list for the reconnect and liveness timers), not a
// gateway qualification.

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
let saved: Receipt | null;
let visibilityListener: (() => void) | undefined;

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

async function bound(options: { livenessProbeIdleMs?: number } = {}) {
  const result = registerHarnessClient(new VoiceGatewayClient({
    clientId: 'liveness', agent: 'operator', model: 'm', url: 'ws://127.0.0.1:8780',
    ownerStore: { load: () => saved, save: (_gateway, value) => { saved = { ...value }; } },
    onTrace: (event, data) => { traces.push({ event, data }); },
    livenessTimers: { set: schedule, clear: cancel },
    ...options,
  }));
  result.onEvent((event) => { events.push(event); });
  result.connect();
  const socket = harnessSockets().at(-1)!;
  socket.onopen?.();
  socket.receive(hello); await flush();
  socket.receive(accepted(1)); await flush();
  return result;
}

beforeEach(() => {
  timers = [];
  clock = T0;
  setSystemTime(new Date(clock));
  traces = [];
  events = [];
  saved = null;
  visibilityListener = undefined;
  installHarnessGlobals({
    setTimeout: schedule,
    clearTimeout: cancel,
    onDocumentAddEventListener(name, fn) {
      if (name === 'visibilitychange') visibilityListener = fn;
    },
  });
});
afterEach(() => {
  restoreHarnessGlobals();
  setSystemTime();
});

test('a silent socket is probed at 5 s, closed 15 s after the probe, and the reconnect resumes the owner', async () => {
  await bound();
  const first = harnessSockets()[0]!;
  expect(first.sent.at(-1)).toMatchObject({ type: 'start_session' });
  expect(first.probes()).toBe(0);
  advance(4_999);
  expect(first.probes()).toBe(0);
  advance(1);
  expect(first.probes()).toBe(1);
  advance(14_999);
  expect(first.lastClose).toBeNull();
  expect(first.probes()).toBe(1); // one probe outstanding at a time
  advance(1);
  expect(first.lastClose).toEqual({ code: 4014, reason: 'gateway silent' });
  expect(events.filter((event) => event.type === 'disconnected')).toHaveLength(1);
  const silent = traces.find((row) => row.event === 'gateway_silent');
  expect(silent?.data).toMatchObject({ silent_ms: 20_000, probe_ms: 15_000 });
  // The ordinary reconnect timer (backoff unchanged) dials again …
  advance(1_000);
  expect(harnessSockets()).toHaveLength(2);
  const second = harnessSockets()[1]!;
  second.onopen?.();
  second.receive(hello); await flush();
  // … and the stored owner receipt resumes rather than starting fresh.
  expect(second.sent[0]).toMatchObject({ type: 'hello', owner: { mode: 'resume', owner_id: receipt.owner_id } });
  second.receive(accepted(2)); await flush();
  expect(second.sent.at(-1)).toMatchObject({ type: 'start_session' });
});

test('any received frame answers the probe and keeps the socket', async () => {
  await bound();
  const socket = harnessSockets()[0]!;
  advance(5_000);
  expect(socket.probes()).toBe(1);
  advance(3_000);
  socket.receive({ type: 'state', presence: null, chips: [], mood_current: null, features: [], seq: 1, at_ms: clock });
  await flush();
  advance(12_000); // past the old deadline
  expect(socket.lastClose).toBeNull();
  expect(traces.some((row) => row.event === 'gateway_silent')).toBe(false);
  // The next probe falls 5 s after that frame, not on the stale deadline.
  expect(socket.probes()).toBe(2);
});

test('a talking gateway is never probed', async () => {
  await bound();
  const socket = harnessSockets()[0]!;
  for (let step = 0; step < 10; step += 1) {
    advance(4_000);
    socket.receive({ type: 'mood', mood: 'calm' });
    await flush();
  }
  expect(socket.probes()).toBe(0);
  expect(socket.lastClose).toBeNull();
});

test('waking the page probes an open socket at once instead of trusting it', async () => {
  await bound();
  const socket = harnessSockets()[0]!;
  advance(1_000);
  expect(socket.probes()).toBe(0);
  visibilityListener?.();
  expect(socket.probes()).toBe(1);
  expect(traces.find((row) => row.event === 'gateway_probe')?.data).toMatchObject({ trigger: 'resume' });
  // A second wake while the probe is outstanding sends nothing new.
  visibilityListener?.();
  expect(socket.probes()).toBe(1);
  advance(15_000);
  expect(socket.lastClose).toEqual({ code: 4014, reason: 'gateway silent' });
});

test('disconnect stops the watchdog', async () => {
  const result = await bound();
  result.disconnect();
  advance(60_000);
  expect(harnessSockets()[0]!.probes()).toBe(0);
  expect(traces.some((row) => row.event === 'gateway_silent')).toBe(false);
});

test('a zero idle interval turns the watchdog off', async () => {
  await bound({ livenessProbeIdleMs: 0 });
  advance(60_000);
  expect(harnessSockets()[0]!.probes()).toBe(0);
  expect(harnessSockets()[0]!.lastClose).toBeNull();
});
