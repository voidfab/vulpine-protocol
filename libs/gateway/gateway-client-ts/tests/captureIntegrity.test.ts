import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import { MicrophonePcmStreamer, type MicrophoneCaptureFault } from '../src/index';

// capture integrity: a capture that dies (the track ends when the
// device goes away, or a dead route delivers exact zeros forever after an
// output-route change) is an error the owner can act on, not silence that
// streams on as if the room were quiet.

type Listener = () => void;

class FakeTrack {
  listeners = new Map<string, Listener[]>();
  stopped = false;
  readyState: MediaStreamTrackState = 'live';
  getSettings() { return { channelCount: 1 }; }
  stop() { this.stopped = true; }
  addEventListener(type: string, listener: Listener) {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), listener]);
  }
  removeEventListener(type: string, listener: Listener) {
    this.listeners.set(type, (this.listeners.get(type) ?? []).filter((entry) => entry !== listener));
  }
  fire(type: string) { for (const listener of this.listeners.get(type) ?? []) listener(); }
}

let worklets: FakeAudioWorkletNode[] = [];
let contextsBuilt: FakeAudioContext[] = [];
let nextContextState: AudioContextState = 'running';
let onResumeHook: (() => void) | null = null;
let onAddModuleHook: (() => void) | null = null;
let onSplitterConnectHook: (() => void) | null = null;
let gumCalls = 0;

class FakeAudioWorkletNode {
  port = { onmessage: /* SAFETY: test fixture narrows runtime value to asserted type */ null as ((event: MessageEvent) => void) | null };
  constructor() { worklets.push(this); }
  connect() {}
  disconnect() {}
  /** Delivered in render-quantum-sized blocks, as a real worklet does. */
  post(samples: Float32Array, captureEndTime = 0) {
    for (let offset = 0; offset < samples.length; offset += 128) {
      const block = samples.subarray(offset, offset + 128);
      this.port.onmessage?.(/* SAFETY: test fixture narrows runtime value to asserted type */ { data: { samples: block, captureEndTime } } as MessageEvent);
    }
  }
}

class FakeAudioContext {
  state: AudioContextState = nextContextState;
  destination = {};
  currentTime = 0;
  closed = false;
  audioWorklet = {
    addModule: async () => {
      onAddModuleHook?.();
    },
  };
  constructor() { contextsBuilt.push(this); }
  async resume() {
    onResumeHook?.();
    this.state = 'running';
  }
  createAnalyser() {
    return {
      channelCount: 1, channelCountMode: 'explicit', channelInterpretation: 'discrete',
      fftSize: 0, frequencyBinCount: 0, smoothingTimeConstant: 0,
      connect: () => {}, disconnect: () => {}, getByteFrequencyData: () => {},
    };
  }
  createMediaStreamSource() { return { channelInterpretation: 'speakers', connect: () => {}, disconnect: () => {} }; }
  createChannelSplitter() {
    return {
      connect: () => { onSplitterConnectHook?.(); },
      disconnect: () => {},
    };
  }
  createGain() { return { gain: { value: 0 }, connect: () => {} }; }
  async close() { this.closed = true; this.state = 'closed'; }
}

const originals = {
  navigator: globalThis.navigator,
  AudioContext: globalThis.AudioContext,
  AudioWorkletNode: globalThis.AudioWorkletNode,
};
let track: FakeTrack;

beforeEach(() => {
  worklets = [];
  contextsBuilt = [];
  nextContextState = 'running';
  onResumeHook = null;
  onAddModuleHook = null;
  onSplitterConnectHook = null;
  gumCalls = 0;
  track = new FakeTrack();
  const stream = { getAudioTracks: () => [track], getTracks: () => [track] };
  Object.defineProperty(globalThis, 'navigator', {
    configurable: true,
    value: { mediaDevices: { getUserMedia: async () => { gumCalls += 1; return stream; } } },
  });
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: FakeAudioContext });
  Object.defineProperty(globalThis, 'AudioWorkletNode', { configurable: true, value: FakeAudioWorkletNode });
});

afterEach(() => {
  Object.defineProperty(globalThis, 'navigator', { configurable: true, value: originals.navigator });
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: originals.AudioContext });
  Object.defineProperty(globalThis, 'AudioWorkletNode', { configurable: true, value: originals.AudioWorkletNode });
});

function zeros(seconds: number, sampleRate = 24_000) {
  return new Float32Array(Math.round(seconds * sampleRate));
}

