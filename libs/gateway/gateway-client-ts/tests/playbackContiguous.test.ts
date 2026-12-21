import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { StreamingAudioPlayer } from '../src/index';
import type { PlaybackPlayoutReport } from '@voidfab/vulpine-protocol';

// the player started every PCM chunk at
// max(now + lookahead, end of the buffered audio). A chunk that found less
// than the lookahead still buffered was pushed out, and silence filled the
// difference while audio was waiting (76 of 77 gapped Glyph turns in
// seven days still held 127-297 ms). A chunk now joins the buffered end while
// more than the join floor is buffered; the lookahead applies at the start of
// a line and after a real drain.

const RATE = 24_000;
/** The gateway's PCM chunk: 2,040 samples at 24 kHz, 85 ms. */
const CHUNK_SAMPLES = 2_040;
const CHUNK_S = CHUNK_SAMPLES / RATE;

type Source = {
  buffer: { duration: number } | null;
  onended: (() => void) | null;
  startAt: number | null;
  connect: () => void;
  start: (at: number) => void;
  stop: () => void;
};

const contexts: ClockContext[] = [];

/** An output whose clock the test moves by hand; it records every start time. */
class ClockContext {
  state: 'running' | 'suspended' | 'closed' = 'running';
  currentTime = 0;
  sampleRate = RATE;
  destination = {};
  sources: Source[] = [];
  constructor() { contexts.push(this); }
  createAnalyser() {
    return { fftSize: 0, smoothingTimeConstant: 0, frequencyBinCount: 0, connect: () => {}, getByteTimeDomainData: () => {} };
  }
  createGain() { return { gain: { value: 1 }, connect: () => {} }; }
  createBuffer(_channels: number, length: number, sampleRate: number) {
    const data = new Float32Array(length);
    return { duration: length / sampleRate, sampleRate, length, getChannelData: () => data };
  }
  createBufferSource() {
    const source: Source = {
      buffer: null,
      onended: null,
      startAt: null,
      connect: () => {},
      start(at: number) { this.startAt = at; },
      stop() { this.onended?.(); },
    };
    this.sources.push(source);
    return source;
  }
  async resume() { if (this.state !== 'closed') this.state = 'running'; }
  async suspend() { this.state = 'suspended'; }
  async close() { this.state = 'closed'; }
  /** Moves the clock and ends every source whose audio is over, as the engine does. */
  advanceTo(seconds: number) {
    this.currentTime = seconds;
    for (const source of this.sources) {
      if (source.startAt !== null && source.onended && source.startAt + (source.buffer?.duration ?? 0) <= seconds) {
        const ended = source.onended;
        source.onended = null;
        ended();
      }
    }
  }
}

function pcmChunk(samples = CHUNK_SAMPLES) {
  const bytes = new Uint8Array(samples * 2);
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary);
}

let originalAudioContext: unknown;
beforeEach(() => {
  contexts.length = 0;
  originalAudioContext = globalThis.AudioContext;
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: ClockContext });
});
afterEach(() => {
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: originalAudioContext });
});

function inertTimerHandle(): ReturnType<typeof globalThis.setTimeout> {
  const handle = globalThis.setTimeout(() => {}, 0);
  globalThis.clearTimeout(handle);
  return handle;
}

function glyphPlayer() {
  // The Glyph's settings (the Mac apps): a 300 ms PCM lookahead.
  const player = new StreamingAudioPlayer({
    pcmLookaheadSeconds: 0.3,
    scheduleAudible: () => inertTimerHandle(),
    cancelScheduledAudible: () => {},
  });
  const playouts: Array<PlaybackPlayoutReport | undefined> = [];
  player.onPlaybackFinished = (_lease, playout) => playouts.push(playout);
  return { player, playouts };
}

/** Feeds one chunk at `arrival` seconds on the output clock; returns its start time. */
async function feed(player: StreamingAudioPlayer, arrival: number, turnId: string, index: number) {
  const ctx = contexts[0];
  if (ctx) ctx.advanceTo(arrival);
  await player.enqueuePcm16(pcmChunk(), RATE, turnId, String(index));
  const source = contexts[0]!.sources.at(-1)!;
  return source.startAt!;
}

