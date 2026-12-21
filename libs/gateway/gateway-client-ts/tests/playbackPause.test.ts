import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PLAYBACK_PAUSE_FEATURE, StreamingAudioPlayer, type VoiceClientEvent } from '../src/index';
import {
  createBoundClient,
  encodePcm16Base64,
  flushHarnessTick,
  installFakePlaybackAudioContext,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// a dictation hold pressed while a reply line is sounding pauses the line
// and the release resumes it at the same point. The gateway says so (`playback_pause`); the player suspends its output
// clock. Before this, a suspended clock was a stall: the leases finished ("played") and the output was rebuilt (the
// rest of the line lost). These fakes are an output context and a socket, not a speaker or a gateway.

/** A few microtask turns: promise chains settle, no timer runs. */
async function settle() {
  for (let turn = 0; turn < 50; turn += 1) await Promise.resolve();
}

let fakeAudio: ReturnType<typeof installFakePlaybackAudioContext>;

beforeEach(() => {
  fakeAudio = installFakePlaybackAudioContext();
});
afterEach(() => {
  fakeAudio.restore();
});

/** A player on manual timers and a manual wall clock; `fire` runs every timer but the pause backstop. */
function manualPlayer(options: { maxBufferedPlaybackSeconds?: number } = {}) {
  type Timer = { callback: () => void; delayMs: number; cancelled: boolean };
  const timers: Timer[] = [];
  const byHandle = new Map<unknown, Timer>();
  let now = 0;
  const player = new StreamingAudioPlayer({
    pcmLookaheadSeconds: 0.3,
    ...options,
    scheduleAudible: (callback, delayMs) => {
      const timer = { callback, delayMs, cancelled: false };
      timers.push(timer);
      const handle: ReturnType<typeof globalThis.setTimeout> = /* SAFETY: test fixture narrows runtime value to asserted type */ Object.freeze({}) as never;
      byHandle.set(handle, timer);
      return handle;
    },
    cancelScheduledAudible: (handle) => { const timer = byHandle.get(handle); if (timer) timer.cancelled = true; },
    now: () => now,
  });
  const events: string[] = [];
  player.onPlaybackObserved = (lease, active) => events.push(`${active ? 'audible' : 'silent'}:${lease.turnId}`);
  player.onPlaybackFinished = (lease) => events.push(`finished:${lease.turnId}`);
  player.onDebug = (event) => {
    if (event.startsWith('playback_output') || event.startsWith('playback_pause') || event === 'playback_paused'
      || event === 'playback_resumed' || event === 'pcm_dropped') events.push(event);
  };
  const live = () => timers.filter((timer) => !timer.cancelled);
  const fire = () => {
    for (const timer of live()) {
      if (timer.delayMs === StreamingAudioPlayer.pauseBackstopMs) continue;
      timer.cancelled = true;
      timer.callback();
    }
  };
  return { player, timers, live, events, fire, advance: (ms: number) => { now += ms; } };
}

describe('the player pauses a sounding line and resumes it', () => {
  test('a paused line is no stall: nothing finishes while paused, and the line ends only after the resume', async () => {
    const { player, events, fire, advance, live } = manualPlayer();
    await player.enqueuePcm16(encodePcm16Base64(24_000), 24_000, 'turn-1', '0');
    fakeAudio.contexts[0].currentTime = 0.3;
    advance(300);
    fire();
    expect(events).toEqual(['audible:turn-1']);

    expect(await player.pause('dictation_hold')).toBe(true);
    expect(player.paused).toBe(true);
    expect(fakeAudio.contexts[0].state).toBe('suspended');
    // The key stays down for five seconds: the wall moves, the clock does not, and nothing calls it a stall.
    advance(5_000);
    fire();
    expect(events).toEqual(['audible:turn-1', 'playback_paused']);
    expect(fakeAudio.contexts).toHaveLength(1);

    expect(await player.resume('dictation_hold')).toBe(true);
    expect(fakeAudio.contexts[0].state).toBe('running');
    // The clock watch is armed again from the resumed clock, and a healthy tick passes.
    expect(live().some((timer) => timer.delayMs === StreamingAudioPlayer.outputClockCheckMs)).toBe(true);
    fakeAudio.contexts[0].currentTime = 0.8;
    advance(500);
    fire();
    expect(events).toEqual(['audible:turn-1', 'playback_paused', 'playback_resumed']);
    // The line drains after the resume: only now is it finished.
    fakeAudio.contexts[0].sources[0].onended?.();
    expect(events).toEqual(['audible:turn-1', 'playback_paused', 'playback_resumed', 'finished:turn-1', 'silent:turn-1']);
  });

  test('the audible edge armed under a pause waits for the resume', async () => {
    const { player, events, fire, live } = manualPlayer();
    await player.enqueuePcm16(encodePcm16Base64(2_400), 24_000, 'turn-0', '0');
    fakeAudio.contexts[0].currentTime = 0.3;
    fire();
    await player.pause('dictation_hold');
    await player.enqueuePcm16(encodePcm16Base64(24_000), 24_000, 'turn-1', '0');
    // Only the backstop is waiting: the new turn's edge is not timed against the stopped clock.
    expect(live().map((timer) => timer.delayMs)).toEqual([StreamingAudioPlayer.pauseBackstopMs]);
    expect(fakeAudio.contexts[0].state).toBe('suspended');
    await player.resume('dictation_hold');
    fakeAudio.contexts[0].currentTime = 0.6;
    fire();
    expect(events.filter((event) => event.startsWith('audible'))).toEqual(['audible:turn-0', 'audible:turn-1']);
    expect(events).not.toContain('playback_output_stalled');
  });

  test('audio that arrives under a pause queues on the stopped clock: never dropped, never a held queue', async () => {
    const { player, events } = manualPlayer({ maxBufferedPlaybackSeconds: 1 });
    await player.enqueuePcm16(encodePcm16Base64(12_000), 24_000, 'turn-1', '0');
    await player.pause('dictation_hold');
    // Past the buffer bound: unpaused, this would wait for capacity the stopped clock never frees (the test would
    // time out here).
    await player.enqueuePcm16(encodePcm16Base64(12_000), 24_000, 'turn-1', '1');
    expect(fakeAudio.contexts[0].sources).toHaveLength(2);
    expect(events).not.toContain('pcm_dropped');
    expect(fakeAudio.contexts[0].state).toBe('suspended');
  });

  test('a pause nobody resumes is resumed by the backstop', async () => {
    const { player, events, live } = manualPlayer();
    await player.enqueuePcm16(encodePcm16Base64(2_400), 24_000, 'turn-1', '0');
    await player.pause('dictation_hold');
    const backstop = live().find((timer) => timer.delayMs === StreamingAudioPlayer.pauseBackstopMs)!;
    backstop.callback();
    expect(player.paused).toBe(false);
    await settle();
    expect(fakeAudio.contexts[0].state).toBe('running');
    expect(events).toContain('playback_pause_backstop');
  });

  test('a rebuilt output is not paused', async () => {
    const { player } = manualPlayer();
    await player.enqueuePcm16(encodePcm16Base64(2_400), 24_000, 'turn-1', '0');
    await player.pause('dictation_hold');
    player.resetOutput('gateway_reconnect');
    expect(player.paused).toBe(false);
    expect(await player.resume('dictation_hold')).toBe(false);
  });

  test('invalid capture timing while paused or without a context stays silent and calibrated', async () => {
    const { player } = manualPlayer();
    expect(player.getPlaybackReference(256, 24_000, Number.NaN)).toMatchObject({
      active: false, echoRisk: false, turnId: null, playbackId: null, calibrated: true,
    });
    await player.enqueuePcm16(encodePcm16Base64(24_000), 24_000, 'turn-1', '0');
    await player.pause('dictation_hold');
    // Invalid timestamp and invalid sample count while paused must NOT report echoRisk=true for older history.
    expect(player.getPlaybackReference(256, 24_000, Number.NaN)).toMatchObject({
      active: false, echoRisk: false, turnId: null, playbackId: null, calibrated: true,
    });
    expect(player.getPlaybackReference(0, 24_000, performance.now())).toMatchObject({
      active: false, echoRisk: false, turnId: null, playbackId: null, calibrated: true,
    });
    // After resume, invalid timing fails closed to echoRisk=true for the live turn.
    await player.resume('dictation_hold');
    expect(player.getPlaybackReference(256, 24_000, Number.NaN)).toMatchObject({
      active: false, echoRisk: true, turnId: 'turn-1', calibrated: false,
    });
  });

  test('future-skewed capture within displacement window preserves live history and stop clamps uncalibrated window', async () => {
    const { player } = manualPlayer({ maxBufferedPlaybackSeconds: 10 });
    await player.enqueuePcm16(encodePcm16Base64(24_000), 24_000, 'turn-live', '0');
    const ctx = fakeAudio.ctx;
    ctx.currentTime = 0.4;
    const now = ctx.currentTime * 1000;
    // +5s future query (within 15s displacement window) must NOT wipe currently-playing history at t=0.4!
    expect(player.getPlaybackReference(256, 24_000, now + 5_000)).toMatchObject({
      active: false, echoRisk: false, calibrated: true,
    });
    expect(player.getPlaybackReference(256, 24_000, now)).toMatchObject({
      active: true, turnId: 'turn-live', calibrated: true,
    });
    // Expired history is pruned BEFORE invalid-timing/displacement fail-closed checks.
    ctx.currentTime = 40;
    expect(player.getPlaybackReference(256, 24_000, Number.NaN)).toMatchObject({
      active: false, echoRisk: false, turnId: null, calibrated: false,
    });
    // Overflow history (> 256 entries) scheduled in the future creates an uncalibrated window at [50.3, ...].
    // Calling stop() at t=50 must clear that future uncalibrated window completely without leaking echoRisk.
    ctx.currentTime = 50;
    const tinyChunk = encodePcm16Base64(240); // 10 ms at 24 kHz
    for (let i = 0; i < 257; i += 1) {
      await player.enqueuePcm16(tinyChunk, 24_000, 'turn-overflow', String(i));
    }
    const overflowQueryMs = ctx.currentTime * 1000 + 305;
    expect(player.getPlaybackReference(256, 24_000, overflowQueryMs)).toMatchObject({
      active: false, echoRisk: true, calibrated: false,
    });
    player.stop();
    expect(player.getPlaybackReference(256, 24_000, overflowQueryMs)).toMatchObject({
      active: false, echoRisk: false, calibrated: true,
    });
  });
});

// ---- the Client Core: the feature and the event ----

async function bound(playbackPause: boolean) {
  let declaredFeatures: string[] = [];
  const { client, socket } = await createBoundClient({
    clientId: 'playback-pause',
    clientOptions: {
      model: 'm',
      reconnectInitialDelayMs: 0,
      reconnectJitter: () => 0,
      playbackPause,
    },
    features: ['presence', 'playback_pause'],
  });
  const events: VoiceClientEvent[] = [];
  client.onEvent((event) => { if (event.type === 'playback_pause') events.push(event); });
  declaredFeatures = client.helloWords().features;
  return { socket, events, declaredFeatures };
}

describe('the Client Core carries playback_pause', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('a skin whose player pauses declares the feature and hears both edges', async () => {
    const { socket, events, declaredFeatures } = await bound(true);
    expect(declaredFeatures).toContain(PLAYBACK_PAUSE_FEATURE);
    socket.receive({ type: 'playback_pause', state: 'paused', reason: 'dictation_hold' }); await flushHarnessTick();
    socket.receive({ type: 'playback_pause', state: 'resumed', reason: 'dictation_hold', paused_ms: 2400 }); await flushHarnessTick();
    socket.receive({ type: 'playback_pause', state: 'sideways', reason: 'dictation_hold' }); await flushHarnessTick();
    expect(events).toEqual([
      { type: 'playback_pause', paused: true, reason: 'dictation_hold' },
      { type: 'playback_pause', paused: false, reason: 'dictation_hold', pausedMs: 2400 },
    ]);
  });

  test('a skin that did not declare it neither declares nor surfaces it', async () => {
    const { socket, events, declaredFeatures } = await bound(false);
    expect(declaredFeatures).not.toContain(PLAYBACK_PAUSE_FEATURE);
    socket.receive({ type: 'playback_pause', state: 'paused', reason: 'dictation_hold' }); await flushHarnessTick();
    expect(events).toEqual([]);
  });
});
