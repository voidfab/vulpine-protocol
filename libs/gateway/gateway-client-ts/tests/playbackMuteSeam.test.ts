import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { StreamingAudioPlayer } from '../src/index';

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// the machine ear's RED seam. The testbed's Glyph can mute
// its player so the output renders silence while its clock runs; the
// receipts (play_observed) must still fire, which is exactly the bug shape the
// ear exists to catch. The default player routes straight to the destination.

type Node = { name: string; gain?: { value: number }; links: Node[]; connect: (to: Node) => void };

function node(name: string, extra: Partial<Node> = {}): Node {
  const n: Node = { name, links: [], connect: (to: Node) => { n.links.push(to); }, ...extra };
  return n;
}

const contexts: FakeContext[] = [];

class FakeContext {
  state: 'running' | 'closed' = 'running';
  currentTime = 0;
  sampleRate = 24_000;
  destination = node('destination');
  gains: Node[] = [];
  analysers: Node[] = [];
  constructor() { contexts.push(this); }
  createAnalyser() {
    const a = /* SAFETY: test fixture narrows runtime value to asserted type */ node('analyser', {}) as Node & JsonRecord;
    Object.assign(a, { fftSize: 0, smoothingTimeConstant: 0, frequencyBinCount: 0, getByteTimeDomainData: () => {} });
    this.analysers.push(a);
    return a;
  }
  createGain() {
    const g = node('gain', { gain: { value: 1 } });
    this.gains.push(g);
    return g;
  }
  createBuffer(_channels: number, length: number, sampleRate: number) {
    const data = new Float32Array(length);
    return { duration: length / sampleRate, sampleRate, length, getChannelData: () => data };
  }
  createBufferSource() {
    return { buffer: null, onended: null, connect: () => {}, start() {}, stop() {} };
  }
  async resume() {}
  async close() { this.state = 'closed'; }
}

/** The node the mouth analyser (the last analyser) feeds, then what that feeds. */
function pathToDestination(ctx: FakeContext): string[] {
  const names: string[] = [];
  let at: Node | undefined = ctx.analysers[ctx.analysers.length - 1];
  for (let hops = 0; at && hops < 4; hops += 1) {
    const next: Node | undefined = at.links[0];
    if (!next) break;
    names.push(next.gain ? `gain(${next.gain.value})` : next.name);
    at = next;
  }
  return names;
}

function pcmChunk(samples = 2400) {
  let binary = '';
  for (let i = 0; i < samples; i += 1) binary += String.fromCharCode(0, 0x10);
  return btoa(binary);
}

function timedPlayer() {
  const timers: Array<() => void> = [];
  const player = new StreamingAudioPlayer({
    pcmLookaheadSeconds: 0.3,
    scheduleAudible: (callback) => {
      timers.push(callback);
      // A real (empty) handle; the test fires `callback` itself.
      return globalThis.setTimeout(() => {}, 0);
    },
    cancelScheduledAudible: () => {},
  });
  const events: string[] = [];
  player.onPlaybackObserved = (lease, active) => events.push(`${active ? 'audible' : 'silent'}:${lease.turnId}`);
  return { player, timers, events };
}

let original: unknown;
beforeEach(() => {
  contexts.length = 0;
  original = globalThis.AudioContext;
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: FakeContext });
});
afterEach(() => {
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: original });
});

describe('the machine ear RED seam', () => {
  test('by default the played path ends at the destination, with no gain node', async () => {
    const { player } = timedPlayer();
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    expect(contexts).toHaveLength(1);
    expect(contexts[0].gains).toHaveLength(0);
    expect(pathToDestination(contexts[0])).toEqual(['destination']);
  });

  test('muted: the path runs through a zero gain, and play_observed still fires on a moving clock', async () => {
    const { player, timers, events } = timedPlayer();
    player.setOutputMutedForTest(true);
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    expect(pathToDestination(contexts[0])).toEqual(['gain(0)', 'destination']);
    contexts[0].currentTime = 0.3;
    for (const fire of timers.splice(0)) fire();
    expect(events).toEqual(['audible:turn-1']);
  });

  test('muting a live output retires it, so the next output is built muted', async () => {
    const { player } = timedPlayer();
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-1', '0');
    player.setOutputMutedForTest(true);
    expect(contexts[0].state).toBe('closed');
    await player.enqueuePcm16(pcmChunk(), 24_000, 'turn-2', '0');
    expect(contexts).toHaveLength(2);
    expect(pathToDestination(contexts[1])).toEqual(['gain(0)', 'destination']);
    player.setOutputMutedForTest(true);
    expect(contexts[1].state).toBe('running');
  });
});