describe('MicrophonePcmStreamer capture integrity', () => {

  test('level observer stop cannot emit a frame or access the retired context', async () => {
    const streamer = new MicrophonePcmStreamer({ rawCapture: true, sendChunkSamples: 128 });
    let frames = 0;
    streamer.onAudioFrame(() => { frames += 1; });
    streamer.onLevel(() => streamer.stop());
    expect(await streamer.start()).toBe(true);
    expect(() => worklets[0].post(new Float32Array(128).fill(0.1))).not.toThrow();
    expect(frames).toBe(0);
    streamer.stop();
  });

  test('fault retirement cannot emit another level or frame from the old worklet', async () => {
    const streamer = new MicrophonePcmStreamer({ rawCapture: true, sendChunkSamples: 128 });
    const faults: MicrophoneCaptureFault[] = [];
    let levels = 0;
    let frames = 0;
    streamer.onLevel(() => { levels += 1; });
    streamer.onAudioFrame(() => { frames += 1; });
    streamer.onCaptureFault((fault) => { faults.push(fault); streamer.stop(); });
    expect(await streamer.start()).toBe(true);
    worklets[0].post(zeros(8 - 128 / 24_000));
    const before = { levels, frames };
    expect(() => worklets[0].post(new Float32Array(128))).not.toThrow();
    expect(faults).toEqual([{ kind: 'exact_zero', zeroSeconds: 8 }]);
    expect({ levels, frames }).toEqual(before);
    expect(await streamer.start()).toBe(true);
    worklets[1].post(Float32Array.of(0.1));
    streamer.stop();
  });

  test('a status observer retiring the physical owner cannot deliver its late fault to the successor', async () => {
    const streamer = new MicrophonePcmStreamer({ rawCapture: true });
    const faults: MicrophoneCaptureFault[] = [];
    let successor: Promise<boolean> | undefined;
    streamer.onCaptureFault((fault) => faults.push(fault));
    streamer.onStatus((status) => {
      if (status.startsWith('microphone capture fault:')) {
        streamer.stop();
        successor = streamer.start();
      }
    });
    expect(await streamer.start()).toBe(true);
    const stale = track.listeners.get('ended')![0];
    track.fire('ended');
    expect(await successor).toBe(true);
    stale();
    expect(faults).toEqual([]);
    streamer.onStatus(() => {});
    track.fire('ended');
    expect(faults).toEqual([{ kind: 'track_ended' }]);
    streamer.stop();
  });

  test('an ended track is a capture fault, raised once', async () => {
    const faults: MicrophoneCaptureFault[] = [];
    const streamer = new MicrophonePcmStreamer({ rawCapture: true });
    streamer.onCaptureFault((fault) => faults.push(fault));
    expect(await streamer.start()).toBe(true);
    track.fire('ended');
    track.fire('ended');
    expect(faults).toEqual([{ kind: 'track_ended' }]);
    streamer.stop();
  });

  test('a raw capture that delivers exact zeros past the window is a fault; any signal resets the run', async () => {
    const faults: MicrophoneCaptureFault[] = [];
    const streamer = new MicrophonePcmStreamer({ rawCapture: true, deadCaptureZeroSeconds: 2 });
    streamer.onCaptureFault((fault) => faults.push(fault));
    expect(await streamer.start()).toBe(true);
    const worklet = worklets[0];
    worklet.post(zeros(1.5));
    worklet.post(Float32Array.of(0.0001));
    worklet.post(zeros(1.5));
    expect(faults).toEqual([]);
    worklet.post(zeros(0.6));
    worklet.post(zeros(3));
    expect(faults).toEqual([{ kind: 'exact_zero', zeroSeconds: 2 }]);
    streamer.stop();
  });

  test('processed capture (voice processing on) never trips the exact-zero check by default', async () => {
    const faults: MicrophoneCaptureFault[] = [];
    const streamer = new MicrophonePcmStreamer();
    streamer.onCaptureFault((fault) => faults.push(fault));
    expect(await streamer.start()).toBe(true);
    worklets[0].post(zeros(30));
    expect(faults).toEqual([]);
    streamer.stop();
  });

  test('a stopped capture raises nothing and unhooks the track', async () => {
    const faults: MicrophoneCaptureFault[] = [];
    const streamer = new MicrophonePcmStreamer({ rawCapture: true, deadCaptureZeroSeconds: 1 });
    streamer.onCaptureFault((fault) => faults.push(fault));
    expect(await streamer.start()).toBe(true);
    const worklet = worklets[0];
    streamer.stop();
    track.fire('ended');
    worklet.post(zeros(5));
    expect(faults).toEqual([]);
    expect(track.listeners.get('ended') ?? []).toEqual([]);
  });

  test('a fresh start re-arms the check', async () => {
    const faults: MicrophoneCaptureFault[] = [];
    const streamer = new MicrophonePcmStreamer({ rawCapture: true });
    streamer.onCaptureFault((fault) => faults.push(fault));
    expect(await streamer.start()).toBe(true);
    track.fire('ended');
    streamer.stop();
    expect(await streamer.start()).toBe(true);
    track.fire('ended');
    expect(faults.map((fault) => fault.kind)).toEqual(['track_ended', 'track_ended']);
    streamer.stop();
  });

  test('fails closed when getUserMedia resolves with an already-ended audio track', async () => {
    const statuses: string[] = [];
    const faults: MicrophoneCaptureFault[] = [];
    track.readyState = 'ended';
    const streamer = new MicrophonePcmStreamer({ rawCapture: true });
    streamer.onStatus((status) => statuses.push(status));
    streamer.onCaptureFault((fault) => faults.push(fault));
    await expect(streamer.start()).rejects.toThrow('microphone audio track ended before capture started');
    expect(track.stopped).toBe(true);
    expect(contextsBuilt).toHaveLength(0);
    expect(worklets).toHaveLength(0);
    expect(statuses).toEqual([]);
    expect(faults).toEqual([]);
    expect(streamer.getInputVolume()).toBe(0);
    // A subsequent live track starts cleanly.
    track.readyState = 'live';
    track.stopped = false;
    expect(await streamer.start()).toBe(true);
    expect(contextsBuilt).toHaveLength(1);
    streamer.stop();
  });

  test('fails closed and retires AudioContext when track ends during AudioContext.resume()', async () => {
    const statuses: string[] = [];
    nextContextState = 'suspended';
    onResumeHook = () => { track.readyState = 'ended'; };
    const streamer = new MicrophonePcmStreamer({ rawCapture: true });
    streamer.onStatus((status) => statuses.push(status));
    await expect(streamer.start()).rejects.toThrow('microphone audio track ended before capture started');
    expect(track.stopped).toBe(true);
    expect(contextsBuilt).toHaveLength(1);
    expect(contextsBuilt[0]!.closed).toBe(true);
    expect(worklets).toHaveLength(0);
    expect(statuses).toEqual([]);
    expect(streamer.getInputVolume()).toBe(0);
  });

  test('fails closed and retires AudioContext when track ends during audioWorklet.addModule()', async () => {
    const statuses: string[] = [];
    onAddModuleHook = () => { track.readyState = 'ended'; };
    const streamer = new MicrophonePcmStreamer({ rawCapture: true });
    streamer.onStatus((status) => statuses.push(status));
    await expect(streamer.start()).rejects.toThrow('microphone audio track ended before capture started');
    expect(track.stopped).toBe(true);
    expect(contextsBuilt).toHaveLength(1);
    expect(contextsBuilt[0]!.closed).toBe(true);
    expect(worklets).toHaveLength(0);
    expect(statuses).toEqual([]);
    expect(streamer.getInputVolume()).toBe(0);
  });

  test('fails closed and cleans up when graph connect throws during startup', async () => {
    onSplitterConnectHook = () => { throw new Error('splitter channel unavailable'); };
    const streamer = new MicrophonePcmStreamer({ rawCapture: true });
    await expect(streamer.start()).rejects.toThrow('splitter channel unavailable');
    expect(track.stopped).toBe(true);
    expect(contextsBuilt).toHaveLength(1);
    expect(contextsBuilt[0]!.closed).toBe(true);
    expect(streamer.getInputVolume()).toBe(0);
    // Streamer is NOT stuck listening=true; a retry succeeds cleanly.
    onSplitterConnectHook = null;
    track.stopped = false;
    expect(await streamer.start()).toBe(true);
    expect(contextsBuilt).toHaveLength(2);
    streamer.stop();
  });

  test('startup onStatus stopping capture makes start() return false and blocks late frames', async () => {
    const streamer = new MicrophonePcmStreamer({ rawCapture: true, sendChunkSamples: 128 });
    let frames = 0;
    streamer.onAudioFrame(() => { frames += 1; });
    streamer.onStatus((status) => {
      if (status.includes('mic streaming')) streamer.stop();
    });
    expect(await streamer.start()).toBe(false);
    expect(contextsBuilt[0]!.closed).toBe(true);
    worklets[0]!.post(new Float32Array(256).fill(0.2));
    expect(frames).toBe(0);
  });

  test('onAudioFrame calling stop() mid-drain stops subsequent chunks in the same worklet batch', async () => {
    const streamer = new MicrophonePcmStreamer({ rawCapture: true, sendChunkSamples: 128 });
    let frames = 0;
    streamer.onAudioFrame(() => {
      frames += 1;
      streamer.stop();
    });
    expect(await streamer.start()).toBe(true);
    worklets[0]!.post(new Float32Array(384).fill(0.2));
    expect(frames).toBe(1);
  });

  test('onDiagnostic(capture_retire_slow) calling stop() skips getUserMedia and returns false', async () => {
    const retiringSlot: { pending: Set<{ promise: Promise<void>; deadlineMs: number }> } = Reflect.get(MicrophonePcmStreamer, 'retiring');
    let releaseHung: (() => void) | undefined;
    const hung = new Promise<void>((resolve) => { releaseHung = resolve; });
    const origWait = Reflect.get(retiringSlot, 'wait');
    retiringSlot.pending.clear();
    retiringSlot.pending.add({ promise: hung, deadlineMs: performance.now() + 60_000 });
    Reflect.set(retiringSlot, 'wait', async () => {
      retiringSlot.pending.clear();
      return { settled: false, waitedMs: 1_000 };
    });
    try {
      const streamer = new MicrophonePcmStreamer({ rawCapture: true });
      const diagnostics: string[] = [];
      streamer.onDiagnostic((event) => {
        diagnostics.push(event);
        streamer.stop();
      });
      expect(await streamer.start()).toBe(false);
      expect(diagnostics).toEqual(['capture_retire_slow']);
      expect(gumCalls).toBe(0);
    } finally {
      Reflect.set(retiringSlot, 'wait', origWait);
      retiringSlot.pending.clear();
      releaseHung?.();
    }
  });

  test('stop() partial-throw teardown retries only failed handles and is strictly idempotent under repeated calls', () => {
    const calls: string[] = [];
    let track2Fails = true;
    let portClearFails = true;
    let splitterFails = true;
    let closeFails = true;

    const track1 = { stop() { calls.push('track1-stop'); } };
    const track2 = {
      stop() {
        calls.push('track2-stop');
        if (track2Fails) { track2Fails = false; throw new Error('track2 stop failed'); }
      },
    };
    const stream = { getTracks: () => [track1, track2] };
    const worklet = {
      port: {
        set onmessage(_val: unknown) {
          calls.push('worklet-port-clear');
          if (portClearFails) { portClearFails = false; throw new Error('port clear failed'); }
        },
      },
      disconnect() { calls.push('worklet-disconnect'); },
    };
    const analyser = { disconnect() { calls.push('analyser-disconnect'); } };
    const splitter = {
      disconnect() {
        calls.push('splitter-disconnect');
        if (splitterFails) { splitterFails = false; throw new Error('splitter disconnect failed'); }
      },
    };
    const source = { disconnect() { calls.push('source-disconnect'); } };
    const audioContext = {
      state: 'running',
      close() {
        calls.push('ctx-close');
        if (closeFails) { closeFails = false; throw new Error('ctx close failed'); }
        this.state = 'closed';
        return Promise.resolve();
      },
    };

    const streamer = new MicrophonePcmStreamer();
    Reflect.set(streamer, 'stream', stream);
    Reflect.set(streamer, 'worklet', worklet);
    Reflect.set(streamer, 'analyser', analyser);
    Reflect.set(streamer, 'splitter', splitter);
    Reflect.set(streamer, 'source', source);
    Reflect.set(streamer, 'audioContext', audioContext);

    // Stop #1: attempts every handle, throws first error, clears settled handles, retains only failed ones.
    expect(() => streamer.stop()).toThrow('track2 stop failed');
    expect(calls).toEqual([
      'track1-stop',
      'track2-stop',
      'worklet-port-clear',
      'worklet-disconnect',
      'analyser-disconnect',
      'splitter-disconnect',
      'source-disconnect',
      'ctx-close',
    ]);
    expect(Reflect.get(streamer, 'analyser')).toBeUndefined();
    expect(Reflect.get(streamer, 'source')).toBeUndefined();
    expect(Reflect.get(streamer, 'stream')).toBe(stream);
    expect(Reflect.get(streamer, 'worklet')).toBe(worklet);
    expect(Reflect.get(streamer, 'splitter')).toBe(splitter);
    expect(Reflect.get(streamer, 'audioContext')).toBe(audioContext);

    // Stop #2: retries ONLY the failed steps (never re-stops track1, never re-disconnects worklet/analyser/source).
    calls.length = 0;
    expect(() => streamer.stop()).not.toThrow();
    expect(calls).toEqual([
      'track2-stop',
      'worklet-port-clear',
      'splitter-disconnect',
      'ctx-close',
    ]);
    expect(Reflect.get(streamer, 'stream')).toBeUndefined();
    expect(Reflect.get(streamer, 'worklet')).toBeUndefined();
    expect(Reflect.get(streamer, 'splitter')).toBeUndefined();
    expect(Reflect.get(streamer, 'audioContext')).toBeUndefined();

    // Stop #3: completely idempotent no-op.
    calls.length = 0;
    expect(() => streamer.stop()).not.toThrow();
    expect(calls).toEqual([]);
  });
});
