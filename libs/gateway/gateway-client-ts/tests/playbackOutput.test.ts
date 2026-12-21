import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  AUDIO_CONTEXT_RETIRE_BOUND_MS,
  StreamingAudioPlayer,
  type PlaybackOutputStall,
  type PlaybackPlayoutReport,
} from '../src/index';

function inertTimerHandle(): ReturnType<typeof globalThis.setTimeout> {
  const handle = globalThis.setTimeout(() => {}, 0);
  globalThis.clearTimeout(handle);
  return handle;
}

// Glyph's voice went silent after the second gateway bounce
// while the player kept reporting play_observed / play_finished. The player
// kept ONE AudioContext for the app's life and trusted a timer for the
// audible edge, so a dead output stack looked exactly like a live one.
// "Audible" here means: a buffer source was started on a context that is
// still open and whose clock is moving.

type FakeSource = {
  buffer: unknown;
  onended: (() => void) | null;
  started: boolean;
  context: FakePlaybackContext;
  connect: () => void;
  start: (at: number) => void;
  stop: () => void;
};

const contexts: FakePlaybackContext[] = [];

class FakePlaybackContext {
  state: 'running' | 'suspended' | 'closed' | 'interrupted' = 'running';
  currentTime = 0;
  sampleRate = 24_000;
  destination = {};
  sources: FakeSource[] = [];
  resumeWorks = true;
  /** While set, resume() waits on it (WebKit holds an interrupted output's
   * resume until the device returns, which may be never). */
  resumeGate: Promise<void> | null = null;
  /** While set, close() waits on it instead of settling immediately. */
  closeGate: Promise<void> | null = null;
  constructor() { contexts.push(this); }
  createAnalyser() {
    return {
      fftSize: 0,
      smoothingTimeConstant: 0,
      frequencyBinCount: 0,
      connect: () => {},
      getByteTimeDomainData: () => {},
    };
  }
  createBuffer(_channels: number, length: number, sampleRate: number) {
    const data = new Float32Array(length);
    return { duration: length / sampleRate, sampleRate, length, getChannelData: () => data };
  }
  createBufferSource() {
    const source: FakeSource = {
      buffer: null,
      onended: null,
      started: false,
      context: this,
      connect: () => {},
      start() { this.started = true; },
      stop() { this.onended?.(); },
    };
    this.sources.push(source);
    return source;
  }
  async resume() {
    if (this.resumeGate) await this.resumeGate;
    if (this.resumeWorks && this.state !== 'closed') this.state = 'running';
  }
  async close() {
    if (this.closeGate) await this.closeGate;
    this.state = 'closed';
  }
}

function pcmChunk(samples = 2400) {
  const bytes = new Uint8Array(samples * 2);
  for (let i = 0; i < samples; i += 1) bytes[i * 2 + 1] = 0x10;
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

function audibleOn(context: FakePlaybackContext) {
  return context.state !== 'closed' && context.sources.some((source) => source.started);
}

function openContexts() {
  return contexts.filter((context) => context.state !== 'closed');
}

let originalAudioContext: unknown;
beforeEach(() => {
  contexts.length = 0;
  originalAudioContext = globalThis.AudioContext;
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: FakePlaybackContext });
});
afterEach(() => {
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: originalAudioContext });
});