/** Silence between consecutive chunks of the output's schedule, seconds (only gaps of 1 ms or more). */
function insertedGaps() {
  const starts = contexts[0]!.sources.map((source) => [source.startAt!, source.buffer!.duration] as const);
  const gaps: number[] = [];
  for (let index = 1; index < starts.length; index += 1) {
    const [previousStart, previousDuration] = starts[index - 1]!;
    const gap = starts[index]![0] - (previousStart + previousDuration);
    if (gap >= 0.001) gaps.push(gap);
  }
  return gaps;
}

describe('a late chunk joins the buffered audio instead of inserting silence', () => {
  test('a stall that leaves 200 ms buffered inserts no gap (before: one 100 ms gap)', async () => {
    const { player } = glyphPlayer();
    // Four chunks on the 85 ms cadence: the first waits the 300 ms lookahead,
    // the rest join it, and 385 ms is buffered after the fourth (it ends at 0.64 s).
    const cadence = [0, CHUNK_S, 2 * CHUNK_S, 3 * CHUNK_S];
    for (const [index, arrival] of cadence.entries()) await feed(player, arrival, 'turn-1', index);
    // The stream stalls: the fifth chunk comes 185 ms after the fourth instead
    // of 85 ms, and finds 200 ms still buffered. Before it started at
    // now + 300 ms: one 100 ms gap with 200 ms of audio waiting.
    const stallArrival = 3 * CHUNK_S + 0.185;
    const fifth = await feed(player, stallArrival, 'turn-1', 4);
    expect(fifth).toBeCloseTo(0.3 + 4 * CHUNK_S, 9);
    // The stream resumes on its cadence.
    for (let index = 5; index < 9; index += 1) await feed(player, stallArrival + (index - 4) * CHUNK_S, 'turn-1', index);
    expect(insertedGaps()).toEqual([]);
  });

  test('the first chunk of a line still waits the lookahead (first audio unchanged)', async () => {
    const { player } = glyphPlayer();
    const first = await feed(player, 0, 'turn-1', 0);
    expect(first).toBeCloseTo(0.3, 9);
    // A second line, long after the first one ended (a natural drain: every source ended).
    const second = await feed(player, 5, 'turn-2', 0);
    expect(second).toBeCloseTo(5.3, 9);
  });

  test('a real drain re-buffers shorter (150 ms) than line start, and a buffer at the join floor counts as drained', async () => {
    const { player } = glyphPlayer();
    await feed(player, 0, 'turn-1', 0); // plays 0.300 .. 0.385
    // The buffer ran dry before the next chunk came (its source has not reported its end yet).
    const contexts0 = contexts[0]!;
    contexts0.currentTime = 0.4;
    await player.enqueuePcm16(pcmChunk(), RATE, 'turn-1', '1');
    expect(contexts0.sources.at(-1)!.startAt).toBeCloseTo(0.4 + 0.15, 9);
    // 10 ms left (under the 20 ms floor): not joined, the shorter drain re-buffer applies.
    const secondEnd = 0.4 + 0.15 + CHUNK_S;
    contexts0.currentTime = secondEnd - 0.01;
    await player.enqueuePcm16(pcmChunk(), RATE, 'turn-1', '2');
    expect(contexts0.sources.at(-1)!.startAt).toBeCloseTo(secondEnd - 0.01 + 0.15, 9);
    // 30 ms left (over the floor): joined.
    const end = contexts0.sources.at(-1)!.startAt! + CHUNK_S;
    contexts0.currentTime = end - 0.03;
    await player.enqueuePcm16(pcmChunk(), RATE, 'turn-1', '3');
    expect(contexts0.sources.at(-1)!.startAt).toBeCloseTo(end, 9);
    expect(StreamingAudioPlayer.joinFloorSeconds).toBe(0.02);
    expect(StreamingAudioPlayer.drainLookaheadSeconds).toBe(0.15);
  });

  test('a mid-turn drain after onended also re-buffers 150 ms and counts in playout, while a new turn keeps full lookahead', async () => {
    const { player, playouts } = glyphPlayer();
    const first = await feed(player, 0, 'turn-1', 0); // plays 0.300 .. 0.385
    expect(first).toBeCloseTo(0.3, 9);
    // Clock advances past 0.385 so source.onended fires before chunk 1 arrives at 0.450.
    const afterDrain = await feed(player, 0.45, 'turn-1', 1);
    expect(afterDrain).toBeCloseTo(0.6, 9); // 0.45 + 0.15 (not 0.45 + 0.30)
    // Chunk 2 arrives with audio still buffered and joins seamlessly.
    const joined = await feed(player, 0.5, 'turn-1', 2);
    expect(joined).toBeCloseTo(0.6 + CHUNK_S, 9);
    contexts[0]!.advanceTo(2);
    // 65 ms dry + 150 ms re-buffer = 215 ms gap, counted as 1 real drain.
    expect(playouts.at(-1)).toMatchObject({ chunks: 3, gaps: 1, drains: 1, gap_ms: 215, max_gap_ms: 215, min_buffer_ahead_ms: 0 });
    // A new turn after the natural end still waits the full 300 ms line-start lookahead.
    const nextLine = await feed(player, 3, 'turn-2', 0);
    expect(nextLine).toBeCloseTo(3.3, 9);
  });

  test('drain re-buffer never exceeds pcmLookaheadSeconds and caps longer defaults like Vigil 750 ms', async () => {
    const vigil = new StreamingAudioPlayer({
      scheduleAudible: () => inertTimerHandle(),
      cancelScheduledAudible: () => {},
    });
    expect(await feed(vigil, 0, 'turn-v', 0)).toBeCloseTo(0.75, 9);
    expect(await feed(vigil, 1.0, 'turn-v', 1)).toBeCloseTo(1.15, 9);
    vigil.close();

    contexts.length = 0;
    const tight = new StreamingAudioPlayer({
      pcmLookaheadSeconds: 0.1,
      scheduleAudible: () => inertTimerHandle(),
      cancelScheduledAudible: () => {},
    });
    expect(await feed(tight, 0, 'turn-t', 0)).toBeCloseTo(0.1, 9);
    expect(await feed(tight, 0.5, 'turn-t', 1)).toBeCloseTo(0.6, 9);
    tight.close();
  });

  test('the playout report counts real drains apart from inserted gaps', async () => {
    const { player, playouts } = glyphPlayer();
    // turn-1: a stall with audio buffered (joined, no gap), then a drain.
    for (let index = 0; index < 4; index += 1) await feed(player, index * CHUNK_S, 'turn-1', index);
    await feed(player, 3 * CHUNK_S + 0.185, 'turn-1', 4); // 200 ms buffered: joined
    const ctx = contexts[0]!;
    const end = ctx.sources.at(-1)!.startAt! + CHUNK_S;
    ctx.currentTime = end + 0.05; // dry for 50 ms; the sources' ends are not reported yet
    await player.enqueuePcm16(pcmChunk(), RATE, 'turn-1', '5');
    player.stop();
    const report = playouts.at(-1)!;
    // One gap, and it was a drain: 50 ms dry + the 150 ms drain re-buffer.
    expect(report).toMatchObject({ chunks: 6, gaps: 1, drains: 1, gap_ms: 200, max_gap_ms: 200, min_buffer_ahead_ms: 0 });
  });

  test('a turn with only late chunks and audio still buffered reports no gap and no drain', async () => {
    const { player, playouts } = glyphPlayer();
    let arrival = 0;
    for (let index = 0; index < 12; index += 1) {
      await feed(player, arrival, 'turn-1', index);
      // A server at ~0.9x real time: every chunk comes 95 ms after the last.
      arrival += 0.095;
    }
    contexts[0]!.advanceTo(10);
    const report = playouts.at(-1)!;
    expect(report).toMatchObject({ chunks: 12, gaps: 0, gap_ms: 0, drains: 0 });
    expect(report.min_buffer_ahead_ms).toBeGreaterThan(150);
    expect(insertedGaps()).toEqual([]);
  });

  test('a paused output still queues a chunk at the end of the buffered audio', async () => {
    const { player } = glyphPlayer();
    await feed(player, 0, 'turn-1', 0);
    await feed(player, CHUNK_S, 'turn-1', 1);
    await player.pause();
    // The clock is stopped; what is still on the wire queues behind what is buffered.
    await player.enqueuePcm16(pcmChunk(), RATE, 'turn-1', '2');
    expect(contexts[0]!.sources.at(-1)!.startAt).toBeCloseTo(0.3 + 2 * CHUNK_S, 9);
    expect(insertedGaps()).toEqual([]);
  });
});
