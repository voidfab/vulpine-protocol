import { describe, expect, test } from 'bun:test';
import {
  MicrophonePcmStreamer,
  StreamingAudioPlayer,
  browserDictationControl,
  canonicalOwnerGatewayUrl,
  linkFailureLine,
  reconnectWaitMs,
  reduceBrowserSttOffer,
  initialBrowserSttOffer,
  sanitizeVoiceDiagnosticUrl,
} from '../src/index';
import {
  createBoundClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';
import { initialIdleLife, stepIdleLife, seededRng } from '../src/presentation/idleLife';
import { magnitudeSpectrum } from '../src/presentation/mouth';
import { initialTurnLog, reduceTurnLog } from '../src/presentation/turnLog';
import { parseDoorLink } from '../src/reach/doorWire';
import { replyEpochAfter } from '../src/reach/door';

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function untrusted<T>(value: unknown): T {
  // SAFETY: Deliberate malformed runtime payload for adversarial boundary testing.
  return value as T;
}

function hasUnsafeControl(text: string): boolean {
  for (let i = 0; i < text.length; i += 1) {
    const c = text.charCodeAt(i);
    if (
      (c <= 0x08)
      || c === 0x0b
      || c === 0x0c
      || (c >= 0x0e && c <= 0x1f)
      || (c >= 0x7f && c <= 0x9f)
      || c === 0x061c
      || c === 0x200e
      || c === 0x200f
      || c === 0x2028
      || c === 0x2029
      || (c >= 0x202a && c <= 0x202e)
      || (c >= 0x2066 && c <= 0x2069)
    ) return true;
  }
  return false;
}

function stubGlobal(key: PropertyKey, value: unknown): () => void {
  const prev = Object.getOwnPropertyDescriptor(globalThis, key);
  Object.defineProperty(globalThis, key, { value, configurable: true, writable: true });
  return () => {
    if (prev) Object.defineProperty(globalThis, key, prev);
    else Reflect.deleteProperty(globalThis, key);
  };
}

const EDGE_NUMBERS = [
  Number.NaN,
  Number.POSITIVE_INFINITY,
  Number.NEGATIVE_INFINITY,
  -0,
  0,
  -1,
  -1e9,
  1e-9,
  1,
  1e6,
  3_000_000_000,
  1e308,
  Number.MAX_VALUE,
];

describe('formal client-core property invariants', () => {
  test('reconnectWaitMs survives throwing jitter and non-finite inputs across 300 mulberry32 trials', () => {
    const rng = mulberry32(0x4656_9901);
    for (let i = 0; i < 300; i += 1) {
      const step = rng() < 0.5 ? EDGE_NUMBERS[Math.floor(rng() * EDGE_NUMBERS.length)]! : rng() * 1e12;
      const jitter =
        rng() < 0.2
          ? () => {
              throw new Error('jitter fault');
            }
          : () => (rng() < 0.2 ? Number.NaN : rng() * 4 - 1);
      const wait = reconnectWaitMs(step, jitter);
      expect(Number.isFinite(wait)).toBe(true);
      expect(wait).toBeGreaterThanOrEqual(0);
    }
  });

  test('URL scheme redaction and C1/DCS/BiDi control stripping across 300 mulberry32 trials', () => {
    const rng = mulberry32(0x4656_9902);
    const badSchemes = [
      'javascript:alert(1)',
      'data:text/html,<script>alert(1)</script>',
      'vbscript:msgbox(1)',
      'blob:https://example.test/id',
      'ftp://user:pass@example.test/secret',
    ];
    for (const bad of badSchemes) {
      expect(sanitizeVoiceDiagnosticUrl(bad)).toBe('[redacted-url]');
      expect(() => canonicalOwnerGatewayUrl(bad)).toThrow('owner_gateway_url_invalid');
    }
    const payloads = [
      '\u009b31mred\u009b0m',
      '\u009d0;title\u0007ok',
      '\u001bPevil_dcs\u001b\\safe',
      '\u0090dcs\u009cbody',
      '\u001b^pm\u009cvisible',
      'a\u2028b\u2029c\u202e',
    ];
    for (let i = 0; i < 300; i += 1) {
      const sample = payloads[Math.floor(rng() * payloads.length)]!;
      const line = linkFailureLine(
        { linked: false, attempt: 1, delayMs: 1000, scheduledAtMs: 0, reason: 'unreachable' },
        `ws://example.test/${sample}`,
        0,
      );
      expect(line).not.toBeNull();
      expect(hasUnsafeControl(line!)).toBe(false);
      const log = reduceTurnLog(
        initialTurnLog,
        {
          type: 'reading_progress',
          entryId: 'e1',
          state: 'reading',
          title: sample,
          cursor: 0,
          segments: 1,
          wordsTotal: 10,
          wordsRemaining: 10,
          position: sample,
        },
        Number.NaN,
      );
      for (const job of log.jobs) {
        expect(hasUnsafeControl(job.label)).toBe(false);
        expect(job.label).not.toContain('evil_dcs');
        if (job.detail) expect(hasUnsafeControl(job.detail)).toBe(false);
      }
    }
  });

  test('StreamingAudioPlayer rejects odd PCM16, caps paused queue, guards non-finite lookahead & OOM reference', async () => {
    const fakeTime = 0;
    const sources: Array<{ stop: () => void; onended: (() => void) | null }> = [];
    class FakeAudioContext {
      state: AudioContextState = 'running';
      sampleRate = 24_000;
      destination = {};
      get currentTime() {
        return fakeTime;
      }
      createAnalyser() {
        return {
          fftSize: 0,
          smoothingTimeConstant: 0,
          frequencyBinCount: 0,
          connect() {},
          getByteTimeDomainData() {},
          getFloatTimeDomainData() {},
          getFloatFrequencyData() {},
        };
      }
      createBuffer(_channels: number, length: number, sampleRate: number) {
        const data = new Float32Array(length);
        return {
          length,
          sampleRate,
          duration: length / sampleRate,
          getChannelData: () => data,
        };
      }
      createBufferSource() {
        const src: {
          buffer: unknown;
          onended: (() => void) | null;
          connect: () => void;
          start: () => void;
          stop: () => void;
        } = {
          buffer: null,
          onended: null,
          connect() {},
          start() {},
          stop() {
            this.onended?.();
          },
        };
        sources.push(src);
        return src;
      }
      async resume() {
        this.state = 'running';
      }
      async suspend() {
        this.state = 'suspended';
      }
      async close() {
        this.state = 'closed';
      }
    }
    const restoreAudioContext = stubGlobal('AudioContext', FakeAudioContext);
    try {
      const player = new StreamingAudioPlayer({
        pcmLookaheadSeconds: Number.NaN,
        maxBufferedPlaybackSeconds: 2,
      });
      expect(await player.enqueuePcm16(btoa('abc'), 24_000, 't1', '0')).toBeUndefined();
      const scheduled = await player.enqueuePcm16(btoa('\0\0'), 24_000, 't1', '0');
      expect(scheduled).toBeDefined();
      expect(Number.isFinite(scheduled!.startInMs)).toBe(true);
      expect(Number.isFinite(player.getLevel())).toBe(true);
      const ref = player.getPlaybackReference(10_000_000, 10_000_000, performance.now());
      expect(ref.calibrated).toBe(false);
      expect(ref.samples.length).toBe(0);
      await player.pause('dictation_hold');
      const oneSecondPcm = btoa(String.fromCharCode(...new Uint8Array(24_000 * 2)));
      let dropped = 0;
      player.onDebug = (ev, data) => {
        if (ev === 'pcm_dropped' && data?.reason === 'paused_playback_limit') dropped += 1;
      };
      for (let i = 0; i < 70; i += 1) {
        await player.enqueuePcm16(oneSecondPcm, 24_000, 't1', String(i + 1));
      }
      expect(dropped).toBeGreaterThan(0);
      player.close();
    } finally {
      restoreAudioContext();
    }
  });

  test('MicrophonePcmStreamer revokes worklet Blob URL and handles NaN/large buffers without stack overflow', async () => {
    const prevCreateUrl = URL.createObjectURL;
    const prevRevokeUrl = URL.revokeObjectURL;
    const createdUrls: string[] = [];
    const revokedUrls: string[] = [];
    let onMessage: ((event: { data: { samples: Float32Array; captureEndTime: number } }) => void) | null = null;
    URL.createObjectURL = () => {
      const id = `blob:test-${createdUrls.length}`;
      createdUrls.push(id);
      return id;
    };
    URL.revokeObjectURL = (url: string) => {
      revokedUrls.push(url);
    };
    class FakeAudioContext {
      state: AudioContextState = 'running';
      currentTime = 1;
      destination = {};
      audioWorklet = { addModule: async () => {} };
      createAnalyser() {
        return {
          channelCount: 1,
          channelCountMode: 'explicit',
          channelInterpretation: 'discrete',
          fftSize: 256,
          smoothingTimeConstant: 0.8,
          frequencyBinCount: 0,
          connect() {},
          disconnect() {},
          getByteFrequencyData() {},
        };
      }
      createMediaStreamSource() {
        return { channelInterpretation: 'discrete', connect() {}, disconnect() {} };
      }
      createChannelSplitter() {
        return { connect() {}, disconnect() {} };
      }
      createGain() {
        return { gain: { value: 0 }, connect() {}, disconnect() {} };
      }
      async close() {
        this.state = 'closed';
      }
    }
    class FakeWorkletNode {
      port = {
        set onmessage(fn: typeof onMessage) {
          onMessage = fn;
        },
        get onmessage() {
          return onMessage;
        },
      };
      connect() {}
      disconnect() {}
    }
    const restoreAudioContext = stubGlobal('AudioContext', FakeAudioContext);
    const restoreWorklet = stubGlobal('AudioWorkletNode', FakeWorkletNode);
    const restoreNav = stubGlobal('navigator', {
      mediaDevices: {
        getUserMedia: async () => ({
          getAudioTracks: () => [{ getSettings: () => ({ channelCount: 1 }), stop() {} }],
          getTracks: () => [{ stop() {} }],
        }),
      },
    });
    try {
      const streamer = new MicrophonePcmStreamer({ sampleRate: 24_000, sendChunkSamples: 256 });
      const levels: number[] = [];
      const frames: number[] = [];
      streamer.onLevel((l) => levels.push(l));
      streamer.onAudioFrame((f) => frames.push(f.level));
      await streamer.start(false);
      expect(createdUrls.length).toBe(1);
      expect(revokedUrls).toEqual(createdUrls);
      const big = new Float32Array(120_000);
      big[0] = Number.NaN;
      big[1] = Number.POSITIVE_INFINITY;
      big[2] = 0.25;
      onMessage?.({ data: { samples: big, captureEndTime: 5 } });
      expect(levels.every((l) => Number.isFinite(l) && l >= 0 && l <= 1)).toBe(true);
      expect(frames.length).toBeGreaterThan(0);
      expect(frames.every((l) => Number.isFinite(l) && l >= 0 && l <= 1)).toBe(true);
      expect(streamer.getInputVolume()).toBe(0);
      streamer.stop();
    } finally {
      restoreNav();
      restoreAudioContext();
      restoreWorklet();
      URL.createObjectURL = prevCreateUrl;
      URL.revokeObjectURL = prevRevokeUrl;
    }
  });

  test('VoiceGatewayClient rejects odd audio_chunk byte_len, NaN index, and malformed control frames', async () => {
    installHarnessGlobals();
    try {
      const { client, socket, events } = await createBoundClient({
        clientId: 'fv99',
        clientOptions: { agent: 'fox' },
        features: [],
        owner: {
          owner_id: '11111111-2222-4333-8444-555555555555',
          resume_token: 'a'.repeat(64),
          lease_generation: 1,
        },
      });
      socket.receive({ type: 'invocation_feedback', kind: 'bogus_kind' });
      socket.receive({ type: 'model_changed', model: null });
      await flushHarnessTick();
      expect(events.some((e) => e.type === 'invocation_feedback' || e.type === 'model_changed')).toBe(false);
      socket.receive({
        type: 'audio_chunk',
        turn_id: 't1',
        index: '0',
        byte_len: 3,
        sample_rate_hz: 24000,
        channels: 1,
      });
      await flushHarnessTick();
      expect(socket.closes.some(([code]) => code === 4002)).toBe(true);
      client.dispose();
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('idleLife, magnitudeSpectrum, browserStt, parseDoorLink & replyEpochAfter totality (300 trials)', () => {
    const rng = mulberry32(0x4656_9903);
    const idRng = seededRng(42);
    const extremePrior = {
      ...initialIdleLife(1000),
      gaze: { x: 0, y: 0, vx: 1e308, vy: -1e308 },
    };
    const stepped = stepIdleLife(
      extremePrior,
      { phase: 'idle', mood: 'steady', outputLevel: 0, inputLevel: 0, reducedMotion: false, playing: false },
      1000,
      idRng,
    );
    expect(Number.isFinite(stepped.state.gaze.vx)).toBe(true);
    expect(Number.isFinite(stepped.state.gaze.vy)).toBe(true);
    expect(Number.isFinite(stepped.life.gaze.x)).toBe(true);

    for (const len of [0, 1, 3, 5, 17, 100, 255]) {
      expect(magnitudeSpectrum(new Float32Array(len)).length).toBe(0);
    }

    expect(browserDictationControl(untrusted(null))).toBeNull();
    const reducedOffer = reduceBrowserSttOffer(initialBrowserSttOffer, {
      type: 'stt_error',
      sttError: { reason: untrusted(Object.create(null)), recoverable: true },
    });
    expect(reducedOffer.offered).toBe(true);
    expect(typeof reducedOffer.reason).toBe('string');

    expect(parseDoorLink(untrusted(null))).toBeNull();
    expect(parseDoorLink('v=1&' + 'a'.repeat(5000))).toBeNull();

    for (let i = 0; i < 300; i += 1) {
      const epoch = EDGE_NUMBERS[Math.floor(rng() * EDGE_NUMBERS.length)]!;
      const next = replyEpochAfter(rng() < 0.5 ? 'turn_started' : 'other', epoch);
      expect(Number.isInteger(next) && next >= 0 && next <= 0xffff).toBe(true);
    }
  });
});