describe('playback output survives reconnects', () => {
  test('resetOutput closes the output context and the next reply plays on a fresh one', async () => {
    const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    expect(contexts).toHaveLength(1);
    expect(audibleOn(contexts[0])).toBe(true);

    player.resetOutput('gateway_reconnect');
    expect(contexts[0].state).toBe('closed');

    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-2', '0');
    expect(contexts).toHaveLength(2);
    expect(audibleOn(contexts[1])).toBe(true);
  });

  test('five reconnects keep exactly one open output and every reply is audible', async () => {
    const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
    for (let bounce = 0; bounce < 5; bounce += 1) {
      await player.enqueuePcm16(pcmChunk(), 24_000, `turn-${bounce}`, '0');
      const live = openContexts();
      expect(live).toHaveLength(1);
      expect(audibleOn(live[0])).toBe(true);
      player.resetOutput('gateway_reconnect');
    }
    expect(openContexts()).toHaveLength(0);
  });

  test('a closed or interrupted output is rebuilt before the next chunk is scheduled', async () => {
    const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    contexts[0].state = 'interrupted';
    contexts[0].resumeWorks = false;
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-2', '0');
    expect(contexts).toHaveLength(2);
    expect(contexts[0].state).toBe('closed');
    expect(audibleOn(contexts[1])).toBe(true);

    contexts[1].state = 'closed';
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-3', '0');
    expect(contexts).toHaveLength(3);
    expect(audibleOn(contexts[2])).toBe(true);
  });

  test('a frozen output clock is not reported audible, finishes the lease and rebuilds the output', async () => {
    const timers: Array<() => void> = [];
    const player = new StreamingAudioPlayer({
      pcmLookaheadSeconds: 0.3,
      scheduleAudible: (callback) => {
        timers.push(callback);
        return inertTimerHandle();
      },
      cancelScheduledAudible: () => {},
    });
    const events: string[] = [];
    player.onPlaybackObserved = (lease, active) => events.push(`${active ? 'audible' : 'silent'}:${lease.turnId}`);
    player.onPlaybackFinished = (lease) => events.push(`finished:${lease.turnId}`);
    player.onDebug = (event) => { if (event.startsWith('playback_output')) events.push(event); };

    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    // The start time arrives on the wall clock, but the output clock never
    // moved: CoreAudio stopped pulling the context.
    for (const fire of timers.splice(0)) fire();
    expect(events).toEqual(['playback_output_stalled', 'finished:turn-1', 'playback_output_rebuilt']);
    expect(contexts[0].state).toBe('closed');

    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-2', '0');
    expect(contexts).toHaveLength(2);
    expect(audibleOn(contexts[1])).toBe(true);
  });

  test('a moving output clock still raises the audible edge', async () => {
    const timers: Array<() => void> = [];
    const player = new StreamingAudioPlayer({
      pcmLookaheadSeconds: 0.3,
      scheduleAudible: (callback) => {
        timers.push(callback);
        return inertTimerHandle();
      },
      cancelScheduledAudible: () => {},
    });
    const events: string[] = [];
    player.onPlaybackObserved = (lease, active) => events.push(`${active ? 'audible' : 'silent'}:${lease.turnId}`);
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    contexts[0].currentTime = 0.3;
    for (const fire of timers.splice(0)) fire();
    expect(events).toEqual(['audible:turn-1']);
    expect(contexts).toHaveLength(1);
  });

  function manualPlayer(start = 0) {
    const timers: Array<{ callback: () => void; delayMs: number }> = [];
    let now = start;
    const player = new StreamingAudioPlayer({
      pcmLookaheadSeconds: 0.3,
      scheduleAudible: (callback, delayMs) => {
        timers.push({ callback, delayMs });
        return inertTimerHandle();
      },
      cancelScheduledAudible: () => {},
      now: () => now,
    });
    const events: string[] = [];
    const playouts: Array<PlaybackPlayoutReport | undefined> = [];
    const stalls: Array<{ turnId: string } & PlaybackOutputStall> = [];
    player.onPlaybackObserved = (lease, active) => events.push(`${active ? 'audible' : 'silent'}:${lease.turnId}`);
    player.onPlaybackFinished = (lease, playout) => { events.push(`finished:${lease.turnId}`); playouts.push(playout); };
    player.onOutputStalled = (lease, stall) => { stalls.push({ turnId: lease.turnId, ...stall }); };
    player.onDebug = (event) => { if (event.startsWith('playback_output')) events.push(event); };
    const fire = () => { for (const timer of timers.splice(0)) timer.callback(); };
    return { player, timers, events, playouts, stalls, fire, advance: (ms: number) => { now += ms; } };
  }

  test('a first-edge stall reaches the finish playout and the stall subscriber', async () => {
    const { player, playouts, stalls, fire } = manualPlayer();
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    fire();
    expect(stalls).toEqual([{ turnId: 'turn-1', edge: 'first_edge', lag_ms: 300, context_state: 'running' }]);
    expect(playouts).toHaveLength(1);
    expect(playouts[0]?.output_stalled).toEqual({
      edge: 'first_edge', lag_ms: 300, context_state: 'running',
    });
  });

  test('a clock that freezes mid reply is caught by the periodic check', async () => {
    const { player, timers, events, playouts, stalls, fire, advance } = manualPlayer();
    await player.enqueuePcm16(pcmChunk(24_000), 24_000, 'turn-1', '0');
    contexts[0].currentTime = 0.3;
    advance(300);
    fire();
    expect(events).toEqual(['audible:turn-1']);
    // The first edge armed the clock watch.
    expect(timers).toHaveLength(1);
    expect(timers[0].delayMs).toBe(StreamingAudioPlayer.outputClockCheckMs);
    // A healthy tick: the clock moved with the wall; the watch re-arms.
    contexts[0].currentTime = 0.8;
    advance(500);
    fire();
    expect(events).toEqual(['audible:turn-1']);
    expect(timers).toHaveLength(1);
    // Then the output freezes: the wall moves, the clock does not.
    advance(500);
    fire();
    expect(events).toEqual([
      'audible:turn-1',
      'playback_output_stalled',
      'silent:turn-1',
      'finished:turn-1',
      'playback_output_rebuilt',
    ]);
    expect(stalls).toEqual([{ turnId: 'turn-1', edge: 'mid_reply', lag_ms: 500, context_state: 'running' }]);
    expect(playouts[0]?.output_stalled?.edge).toBe('mid_reply');
    expect(contexts[0].state).toBe('closed');
    expect(timers).toHaveLength(0);
  });

  test('a suspended context mid reply is a stall even when no time passed', async () => {
    const { player, events, stalls, fire, advance } = manualPlayer();
    await player.enqueuePcm16(pcmChunk(24_000), 24_000, 'turn-1', '0');
    contexts[0].currentTime = 0.3;
    advance(300);
    fire();
    contexts[0].state = 'suspended';
    fire();
    expect(events).toContain('playback_output_stalled');
    expect(stalls[0]?.context_state).toBe('suspended');
  });

  test('the clock watch stops when the reply drains', async () => {
    const { player, timers, events, fire, advance } = manualPlayer();
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    contexts[0].currentTime = 0.3;
    advance(300);
    fire();
    contexts[0].sources[0].onended?.();
    advance(5_000);
    fire();
    expect(events).toEqual(['audible:turn-1', 'finished:turn-1', 'silent:turn-1']);
    expect(timers).toHaveLength(0);
  });

  // (2026-10-04): the hand-off between a retired output and
  // the enqueue waiting on it.
  test('an output retired while an enqueue waits on its resume does not throw; the chunk plays on a fresh one', async () => {
    const { player, events, fire, advance } = manualPlayer();
    await player.enqueuePcm16(pcmChunk(24_000), 24_000, 'turn-1', '0');
    contexts[0].currentTime = 0.3;
    advance(300);
    fire();
    expect(events).toEqual(['audible:turn-1']);
    // The engine suspends the output mid reply; the next chunk waits on resume().
    let release!: () => void;
    contexts[0].state = 'suspended';
    contexts[0].resumeGate = new Promise<void>((resolve) => { release = resolve; });
    const next = player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '1');
    await Promise.resolve();
    // The clock watch sees the suspended output and rebuilds it under the waiting enqueue.
    fire();
    expect(events).toContain('playback_output_stalled');
    expect(contexts[0].state).toBe('closed');
    release();
    // Before the fix this rejected (`this.ctx` was gone) and the Client Core
    // retired the gateway connection over it: one more reconnect.
    await expect(next).resolves.toBeDefined();
    expect(contexts).toHaveLength(2);
    expect(audibleOn(contexts[1])).toBe(true);
  });

  test('an interrupted output whose resume never settles is rebuilt, not waited on forever', async () => {
    // The audible-edge timers are held so only the enqueue's own wait is under test.
    const player = new StreamingAudioPlayer({
      pcmLookaheadSeconds: 0,
      resumeTimeoutMs: 5,
      scheduleAudible: () => inertTimerHandle(),
      cancelScheduledAudible: () => {},
    });
    const debug: string[] = [];
    player.onDebug = (event) => { if (event.startsWith('playback_output')) debug.push(event); };
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    contexts[0].state = 'interrupted';
    contexts[0].resumeGate = new Promise<void>(() => {});
    const next = player.enqueuePcm16(pcmChunk(), 24_000, 'turn-2', '0');
    await next;
    expect(debug).toContain('playback_output_unresumable');
    expect(contexts).toHaveLength(2);
    expect(audibleOn(contexts[1])).toBe(true);
  });

  test('a stale enqueue from before a reconnect never retires the successor output', async () => {
    const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0, resumeTimeoutMs: 1_000 });
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    let release!: () => void;
    contexts[0].state = 'interrupted';
    contexts[0].resumeGate = new Promise<void>((resolve) => { release = resolve; });
    contexts[0].resumeWorks = false;
    const stale = player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '1');
    await Promise.resolve();
    // The gateway bounces: the output is rebuilt and the next session speaks.
    player.resetOutput('gateway_disconnected');
    const successor = player.enqueuePcm16(pcmChunk(), 24_000, 'turn-2', '0');
    await successor;
    expect(contexts).toHaveLength(2);
    // The successor output is momentarily not running when the stale resume settles.
    contexts[1].state = 'suspended';
    release();
    await stale;
    expect(contexts[1].state).toBe('suspended');
    expect(contexts).toHaveLength(2);
    expect(contexts[1].sources.some((source) => source.started)).toBe(true);
  });

  test('close releases the output context for good', async () => {
    const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    player.close();
    expect(openContexts()).toHaveLength(0);
  });

  test('a permanently hung output close does not poison subsequent output rebuilds', async () => {
    const debug: string[] = [];
    const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
    player.onDebug = (event) => { if (event === 'playback_output_retire_slow') debug.push(event); };

    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    // Context 0 close() hangs forever.
    contexts[0].closeGate = new Promise<void>(() => {});
    player.resetOutput('hung_close');

    // First rebuild waits the single bound, logs playback_output_retire_slow once, and evicts the hung entry.
    const startedAt = performance.now();
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-2', '0');
    expect(performance.now() - startedAt).toBeGreaterThanOrEqual(AUDIO_CONTEXT_RETIRE_BOUND_MS - 10);
    expect(debug).toEqual(['playback_output_retire_slow']);

    // Later rebuilds with fast closes must not stall or log playback_output_retire_slow again.
    player.resetOutput('fast_close_1');
    const secondAt = performance.now();
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-3', '0');
    expect(performance.now() - secondAt).toBeLessThan(100);
    expect(debug).toEqual(['playback_output_retire_slow']);

    player.resetOutput('fast_close_2');
    const thirdAt = performance.now();
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-4', '0');
    expect(performance.now() - thirdAt).toBeLessThan(100);
    expect(debug).toEqual(['playback_output_retire_slow']);
    player.close();
  });
});
