import { afterEach, beforeEach, expect, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import { VoiceGatewayClient, reconnectWaitMs, type VoiceClientEvent } from '../src/index';
import {
  HARNESS_SOCKET_STATES,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessSocket,
} from './clientHarness';

// an unreachable gateway is redialed on an
// exponential step with a cap and equal jitter, never in a tight loop. The
// window timers are fakes: each scheduled reconnect is recorded, not run,
// until the test fires it.

let timers: Map<number, { callback: () => void; ms: number }>;
let waits: number[];
let nextTimer: number;

function client(jitter?: () => number, maxMs?: number) {
  const result = registerHarnessClient(new VoiceGatewayClient({
    clientId: 'reconnect-backoff', agent: 'operator', model: 'm', url: 'ws://127.0.0.1:8780',
    ownerStore: { load: () => null, save: () => {} },
    livenessProbeIdleMs: 0,
    ...(jitter ? { reconnectJitter: jitter } : {}),
    ...(maxMs ? { reconnectMaxDelayMs: maxMs } : {}),
  }));
  result.connect();
  return result;
}

/** Refuse the live dial, then fire the one reconnect timer it scheduled. */
function refuseAndRedial() {
  const live = harnessSockets().at(-1)!;
  live.refuse();
  const pending = [...timers.entries()];
  expect(pending).toHaveLength(1);
  const [id, timer] = pending[0];
  timers.delete(id);
  timer.callback();
}

beforeEach(() => {
  timers = new Map();
  waits = [];
  nextTimer = 0;
  installHarnessGlobals({
    initialReadyState: HARNESS_SOCKET_STATES.CONNECTING,
    setTimeout(callback, ms = 0) {
      nextTimer += 1;
      timers.set(nextTimer, { callback, ms });
      waits.push(ms);
      return nextTimer;
    },
    clearTimeout(id) {
      if (typeof id === 'number') timers.delete(id);
    },
  });
});
afterEach(restoreHarnessGlobals);

test('the reconnect step doubles to the cap; full jitter waits the whole step', () => {
  client(() => 0.999999);
  for (let i = 0; i < 7; i += 1) refuseAndRedial();
  expect(waits).toEqual([1000, 2000, 4000, 8000, 15000, 15000, 15000]);
  expect(harnessSockets()).toHaveLength(8);
});

test('zero jitter waits half the step, never less', () => {
  client(() => 0);
  for (let i = 0; i < 6; i += 1) refuseAndRedial();
  expect(waits).toEqual([500, 1000, 2000, 4000, 7500, 7500]);
});

test('jitter spreads each wait between half and all of its step', () => {
  let seed = 7;
  const lcg = () => { seed = (seed * 48271) % 2147483647; return seed / 2147483647; };
  client(lcg);
  for (let i = 0; i < 40; i += 1) refuseAndRedial();
  const steps = [1000, 2000, 4000, 8000, ...Array(36).fill(15000)];
  waits.forEach((wait, index) => {
    expect(wait).toBeGreaterThanOrEqual(steps[index] / 2);
    expect(wait).toBeLessThanOrEqual(steps[index]);
  });
  expect(new Set(waits.slice(4)).size).toBeGreaterThan(1);
});

test('an unreachable gateway costs a handful of dials a minute, not a loop', () => {
  client(() => 0);
  let elapsed = 0;
  while (elapsed < 5 * 60_000) {
    refuseAndRedial();
    elapsed += waits[waits.length - 1];
  }
  // Five minutes at the worst (half-step) jitter: 4 ramp dials then one per 7.5 s.
  expect(harnessSockets().length).toBeLessThanOrEqual(45);
  expect(Math.min(...waits.slice(4))).toBe(7500);
});

test('an explicit reconnect starts a fresh retry window after a long outage', () => {
  const gateway = client(() => 0.999999);
  const attempts: number[] = [];
  gateway.onEvent((event) => {
    if (event.type === 'reconnecting') attempts.push(event.attempt);
  });
  for (let i = 0; i < 5; i += 1) refuseAndRedial();
  expect(waits.at(-1)).toBe(15000);
  expect(attempts.at(-1)).toBe(5);

  gateway.reconnect();
  refuseAndRedial();

  expect(waits.at(-1)).toBe(1000);
  expect(attempts.at(-1)).toBe(1);
  // The new outage still backs off rather than retrying in a tight loop.
  refuseAndRedial();
  expect(waits.at(-1)).toBe(2000);
  expect(attempts.at(-1)).toBe(2);
});

test('an explicit reconnect retires the old pending retry before dialing again', () => {
  const gateway = client(() => 0.999999);
  for (let i = 0; i < 4; i += 1) refuseAndRedial();
  harnessSockets().at(-1)!.refuse();
  const obsoleteRetry = [...timers.values()][0]!;
  expect(obsoleteRetry.ms).toBe(15000);

  gateway.reconnect();
  expect(timers.size).toBe(0);
  const dials = harnessSockets().length;
  obsoleteRetry.callback();
  expect(harnessSockets()).toHaveLength(dials);

  refuseAndRedial();
  expect(waits.at(-1)).toBe(1000);
});

test('reconnectWaitMs clamps a misbehaving jitter source', () => {
  expect(reconnectWaitMs(1000, () => -3)).toBe(500);
  expect(reconnectWaitMs(1000, () => 9)).toBe(1000);
  expect(reconnectWaitMs(1000, () => Number.NaN)).toBe(1000);
  expect(reconnectWaitMs(15000, () => 0.5)).toBe(11250);
});

test('close 4408 heartbeat_timeout schedules a zero-delay reconnect once per bind and preserves backoff otherwise', async () => {
  const flush = async () => {
    for (let i = 0; i < 8; i += 1) await Promise.resolve();
  };
  const owner = {
    owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101',
    resume_token: '01'.repeat(32),
  };
  let saved: { owner_id: string; resume_token: string; lease_generation: number } | null = null;
  const events: VoiceClientEvent[] = [];
  const gateway = registerHarnessClient(new VoiceGatewayClient({
    clientId: 'heartbeat-4408', agent: 'operator', model: 'm', url: 'ws://127.0.0.1:8780',
    ownerStore: { load: () => saved, save: (_gw, value) => { saved = { ...value }; } },
    livenessProbeIdleMs: 0,
    reconnectJitter: () => 0.999999,
  }));
  gateway.onEvent((event) => { events.push(event); });
  gateway.connect();

  const bind = async (socket: HarnessSocket, lease: number) => {
    socket.open();
    socket.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true });
    await flush();
    socket.receive({
      type: 'capabilities_accepted',
      input_sample_rate_hz: 24000,
      input_channels: 1,
      binary_audio: true,
      owner: { ...owner, lease_generation: lease },
    });
    await flush();
  };
  const fireTimer = () => {
    const pending = [...timers.entries()];
    expect(pending).toHaveLength(1);
    const [id, timer] = pending[0]!;
    timers.delete(id);
    timer.callback();
  };

  await bind(harnessSockets()[0]!, 1);
  events.length = 0;

  // Bound close 4408 schedules an immediate zero-delay reconnect.
  harnessSockets()[0]!.closeWith(4408, 'heartbeat_timeout');
  expect(waits).toEqual([0]);
  expect(events).toEqual([
    { type: 'reconnecting', attempt: 1, delayMs: 0 },
    { type: 'disconnected' },
  ]);

  // Back-to-back 4408 without binding falls back to normal backoff.
  fireTimer();
  expect(harnessSockets()).toHaveLength(2);
  harnessSockets()[1]!.open();
  harnessSockets()[1]!.closeWith(4408, 'heartbeat_timeout');
  expect(waits).toEqual([0, 1000]);

  // After re-binding, 4408 gets zero-delay again.
  fireTimer();
  expect(harnessSockets()).toHaveLength(3);
  await bind(harnessSockets()[2]!, 2);
  harnessSockets()[2]!.closeWith(4408, 'heartbeat_timeout');
  expect(waits).toEqual([0, 1000, 0]);

  // Normal close codes still back off after binding (and keep climbing when the bind lasted < 30 s).
  fireTimer();
  expect(harnessSockets()).toHaveLength(4);
  await bind(harnessSockets()[3]!, 3);
  harnessSockets()[3]!.closeWith(1000, 'normal');
  expect(waits).toEqual([0, 1000, 0, 2000]);
});
