import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';

import {
  appendVoiceDiagnostic,
  CLIENT_FEATURES,
  MicrophonePcmStreamer,
  MicrophoneVadHintDetector,
  sanitizeVoiceDiagnosticUrl,
  serializeVoiceDiagnostics,
  StreamingAudioPlayer,
  VoiceGatewayClient,
  voiceEventDiagnosticData,
  type MicrophoneAudioFrame,
  type PlaybackLease,
  type PlaybackPlayoutReport,
  type StateSnapshot,
  type VoiceClientEvent,
} from '../src/index';
import {
  completeHarnessHandshake,
  createBoundClient,
  createFakeAudioBuffer,
  createFakeMediaStream,
  createOpenedClient,
  encodePcm16Base64,
  flushHarnessTick,
  HARNESS_OWNER,
  HARNESS_SESSION_STARTED,
  HARNESS_SOCKET_STATES,
  harnessSocketBase,
  harnessSockets,
  installFakeCaptureAudioContext,
  installFakePlaybackAudioContext as installFakePlaybackContext,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
} from './clientHarness';

type DiagnosticEntry = { event: string; data?: unknown };

function jsonMessage(payload: unknown): MessageEvent {
  return new MessageEvent('message', { data: JSON.stringify(payload) });
}

function parseSentJson(value: unknown): unknown {
  expect(typeof value).toBe('string');
  return JSON.parse(String(value));
}

describe('frontend diagnostics', () => {
  test('keeps the newest bounded trace entries with stable ids', () => {
    let entries = appendVoiceDiagnostic([], 'gateway', 'connecting', { attempt: 1 }, 100, 2);
    entries = appendVoiceDiagnostic(entries, 'gateway', 'ready', { session: 'a' }, 200, 2);
    entries = appendVoiceDiagnostic(entries, 'audio', 'playing', undefined, 300, 2);

    expect(entries.map(({ id: _id, ...entry }) => entry)).toEqual([
      { at: 200, source: 'gateway', event: 'ready', data: { session: 'a' } },
      { at: 300, source: 'audio', event: 'playing', data: undefined },
    ]);
  });

  test('keeps ids unique when one event source bursts within the same millisecond', () => {
    let entries = appendVoiceDiagnostic([], 'audio', 'pcm', undefined, 100, 4);
    entries = appendVoiceDiagnostic(entries, 'audio', 'pcm', undefined, 100, 4);

    expect(new Set(entries.map((entry) => entry.id)).size).toBe(2);
  });

  test('keeps ids unique after a same-millisecond burst crosses the retention bound', () => {
    let entries: ReturnType<typeof appendVoiceDiagnostic> = [];
    const ids = new Set<string>();
    for (let index = 0; index < 120; index += 1) {
      entries = appendVoiceDiagnostic(entries, 'audio', 'pcm', undefined, 100, 80);
      const id = entries.at(-1)?.id;
      expect(id).toBeDefined();
      expect(ids.has(id!)).toBe(false);
      ids.add(id!);
    }
    expect(entries).toHaveLength(80);
  });

  test('redacts diagnostic URLs and bounds copied reports', () => {
    expect(sanitizeVoiceDiagnosticUrl('wss://user:password@example.test/socket?access_token=secret#fragment'))
      .toBe('wss://example.test');
    expect(sanitizeVoiceDiagnosticUrl('wss://example.test/private/bearer/path'))
      .toBe('wss://example.test');

    const appended = appendVoiceDiagnostic([], 'gateway', 'error', {
      message: 'connect failed: wss://user:password@example.test/socket Authorization: Bearer embedded-token',
    }, 1);
    const appendedJson = JSON.stringify(appended);
    expect(appendedJson).not.toContain('user:password');
    expect(appendedJson).not.toContain('embedded-token');
    expect(appendedJson).toContain('[redacted]');

    for (const [credential, marker] of [
      ['connect failed: wss://user:malformed-marker@', 'malformed-marker'],
      ['Authorization: Bearer x', 'Bearer x'],
      ['Authorization: Bearer "quoted-marker"', 'quoted-marker'],
      ['Authorization: Basic z', 'Basic z'],
      ['Authorization:Bearer:colon-marker', 'colon-marker'],
      ['Authorization:Basic=equals-marker', 'equals-marker'],
      ['Bearer,"" comma-marker', 'comma-marker'],
      ['Basic;semicolon-marker', 'semicolon-marker'],
      ['Bearer/slash-marker', 'slash-marker'],
      ['Bearer_underscore-marker', 'underscore-marker'],
      ['Basic\nnewline-marker', 'newline-marker'],
      ['X-API-Key: api-key-marker', 'api-key-marker'],
      ['Private-Key=private-key-marker', 'private-key-marker'],
      ['token=token-assignment-marker', 'token-assignment-marker'],
      ['secret_key=secret-underscore-marker', 'secret-underscore-marker'],
      ['secret-key=secret-hyphen-marker', 'secret-hyphen-marker'],
      ['api.key=api-dot-marker', 'api-dot-marker'],
      ['api/key=api-slash-marker', 'api-slash-marker'],
      ['private.key=private-dot-marker', 'private-dot-marker'],
      ['to+ken=plus-token-marker', 'plus-token-marker'],
      ['sec|ret:pipe-secret-marker', 'pipe-secret-marker'],
      ['api[key]=bracket-key-marker', 'bracket-key-marker'],
      ['private(key):paren-key-marker', 'paren-key-marker'],
      ['"token"="quoted-label-marker"', 'quoted-label-marker'],
      ['secret{key}=braced-key-marker', 'braced-key-marker'],
      [`token${'.'.repeat(128)}=long-separator-marker`, 'long-separator-marker'],
      ['to\\u006ben=unicode-escape-marker', 'unicode-escape-marker'],
      ['to\\u005cu006ben=nested-unicode-marker', 'nested-unicode-marker'],
      ['to\\x5cu006ben=nested-hex-marker', 'nested-hex-marker'],
      [`token${'a'.repeat(80)}=long-prefix-marker`, 'long-prefix-marker'],
      ['_Bearer prefixed-bearer-marker', 'prefixed-bearer-marker'],
      ['_Basic prefixed-basic-marker', 'prefixed-basic-marker'],
      ['gateway {"endpoint":"wss:\\/\\/user:escaped-url-marker@example.test/socket"}', 'escaped-url-marker'],
      ['to\\u{ffffff}ken=out-of-range-marker', 'out-of-range-marker'],
    ]) {
      const boundaryEntry = appendVoiceDiagnostic([], 'gateway', 'error', { message: credential }, 2);
      expect(JSON.stringify(boundaryEntry)).not.toContain(marker);
      expect(serializeVoiceDiagnostics({ events: [{ data: { message: credential } }] })).not.toContain(marker);
    }

    for (const key of ['client_secret', 'refresh_token', 'id_token', 'auth', 'authorization', 'credential', 'signature', 'sig', 'jwt']) {
      const marker = `${key}-marker`;
      const message = `failure?${key}=${marker}`;
      expect(JSON.stringify(appendVoiceDiagnostic([], 'gateway', 'error', { message }, 3))).not.toContain(marker);
      expect(serializeVoiceDiagnostics({ events: [{ data: { message } }] })).not.toContain(marker);
    }

    const labels = appendVoiceDiagnostic(
      [],
      'Bearer source-marker',
      'wss://user:event-marker@',
      undefined,
      4,
    );
    expect(JSON.stringify(labels)).not.toContain('source-marker');
    expect(JSON.stringify(labels)).not.toContain('event-marker');

    const prefixedUrl = 'prefix_https://user:prefixed-url-marker@example.test/socket';
    expect(JSON.stringify(appendVoiceDiagnostic([], 'gateway', 'error', { message: prefixedUrl }, 5))).not.toContain('prefixed-url-marker');
    expect(serializeVoiceDiagnostics({ events: [{ data: { message: prefixedUrl } }] })).not.toContain('prefixed-url-marker');

    expect(JSON.stringify(appendVoiceDiagnostic([], 'gateway', 'error', { sig: 'plain-sig-marker' }, 5))).not.toContain('plain-sig-marker');
    expect(serializeVoiceDiagnostics({ events: [{ data: { sig: 'plain-sig-marker' } }] })).not.toContain('plain-sig-marker');
    expect(JSON.stringify(appendVoiceDiagnostic([], 'gateway', 'error', { request_sig: 'request-sig-marker' }, 5))).not.toContain('request-sig-marker');
    expect(serializeVoiceDiagnostics({ events: [{ data: { request_sig: 'request-sig-marker' } }] })).not.toContain('request-sig-marker');

    const invalidAt: number = JSON.parse('"Bearer at-marker"');
    const invalidAtEntry = appendVoiceDiagnostic([], 'gateway', 'error', undefined, invalidAt);
    expect(JSON.stringify(invalidAtEntry)).not.toContain('at-marker');
    expect(Number.isFinite(invalidAtEntry[0].at)).toBe(true);

    const symbolData = { value: Symbol('Bearer symbol-marker') };
    expect(JSON.stringify(appendVoiceDiagnostic([], 'gateway', 'error', symbolData, 5))).not.toContain('symbol-marker');
    expect(serializeVoiceDiagnostics({ events: [{ data: symbolData }] })).not.toContain('symbol-marker');

    const report = serializeVoiceDiagnostics({
      capturedAt: '2026-08-08T00:00:00.000Z',
      runtime: {
        gatewayUrl: 'wss://user:password@example.test/socket?access_token=secret#fragment',
      },
      status: { connected: true },
      events: Array.from({ length: 100 }, (_, index) => ({
        id: `event-${index}`,
        at: index,
        source: 'gateway',
        event: 'error',
        data: {
          authorization: 'Bearer private-token',
          message: `connect failed: wss://user:password@example.test/socket Authorization: Bearer embedded-token failure?token=private-${index} ${'x'.repeat(1_000)}`,
        },
      })),
    }, 8_192);

    expect(new TextEncoder().encode(report).byteLength).toBeLessThanOrEqual(8_192);
    expect(report).not.toContain('password');
    expect(report).not.toContain('private-token');
    expect(report).not.toContain('embedded-token');
    expect(report).not.toContain('user:password');
    expect(report).not.toContain('access_token=secret');
    expect(report).not.toContain('private-99');
    expect(report).toContain('[redacted]');

    const tiny = serializeVoiceDiagnostics({ capturedAt: 'X'.repeat(256), events: [] }, 16);
    expect(new TextEncoder().encode(tiny).byteLength).toBeLessThanOrEqual(16);
    expect(serializeVoiceDiagnostics({
      config: { nested: { transcript: 'config-transcript-marker' } },
      status: { nested: { content: 'status-content-marker' } },
      events: [],
    })).not.toContain('transcript-marker');
  });
});

function deterministicSignal(length: number, seed: number) {
  let state = seed >>> 0;
  return Float32Array.from({ length }, () => {
    state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
    return (state / 0x7fffffff) - 1;
  });
}

describe('MicrophoneVadHintDetector', () => {
  test('rejects invalid authority calibration instead of lowering the activation floor', () => {
    expect(() => new MicrophoneVadHintDetector({ minimumLevel: Number.NaN })).toThrow(RangeError);
    expect(() => new MicrophoneVadHintDetector({ minimumLevel: Number.POSITIVE_INFINITY })).toThrow(RangeError);
    expect(() => new MicrophoneVadHintDetector({ minimumLevel: 0 })).toThrow(RangeError);
  });

  test('rejects delayed saturated playback echo but admits independent human energy mixed with it', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    const playback = deterministicSignal(4_096, 7);
    const delayedEcho = Float32Array.from(playback.subarray(1_027, 3_075), (sample) => Math.max(-1, Math.min(1, sample * 4)));
    const human = deterministicSignal(2_048, 19);
    const mixed = Float32Array.from(delayedEcho, (sample, index) => Math.max(-1, Math.min(1, sample + (human[index] * 0.85))));

    expect(detector.update({ micSamples: delayedEcho, outputHistory: playback, playbackActive: true, nowMs: 0 })).toMatchObject({
      speaking: false,
      confidence: 0,
    });
    expect(detector.update({ micSamples: mixed, outputHistory: playback, playbackActive: true, nowMs: 85 })).toMatchObject({
      speaking: true,
      confidence: expect.any(Number),
    });
  });

  test('rejects pure playback echo after short room-path coloration', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    const playback = deterministicSignal(14_048, 71);
    const taps = [0.5, 0.35, -0.25, 0.2];
    const coloredEcho = Float32Array.from({ length: 2_048 }, (_, index) => {
      let sample = 0;
      for (let tap = 0; tap < taps.length; tap += 1) {
        sample += taps[tap] * playback[7_000 + index - tap];
      }
      return sample * 0.7;
    });

    expect(detector.update({
      micSamples: coloredEcho,
      outputHistory: playback,
      playbackActive: true,
      nowMs: 0,
    })).toMatchObject({ speaking: false, confidence: 0 });
  });

  test('rejects pure playback echo from separated room reflections', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    const playback = deterministicSignal(14_048, 81);
    const multipathEcho = Float32Array.from({ length: 2_048 }, (_, index) => (
      playback[7_000 + index] * 0.65 + playback[6_900 + index] * 0.45
    ));

    expect(detector.update({
      micSamples: multipathEcho,
      outputHistory: playback,
      playbackActive: true,
      nowMs: 0,
    })).toMatchObject({ speaking: false, confidence: 0 });
  });

  test('rejects pure playback echo with bounded device clock drift', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    const playback = deterministicSignal(14_048, 91);
    const drifted = Float32Array.from({ length: 2_048 }, (_, index) => {
      const sourceAt = 7_000 + index * 1.002;
      const left = Math.floor(sourceAt);
      const fraction = sourceAt - left;
      return playback[left] * (1 - fraction) + playback[left + 1] * fraction;
    });

    expect(detector.update({
      micSamples: drifted,
      outputHistory: playback,
      playbackActive: true,
      nowMs: 0,
    })).toMatchObject({ speaking: false, confidence: 0 });
  });

  test('rejects drifted hard-limited playback echo from separated room reflections', () => {
    const playback = deterministicSignal(14_048, 93);
    for (const rate of [0.998, 0.9995, 1.00025, 1.0005, 1.002]) {
      for (const clip of [0.22, 0.5]) {
        const transformed = Float32Array.from({ length: 2_048 }, (_, index) => {
          const sampleAt = (offset: number) => {
            const at = offset + index * rate;
            const left = Math.floor(at);
            const fraction = at - left;
            return playback[left] * (1 - fraction) + playback[left + 1] * fraction;
          };
          const multipath = sampleAt(7_000) * 0.65 + sampleAt(6_900) * 0.45;
          return Math.max(-clip, Math.min(clip, multipath * 5));
        });

        const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
        expect(detector.update({
          micSamples: transformed,
          outputHistory: playback,
          playbackActive: true,
          nowMs: 0,
        })).toMatchObject({ speaking: false, confidence: 0 });
      }
    }
  });

  test('rejects drifted limited echo from four colored room paths while admitting human overlap', () => {
    const playback = deterministicSignal(14_048, 123);
    const human = deterministicSignal(2_048, 987);
    const compoundEcho = (ppm: number, clip: number) => {
      const rate = 1 + ppm / 1_000_000;
      return Float32Array.from({ length: 2_048 }, (_, index) => {
        const sampleAt = (delay: number) => {
          const at = 7_000 + index * rate - delay;
          const left = Math.floor(at);
          const fraction = at - left;
          return playback[left] * (1 - fraction) + playback[left + 1] * fraction;
        };
        const colored = sampleAt(0) * 0.72
          + sampleAt(3) * 0.28
          + sampleAt(137) * 0.46
          - sampleAt(311) * 0.22;
        return Math.max(-clip, Math.min(clip, colored * 2.8));
      });
    };

    for (const ppm of [-3_000, -2_000, -1_000, 0, 1_000, 2_000, 3_000]) {
      for (const clip of [0.25, 0.5, 1]) {
        const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
        expect(detector.update({
          micSamples: compoundEcho(ppm, clip),
          outputHistory: playback,
          playbackActive: true,
          nowMs: 0,
        })).toMatchObject({ speaking: false, confidence: 0 });
      }
    }

    for (const ppm of [-2_000, 0, 2_000]) {
      const echo = compoundEcho(ppm, 0.5);
      for (const ratio of [0.6, 1]) {
        const mixed = Float32Array.from(echo, (sample, index) => (
          Math.max(-1, Math.min(1, sample + human[index] * ratio))
        ));
        const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
        expect(detector.update({
          micSamples: mixed,
          outputHistory: playback,
          playbackActive: true,
          nowMs: 0,
        })?.speaking).toBe(true);
      }
    }
  });


  test('rejects two colored room paths with bounded non-affine timing jitter', () => {
    const playback = deterministicSignal(14_048, 131);
    const transformed = Float32Array.from({ length: 2_048 }, (_, index) => {
      const sampleAt = (offset: number) => {
        const at = offset + index * 1.00025 + Math.sin(index * 0.031) * 0.1;
        const left = Math.floor(at);
        const fraction = at - left;
        const interpolated = (delay: number) => (
          playback[left - delay] * (1 - fraction) + playback[left - delay + 1] * fraction
        );
        return interpolated(0) * 0.62 + interpolated(1) * 0.24 - interpolated(3) * 0.11;
      };
      const multipath = sampleAt(7_000) * 0.72 + sampleAt(6_900) * 0.43;
      return Math.max(-0.22, Math.min(0.22, multipath * 4));
    });
    const pureDetector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    expect(pureDetector.update({
      micSamples: transformed,
      outputHistory: playback,
      playbackActive: true,
      nowMs: 0,
    })).toMatchObject({ speaking: false, confidence: 0 });

    const human = deterministicSignal(2_048, 137);
    const mixed = Float32Array.from(transformed, (sample, index) => (
      Math.max(-1, Math.min(1, sample + human[index] * 0.6))
    ));
    const mixedDetector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    expect(mixedDetector.update({
      micSamples: mixed,
      outputHistory: playback,
      playbackActive: true,
      nowMs: 0,
    })?.speaking).toBe(true);
  });

  test('rejects the 48-case drift, clipping, and jitter matrix while admitting human overlap', () => {
    const playback = deterministicSignal(14_048, 131);
    const human = deterministicSignal(2_048, 313);
    const failures: string[] = [];
    for (const ppm of [-2_000, -1_000, -500, -250, 250, 500, 1_000, 2_000]) {
      for (const clip of [0.22, 0.5]) {
        for (const jitter of [0, 0.1, 0.25]) {
          const rate = 1 + ppm / 1_000_000;
          const transformed = Float32Array.from({ length: 2_048 }, (_, index) => {
            const sampleAt = (offset: number) => {
              const at = offset + index * rate + Math.sin(index * 0.071) * jitter;
              const left = Math.floor(at);
              const fraction = at - left;
              const interpolated = (delay: number) => (
                playback[left - delay] * (1 - fraction) + playback[left - delay + 1] * fraction
              );
              return interpolated(0) * 0.62 + interpolated(1) * 0.24 - interpolated(3) * 0.11;
            };
            const multipath = sampleAt(7_000) * 0.72 + sampleAt(6_900) * 0.43;
            return Math.max(-clip, Math.min(clip, multipath * 4));
          });
          const pure = new MicrophoneVadHintDetector({ minimumLevel: 0.18 }).update({
            micSamples: transformed,
            outputHistory: playback,
            playbackActive: true,
            nowMs: 0,
          });
          if (pure?.speaking !== false) failures.push(`pure ppm=${ppm} clip=${clip} jitter=${jitter}`);

          const mixed = Float32Array.from(transformed, (sample, index) => (
            Math.max(-1, Math.min(1, sample + human[index] * 0.6))
          ));
          const overlap = new MicrophoneVadHintDetector({ minimumLevel: 0.18 }).update({
            micSamples: mixed,
            outputHistory: playback,
            playbackActive: true,
            nowMs: 0,
          });
          if (overlap?.speaking !== true) failures.push(`mixed ppm=${ppm} clip=${clip} jitter=${jitter}`);
        }
      }
    }
    expect(failures).toEqual([]);
  }, 15_000);

  test('rejects sign-limited pure playback echo', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    const playback = deterministicSignal(14_048, 92);
    const limited = Float32Array.from(
      { length: 2_048 },
      (_, index) => Math.sign(playback[7_000 + index]) * 0.7,
    );

    expect(detector.update({
      micSamples: limited,
      outputHistory: playback,
      playbackActive: true,
      nowMs: 0,
    })).toMatchObject({ speaking: false, confidence: 0 });
  });

  test('carries residual metrics on every hint and heartbeats through echo-only playback (stage 1)', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18, heartbeatMs: 250 });
    const playback = deterministicSignal(14_048, 91);
    const echo = Float32Array.from(playback.subarray(8_000, 10_048), (sample) => sample * 0.8);

    const first = detector.update({ micSamples: echo, outputHistory: playback, playbackActive: true, nowMs: 0 });
    expect(first).toMatchObject({ speaking: false, confidence: 0 });
    expect(first?.residual).toMatchObject({ echo_delay_samples: 4_000, reference_valid: true, frame_samples: 2_048 });
    expect(first?.residual?.correlation).toBeGreaterThan(0.99);
    expect(first?.residual?.residual_rms).toBeLessThan(0.01);
    expect(first?.residual?.input_rms).toBeGreaterThan(0.3);

    // Echo-only playback used to go quiet after the first hint; the
    // double-talk dataset needs the echo stretches too, so the heartbeat
    // runs whether or not the operator is speaking.
    expect(detector.update({ micSamples: echo, outputHistory: playback, playbackActive: true, nowMs: 249 })).toBeUndefined();
    const heartbeat = detector.update({ micSamples: echo, outputHistory: playback, playbackActive: true, nowMs: 250 });
    expect(heartbeat).toMatchObject({ speaking: false, confidence: 0 });
    expect(heartbeat?.residual?.echo_delay_samples).toBe(4_000);

    // A displaced playback clock fails closed: correlation 1, nothing
    // residual, no tap, and the flag says why.
    const failClosed = detector.update({
      micSamples: echo,
      outputHistory: playback,
      playbackActive: true,
      referenceValid: false,
      nowMs: 500,
    });
    expect(failClosed?.residual).toEqual({
      correlation: 1,
      residual_rms: 0,
      input_rms: expect.any(Number),
      echo_delay_samples: undefined,
      reference_valid: false,
      frame_samples: 2_048,
    });

    // Leaving playback clears with the bare hint — no reference, no metrics.
    expect(detector.update({ micSamples: echo, outputHistory: playback, playbackActive: false, nowMs: 600 })).toBeUndefined();
  });

  test('uses hysteresis and rate-limited heartbeats while playback is active', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18, heartbeatMs: 250 });
    const silence = new Float32Array(256);
    const human = Float32Array.from({ length: 256 }, (_, index) => index % 2 ? 0.5 : -0.5);

    expect(detector.update({ micSamples: human, outputHistory: silence, playbackActive: true, nowMs: 0 })?.speaking).toBe(true);
    expect(detector.update({ micSamples: silence, outputHistory: silence, playbackActive: true, nowMs: 85 })?.speaking).toBe(false);
    expect(detector.update({ micSamples: silence, outputHistory: silence, playbackActive: true, nowMs: 249 })).toBeUndefined();
    expect(detector.update({ micSamples: human, outputHistory: silence, playbackActive: true, nowMs: 250 })?.speaking).toBe(true);
    expect(detector.update({ micSamples: human, outputHistory: silence, playbackActive: true, nowMs: 499 })).toBeUndefined();
    expect(detector.update({ micSamples: human, outputHistory: silence, playbackActive: true, nowMs: 500 })?.speaking).toBe(true);
    expect(detector.update({ micSamples: silence, outputHistory: silence, playbackActive: true, nowMs: 585 })?.speaking).toBe(false);
  });

  test('cannot emit positive corroboration outside audible playback and clears an active edge on stop', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    const human = Float32Array.from({ length: 256 }, (_, index) => index % 2 ? 0.8 : -0.8);
    const silence = new Float32Array(256);

    expect(detector.update({ micSamples: human, outputHistory: silence, playbackActive: false, nowMs: 0 })).toBeUndefined();
    expect(detector.update({ micSamples: human, outputHistory: silence, playbackActive: true, nowMs: 85 })?.speaking).toBe(true);
    expect(detector.update({ micSamples: human, outputHistory: silence, playbackActive: false, nowMs: 170 })).toEqual({
      speaking: false,
      confidence: 0,
    });
  });

  test('clears corroboration while the rendered reference is discontinuous and requires a fresh onset after recovery', () => {
    const detector = new MicrophoneVadHintDetector({ minimumLevel: 0.18 });
    const human = Float32Array.from({ length: 256 }, (_, index) => index % 2 ? 0.8 : -0.8);
    const silence = new Float32Array(256);

    expect(detector.update({
      micSamples: human,
      outputHistory: silence,
      playbackActive: true,
      referenceValid: true,
      nowMs: 0,
    })).toMatchObject({ speaking: true });
    expect(detector.update({
      micSamples: human,
      outputHistory: silence,
      playbackActive: true,
      referenceValid: false,
      nowMs: 85,
    })).toMatchObject({ speaking: false, confidence: 0 });
    expect(detector.update({
      micSamples: human,
      outputHistory: silence,
      playbackActive: true,
      referenceValid: false,
      nowMs: 170,
    })).toBeUndefined();
    expect(detector.update({
      micSamples: human,
      outputHistory: silence,
      playbackActive: true,
      referenceValid: true,
      nowMs: 255,
    })).toMatchObject({ speaking: true });
  });
});

describe('VoiceGatewayClient microphone authority wiring', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  // the gateway refuses binary audio until start_session has
  // bound a session; a refused bind left Vigil streaming ~12 refused frames/s.
  test('holds microphone audio and raw PCM until a session is confirmed started', async () => {
    const traces: string[] = [];
    const { client, socket } = await createBoundClient({
      clientOptions: { onTrace: (event) => { traces.push(event); } },
    });
    const frame: MicrophoneAudioFrame = {
      chunksSent: 1,
      samples: 2_048,
      level: 0.45,
      float32: deterministicSignal(2_048, 53),
      pcm16: new ArrayBuffer(4_096),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    };
    const idle = { turnId: null, playbackId: null, active: false, samples: new Float32Array() };

    expect(client.sendMicrophoneAudioFrame(frame, idle, 0)).toBe(false);
    expect(client.sendMicrophoneAudioFrame(frame, idle, 85)).toBe(false);
    expect(client.sendAudioPcm16(new ArrayBuffer(8))).toBe(false);
    expect(socket.sentFrames).toHaveLength(0);
    // One trace per hold, not one per frame.
    expect(traces.filter((event) => event === 'microphone_audio_held_no_session')).toHaveLength(1);

    socket.receive(HARNESS_SESSION_STARTED);
    await flushHarnessTick();
    expect(client.sendMicrophoneAudioFrame(frame, idle, 170)).toBe(true);
    expect(socket.sentFrames.at(-1)).toBe(frame.pcm16);
    const raw = new ArrayBuffer(8);
    expect(client.sendAudioPcm16(raw)).toBe(true);
    expect(socket.sentFrames.at(-1)).toBe(raw);
  });

  test('refuses microphone audio and raw PCM with a session but an unadmitted handshake', () => {
    const { client, socket } = createOpenedClient();
    const frame: MicrophoneAudioFrame = {
      chunksSent: 1, samples: 2_048, level: 0.45,
      float32: deterministicSignal(2_048, 53), pcm16: new ArrayBuffer(4_096),
      capturedAtPerformanceMs: 0, mode: 'live',
    };
    expect(client.sendMicrophoneAudioFrame(frame)).toBe(false);
    expect(client.sendAudioPcm16(new ArrayBuffer(8))).toBe(false);
    expect(socket.sentFrames).toHaveLength(0);
  });

  test('sends a classified hint before the same PCM frame and finishes playback once', async () => {
    const { client, socket } = await createBoundClient({ bindSession: true });
    const frame: MicrophoneAudioFrame = {
      chunksSent: 1,
      samples: 2_048,
      level: 0.45,
      float32: deterministicSignal(2_048, 51),
      pcm16: new ArrayBuffer(4_096),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    };

    expect(client.sendMicrophoneAudioFrame(frame, {
      turnId: 'turn-1',
      playbackId: '17',
      active: true,
      samples: deterministicSignal(4_096, 33),
      playedMs: 1234.567,
      mediaChunks: 15,
    }, 0)).toBe(true);
    // the playout stamp rides the per-frame heartbeat.
    expect(parseSentJson(socket.sentFrames[0])).toEqual({
      type: 'audio_playback_observed',
      turn_id: 'turn-1',
      playback_id: '17',
      active: true,
      played_ms: 1234.57,
      media_chunks: 15,
    });
    expect(parseSentJson(socket.sentFrames[1])).toMatchObject({ type: 'vad_hint', speaking: true });
    expect(socket.sentFrames[2]).toBe(frame.pcm16);
    expect(client.finishAudioPlayback('turn-1', '17')).toBe(true);
    expect(client.finishAudioPlayback('turn-1', '17')).toBe(false);
    expect(parseSentJson(socket.sentFrames[3])).toMatchObject({ type: 'vad_hint', speaking: false });
    // The clearing hint has no reference to measure against, so it carries
    // no residual object (pre-stage-1 wire shape).
    expect(parseSentJson(socket.sentFrames[3])).not.toHaveProperty('residual');
    expect(parseSentJson(socket.sentFrames[4])).toEqual({
      type: 'audio_playback_finished',
      turn_id: 'turn-1',
      playback_id: '17',
    });
    expect(socket.sentFrames).toHaveLength(5);
  });

  test('reports an uncalibrated rendered-playback reference against the exact echo-risk lease', async () => {
    const { client, socket } = await createBoundClient({ bindSession: true });
    const frame: MicrophoneAudioFrame = {
      chunksSent: 1,
      samples: 2_048,
      level: 0.45,
      float32: deterministicSignal(2_048, 79),
      pcm16: new ArrayBuffer(4_096),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    };

    expect(client.sendMicrophoneAudioFrame(frame, {
      turnId: 'turn-1',
      playbackId: '18',
      active: false,
      echoRisk: true,
      samples: deterministicSignal(4_096, 41),
      calibrated: false,
    }, 0)).toBe(true);
    expect(parseSentJson(socket.sentFrames[0])).toEqual({
      type: 'audio_echo_risk_observed',
      turn_id: 'turn-1',
      playback_id: '18',
      active: true,
    });
    expect(parseSentJson(socket.sentFrames[1])).toEqual({
      type: 'audio_playback_reference_observed',
      turn_id: 'turn-1',
      playback_id: '18',
      calibrated: false,
    });
    expect(socket.sentFrames[3]).toBe(frame.pcm16);
  });

  test('does not repeat the same playback-reference continuity receipt for each microphone frame', async () => {
    const { client, socket } = await createBoundClient({ bindSession: true });
    const frame: MicrophoneAudioFrame = {
      chunksSent: 1,
      samples: 2_048,
      level: 0.45,
      float32: deterministicSignal(2_048, 83),
      pcm16: new ArrayBuffer(4_096),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    };
    const reference = {
      turnId: 'turn-1',
      playbackId: '18',
      active: false,
      echoRisk: true,
      samples: deterministicSignal(4_096, 43),
      calibrated: false,
    };

    expect(client.sendMicrophoneAudioFrame(frame, reference, 0)).toBe(true);
    expect(client.sendMicrophoneAudioFrame(frame, reference, 85)).toBe(true);
    expect(socket.sentFrames.filter((value) =>
      typeof value === 'string' && JSON.parse(value).type === 'audio_playback_reference_observed',
    )).toHaveLength(1);
  });

  test('keeps delayed output echo protected after the audible source ends', async () => {
    const { client, socket } = await createBoundClient({ bindSession: true });
    const playback = deterministicSignal(14_048, 91);
    const frame: MicrophoneAudioFrame = {
      chunksSent: 1,
      samples: 2_048,
      level: 1,
      float32: Float32Array.from(playback.subarray(8_000, 10_048), (sample) => sample * 0.8),
      pcm16: new ArrayBuffer(4_096),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    };

    expect(client.sendMicrophoneAudioFrame(frame, {
      turnId: 'turn-1',
      playbackId: '18',
      active: false,
      echoRisk: true,
      samples: playback,
    }, 0)).toBe(true);
    expect(parseSentJson(socket.sentFrames[0])).toEqual({
      type: 'audio_echo_risk_observed',
      turn_id: 'turn-1',
      playback_id: '18',
      active: true,
    });
    const hint = parseSentJson(socket.sentFrames[1]);
    expect(hint).toMatchObject({
      type: 'vad_hint',
      speaking: false,
      confidence: 0,
      residual: {
        echo_delay_samples: 4_000,
        reference_valid: true,
        frame_samples: 2_048,
      },
    });
    // stage 1: the echo the detector rejected travels as numbers —
    // this frame is the playback delayed by 4 000 samples, and the estimator
    // reports exactly that against the newest reference sample.
    const residual = typeof hint === 'object' && hint !== null && 'residual' in hint ? hint.residual : null;
    expect(typeof residual === 'object' && residual !== null && 'correlation' in residual ? Number(residual.correlation) : Number.NaN).toBeGreaterThan(0.99);
    expect(typeof residual === 'object' && residual !== null && 'residual_rms' in residual ? Number(residual.residual_rms) : Number.NaN).toBeLessThan(0.01);
    expect(typeof residual === 'object' && residual !== null && 'input_rms' in residual ? Number(residual.input_rms) : Number.NaN).toBeGreaterThan(0.3);
    expect(socket.sentFrames[2]).toBe(frame.pcm16);
  });

  test('does not transmit microphone PCM when echo risk lacks exact ownership', async () => {
    const { client, socket } = await createBoundClient({ bindSession: true });
    const frame: MicrophoneAudioFrame = {
      chunksSent: 1,
      samples: 2_048,
      level: 0.45,
      float32: deterministicSignal(2_048, 51),
      pcm16: new ArrayBuffer(4_096),
      capturedAtPerformanceMs: 0,
      mode: 'live',
    };

    expect(client.sendMicrophoneAudioFrame(frame, {
      turnId: null,
      playbackId: null,
      active: false,
      echoRisk: true,
      samples: new Float32Array(),
      calibrated: false,
    }, 0)).toBe(false);
    expect(socket.sentFrames).toEqual([]);
  });

  test('an old same-turn finish cannot clear a newer observed playback lease', async () => {
    const { client, socket } = await createBoundClient({ bindSession: true });
    expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: 'new' }, true)).toBe(true);
    socket.sentFrames.length = 0;
    socket.sentRaw.length = 0;

    expect(client.finishAudioPlayback('turn-1', 'old')).toBe(true);
    expect(parseSentJson(socket.sentFrames[0])).toEqual({
      type: 'audio_playback_finished',
      turn_id: 'turn-1',
      playback_id: 'old',
    });
    // The newer observed lease stays live and closes explicitly on report(false).
    expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: 'new' }, false)).toBe(true);
    expect(parseSentJson(socket.sentFrames[1])).toEqual({
      type: 'audio_playback_observed',
      turn_id: 'turn-1',
      playback_id: 'new',
      active: false,
    });
  });
});

describe('StreamingAudioPlayer capture alignment', () => {
  test('reports physical playback independently of UI phase', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 0.5 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      expect(player.isPlaybackActive()).toBe(false);
      await player.enqueuePcm16(encodePcm16Base64(10), 10, 'turn-1', '0');
      fake.ctx.currentTime = 1;
      expect(player.isPlaybackActive()).toBe(true);
    } finally {
      fake.restore();
    }
  });

  test('uses bounded defaults when playback limits are not finite', async () => {
    const decodeResolvers: Array<(buffer: AudioBuffer) => void> = [];
    const debug: DiagnosticEntry[] = [];
    const fake = installFakePlaybackContext({
      sampleRate: 10,
      currentTime: 0,
      decodeAudioData: () => new Promise<AudioBuffer>((resolve) => decodeResolvers.push(resolve)),
    });
    try {
      const player = new StreamingAudioPlayer({
        pcmLookaheadSeconds: 0,
        maxBufferedPlaybackSeconds: Number.POSITIVE_INFINITY,
        maxPendingEnqueues: Number.NaN,
      });
      player.onDebug = (event, data) => debug.push({ event, data });

      // Default maxBufferedPlaybackSeconds = 3s: 2.5s fits, next 0.6s triggers backpressure until clock advances.
      expect(await player.enqueuePcm16(encodePcm16Base64(25), 10, 't-buf', '1')).toBeDefined();
      const waiting = player.enqueuePcm16(encodePcm16Base64(6), 10, 't-buf', '2');
      await Promise.resolve();
      await Promise.resolve();
      expect(debug.some((entry) => entry.event === 'pcm_backpressure')).toBe(true);
      fake.ctx.currentTime = 0.5;
      expect(await waiting).toBeDefined();
      player.stop();

      // Default maxPendingEnqueues = 8: 8 WAV decodes admitted, 9th dropped with pending: 8.
      const pending = Array.from({ length: 8 }, (_, i) => player.enqueueBase64Wav('', 't-wav', String(i)));
      const dropped = player.enqueueBase64Wav('', 't-wav', '8');
      await Promise.resolve();
      await Promise.resolve();
      expect(await dropped).toBeUndefined();
      expect(debug).toContainEqual({
        event: 'playback_enqueue_dropped',
        data: { reason: 'pending_decode_limit', pending: 8 },
      });
      player.stop();
      const dummy = createFakeAudioBuffer({ duration: 0.1, sampleRate: 10, getChannelData: () => new Float32Array([0]) });
      for (const resolve of decodeResolvers) resolve(dummy);
      await Promise.all(pending);
    } finally {
      fake.restore();
    }
  });

  test('stamps the playout position of the owner playback at the capture end', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 19.0 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      // Two chunks of turn-1's reply (chunk ids '0' and '1'): 19.0–19.5 s
      // (media 0–500 ms) and 19.5–20.5 s (media 500–1500 ms). Capture end
      // lands at 20.0 s, half a second into the second chunk → 1000 ms of
      // the reply's audio has sounded.
      await player.enqueuePcm16(encodePcm16Base64(5), 10, 'turn-1', '0');
      await player.enqueuePcm16(encodePcm16Base64(10), 10, 'turn-1', '1');
      fake.ctx.currentTime = 20;

      expect(player.getPlaybackReference(1, 10, 20_000)).toMatchObject({
        active: true,
        turnId: 'turn-1',
        playbackId: '1',
        calibrated: true,
        playedMs: 1000,
        mediaChunks: 2,
      });
      // In a scheduling gap after the last chunk the position holds at its end.
      fake.ctx.currentTime = 20.7;
      expect(player.getPlaybackReference(1, 10, 20_700)).toMatchObject({
        active: false,
        echoRisk: true,
        playedMs: 1500,
        mediaChunks: 2,
      });
    } finally {
      fake.restore();
    }
  });

  test('recordPlayback accumulates the media cursor per turn and restarts when the chunk index restarts', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 100, currentTime: 1.0 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0, maxBufferedPlaybackSeconds: 10 });
      await player.enqueuePcm16(encodePcm16Base64(50), 100, 'turn-1', '0');
      await player.enqueuePcm16(encodePcm16Base64(25), 100, 'turn-1', '1');
      fake.ctx.currentTime = 1.25;
      expect(player.getPlaybackReference(1, 100, 1_250)).toMatchObject({ playbackId: '0', playedMs: 250, mediaChunks: 1 });
      fake.ctx.currentTime = 1.625;
      expect(player.getPlaybackReference(1, 100, 1_625)).toMatchObject({ playbackId: '1', playedMs: 625, mediaChunks: 2 });

      fake.ctx.currentTime = 3.0;
      await player.enqueuePcm16(encodePcm16Base64(40), 100, 'turn-2', '2');
      fake.ctx.currentTime = 3.2;
      const turn2Ref = player.getPlaybackReference(1, 100, 3_200);
      expect(turn2Ref).toMatchObject({ playbackId: '2', mediaChunks: 1 });
      expect(turn2Ref.playedMs).toBeCloseTo(200, 5);

      // The same turn's audio restarting at chunk 0 (a new output generation after a cancel) restarts the cursor.
      fake.ctx.currentTime = 4.0;
      await player.enqueuePcm16(encodePcm16Base64(30), 100, 'turn-1', '0');
      fake.ctx.currentTime = 4.15;
      const restartedRef = player.getPlaybackReference(1, 100, 4_150);
      expect(restartedRef).toMatchObject({ playbackId: '0', mediaChunks: 1 });
      expect(restartedRef.playedMs).toBeCloseTo(150, 5);
    } finally {
      fake.restore();
    }
  });

  test('gross finite capture timing fails closed without consuming playback history', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 19.9 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await player.enqueuePcm16(encodePcm16Base64([0.25, 0.5]), 10, 'turn-live', 'live-1');
      fake.ctx.currentTime = 20;

      expect(player.getPlaybackReference(2_048, 24_000, 1_000_000_000)).toMatchObject({
        active: false,
        echoRisk: true,
        turnId: 'turn-live',
        calibrated: false,
      });
      // History remains intact for a subsequent valid capture timestamp.
      expect(player.getPlaybackReference(1, 10, 20_000)).toMatchObject({
        active: true,
        turnId: 'turn-live',
        calibrated: true,
      });
    } finally {
      fake.restore();
    }
  });

  test('bounds producer-owned playback history without capture consumption', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 200, currentTime: 0 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0, maxBufferedPlaybackSeconds: 5 });
      const sample = encodePcm16Base64([0.25]);
      for (let index = 0; index < 300; index += 1) {
        await player.enqueuePcm16(sample, 200, 'turn-retained', index.toString());
      }

      // Latest chunk (299, at 1.495..1.500s) is past the evicted uncalibrated tail and stays calibrated.
      fake.ctx.currentTime = 1.4975;
      expect(player.getPlaybackReference(1, 200, 1_497.5)).toMatchObject({
        active: true,
        turnId: 'turn-retained',
        playbackId: '299',
        calibrated: true,
      });
      // Capture inside the evicted uncalibrated window fails closed without owner identity.
      fake.ctx.currentTime = 0.3;
      const ambiguousReference = player.getPlaybackReference(2_048, 24_000, 300);
      expect(ambiguousReference).toMatchObject({
        echoRisk: true,
        turnId: null,
        playbackId: null,
        calibrated: false,
      });
      installHarnessGlobals();
      try {
        const { client, socket } = await createBoundClient({ bindSession: true });
        expect(client.sendMicrophoneAudioFrame({
          chunksSent: 1,
          samples: 2_048,
          level: 0.45,
          float32: deterministicSignal(2_048, 52),
          pcm16: new ArrayBuffer(4_096),
          capturedAtPerformanceMs: 300,
          mode: 'live',
        }, ambiguousReference, 300)).toBe(false);
        expect(socket.sentFrames).toEqual([]);
      } finally {
        restoreHarnessGlobals();
      }
    } finally {
      fake.restore();
    }
  });

  test('prunes expired playback evidence from the producer lifecycle', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 1_000, currentTime: 0 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await player.enqueuePcm16(encodePcm16Base64([0.25]), 1_000, 'turn-ended', 'ended-1');
      expect(player.getPlaybackReference(1, 1_000, 0.5)).toMatchObject({ active: true, turnId: 'turn-ended' });

      fake.ctx.currentTime = 40;
      fake.sources[0]?.onended?.();
      expect(player.getPlaybackReference(1, 1_000, 40_000)).toMatchObject({
        active: false,
        echoRisk: false,
        turnId: null,
        playbackId: null,
      });
    } finally {
      fake.restore();
    }
  });

  test('aligns playback history to worklet capture time across a stalled main-thread callback', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 9.9 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await player.enqueuePcm16(encodePcm16Base64([0.25, 0.5]), 10, 'turn-stalled', 'stalled-1');
      fake.ctx.currentTime = 20;

      const reference = player.getPlaybackReference(1, 10, 10_000);
      expect(reference.active).toBe(true);
      expect(reference.echoRisk).toBe(false);
      expect(reference.turnId).toBe('turn-stalled');
      expect(Array.from(reference.samples).some((sample) => sample !== 0)).toBe(true);
    } finally {
      fake.restore();
    }
  });

  test('interrupt drops future scheduled PCM but preserves rendered PCM for echo-tail protection', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 9.8 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await player.enqueuePcm16(encodePcm16Base64([0.1, 0.2, 0.3, 0.4]), 10, 'turn-old', 'old-1');
      await player.enqueuePcm16(encodePcm16Base64([0.8, 0.9]), 10, 'turn-future', 'future-1');
      fake.ctx.currentTime = 10;

      player.stop();
      const reference = player.getPlaybackReference(1, 10, 10_000);

      expect(reference.active).toBe(false);
      expect(reference.echoRisk).toBe(true);
      expect(reference.turnId).toBe('turn-old');
      expect(Array.from(reference.samples).some((sample) => sample > 0 && sample < 0.8)).toBe(true);
      expect(Array.from(reference.samples).every((sample) => sample < 0.8)).toBe(true);
    } finally {
      fake.restore();
    }
  });

  test('keeps the old tail owner until future playback actually becomes audible', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 9.4 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0.4, drainLookaheadSeconds: 0.4 });
      await player.enqueuePcm16(encodePcm16Base64([0.1, 0.2]), 10, 'turn-old', 'old-1');
      fake.ctx.currentTime = 10.1;
      fake.sources[0]?.onended?.();
      await player.enqueuePcm16(encodePcm16Base64([0.8, 0.9]), 10, 'turn-future', 'future-1');

      const tail = player.getPlaybackReference(1, 10, 10_100);
      expect(tail).toMatchObject({ active: false, echoRisk: true, turnId: 'turn-old' });

      const audible = player.getPlaybackReference(1, 10, 10_550);
      expect(audible).toMatchObject({ active: true, echoRisk: false, turnId: 'turn-future' });
    } finally {
      fake.restore();
    }
  });

  test('falls back to the current-time clock when getOutputTimestamp is unavailable', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 9.9, hasOutputTimestamp: false });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await player.enqueuePcm16(encodePcm16Base64([0.25, 0.5]), 10, 'turn-fallback', 'fallback-1');
      fake.ctx.currentTime = 10;

      expect(player.getPlaybackReference(1, 10, performance.now())).toMatchObject({
        active: true,
        turnId: 'turn-fallback',
      });
    } finally {
      fake.restore();
    }
  });

  test('resamples source PCM into the exact output-context rate before scheduling', async () => {
    const fake = installFakePlaybackContext({
      sampleRate: 4,
      decodeAudioData: async () => createFakeAudioBuffer({
        duration: 1,
        length: 2,
        sampleRate: 2,
        getChannelData: () => Float32Array.of(0, 1),
      }),
    });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await player.enqueueBase64Wav('', 'turn-resample', '1');
      const rendered = fake.sources[0]?.buffer;
      expect(rendered).not.toBeNull();
      expect(rendered!.sampleRate).toBe(4);
      expect(rendered!.length).toBe(4);
      expect(Array.from(rendered!.getChannelData(0))).toEqual([0, 0.5, 1, 1]);
    } finally {
      fake.restore();
    }
  });

  test('retires completed leases only after the scheduled queue drains', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      const finished: PlaybackLease[] = [];
      let stopped = 0;
      player.onPlaybackFinished = (lease) => { finished.push(lease); };
      player.onStopped = () => { stopped += 1; };

      await player.enqueuePcm16(encodePcm16Base64([0.25]), 10, 'turn-1', '1');
      await player.enqueuePcm16(encodePcm16Base64([0.25]), 10, 'turn-1', '2');
      fake.sources[0]?.onended?.();

      expect(finished).toEqual([]);
      expect(stopped).toBe(0);
      fake.sources[1]?.onended?.();
      expect(finished).toEqual([
        { turnId: 'turn-1', playbackId: '1' },
        { turnId: 'turn-1', playbackId: '2' },
      ]);
      expect(stopped).toBe(1);

      await player.enqueuePcm16(encodePcm16Base64([0.25]), 10, 'turn-1', '3');
      player.stop();
      expect(finished).toEqual([
        { turnId: 'turn-1', playbackId: '1' },
        { turnId: 'turn-1', playbackId: '2' },
        { turnId: 'turn-1', playbackId: '3' },
      ]);
      expect(stopped).toBe(2);

      fake.sources[2]?.onended?.();
      expect(finished).toEqual([
        { turnId: 'turn-1', playbackId: '1' },
        { turnId: 'turn-1', playbackId: '2' },
        { turnId: 'turn-1', playbackId: '3' },
      ]);
      expect(stopped).toBe(2);
    } finally {
      fake.restore();
    }
  });

  test('drops an incoming future buffer at the bounded playback horizon without acknowledging its lease', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 100 });
    try {
      const player = new StreamingAudioPlayer({ maxBufferedPlaybackSeconds: 1, pcmLookaheadSeconds: 0 });
      const finished: PlaybackLease[] = [];
      const debug: DiagnosticEntry[] = [];
      player.onPlaybackFinished = (lease) => finished.push(lease);
      player.onDebug = (event, data) => debug.push({ event, data });

      expect(await player.enqueuePcm16(encodePcm16Base64(75), 100, 'turn-1', '1')).toBeDefined();
      expect(await player.enqueuePcm16(encodePcm16Base64(110), 100, 'turn-1', '2')).toBeUndefined();
      const emptyPlayer = new StreamingAudioPlayer({ maxBufferedPlaybackSeconds: 1, pcmLookaheadSeconds: 0.5 });
      expect(await emptyPlayer.enqueuePcm16(encodePcm16Base64(75), 100, 'turn-2', '1')).toBeUndefined();
      expect(finished).toEqual([]);
      expect(debug).toContainEqual({
        event: 'pcm_dropped',
        data: expect.objectContaining({ reason: 'buffered_playback_limit', bufferAhead: 0.75 }),
      });
    } finally {
      fake.restore();
    }
  });

  test('waits for bounded playback capacity instead of dropping a future buffer', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 100 });
    try {
      const player = new StreamingAudioPlayer({ maxBufferedPlaybackSeconds: 1, pcmLookaheadSeconds: 0 });
      const debug: string[] = [];
      player.onDebug = (event) => debug.push(event);
      const chunk = encodePcm16Base64(75);

      expect(await player.enqueuePcm16(chunk, 100, 'turn-wait', '1')).toBeDefined();
      const waiting = player.enqueuePcm16(chunk, 100, 'turn-wait', '2');
      await Promise.resolve();
      await Promise.resolve();
      fake.ctx.currentTime = 0.5;

      expect(await waiting).toBeDefined();
      expect(fake.starts).toEqual([0, 0.75]);
      expect(debug).toContain('pcm_backpressure');
      expect(debug).not.toContain('pcm_dropped');

      const cancelled = player.enqueuePcm16(chunk, 100, 'turn-wait', '3');
      await Promise.resolve();
      await Promise.resolve();
      player.stop();
      expect(await cancelled).toBeUndefined();
      expect(fake.starts).toEqual([0, 0.75]);
    } finally {
      fake.restore();
    }
  });

  test('does not apply the pending decode limit to bounded PCM frames', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 24_000 });
    try {
      const debug: string[] = [];
      const player = new StreamingAudioPlayer({
        maxBufferedPlaybackSeconds: 0.5,
        maxPendingEnqueues: 2,
        pcmLookaheadSeconds: 0,
      });
      player.onDebug = (event) => debug.push(event);

      const pcm = btoa('\0'.repeat(2_400));
      const pending = Array.from({ length: 4 }, (_, index) =>
        player.enqueuePcm16(pcm, 24_000, 'turn-1', String(index + 1)),
      );
      const leases = await Promise.all(pending);

      expect(leases.every((lease) => lease !== undefined)).toBe(true);
      expect(fake.starts).toHaveLength(4);
      expect(debug).not.toContain('playback_enqueue_dropped');
    } finally {
      fake.restore();
    }
  });

  test('keeps a five-second producer burst contiguous inside a six-second bounded horizon', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 24_000 });
    try {
      const player = new StreamingAudioPlayer({ maxBufferedPlaybackSeconds: 6, pcmLookaheadSeconds: 0 });
      const debug: string[] = [];
      const chunkDuration = 2_048 / 24_000;
      const chunk = encodePcm16Base64(2_048);
      player.onDebug = (event) => debug.push(event);

      for (let index = 0; index < 59; index += 1) {
        expect(await player.enqueuePcm16(chunk, 24_000, 'turn-burst', String(index))).toBeDefined();
      }

      expect(fake.starts).toHaveLength(59);
      for (let index = 1; index < fake.starts.length; index += 1) {
        expect(fake.starts[index] - fake.starts[index - 1]).toBeCloseTo(chunkDuration, 10);
      }
      expect(debug).not.toContain('pcm_dropped');
    } finally {
      fake.restore();
    }
  });

  test('emits one stopped notification when stop is repeated', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 9.8 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      let notifications = 0;
      const finished: PlaybackLease[] = [];
      player.onPlaybackFinished = (lease) => { finished.push(lease); };
      player.onStopped = () => { notifications += 1; };

      await player.enqueuePcm16(encodePcm16Base64([0.1, 0.2, 0.3, 0.4]), 10, 'turn-stop', 'stop-1');
      fake.ctx.currentTime = 10;

      player.stop();
      player.stop();

      expect(notifications).toBe(1);
      expect(finished).toEqual([{ turnId: 'turn-stop', playbackId: 'stop-1' }]);
    } finally {
      fake.restore();
    }
  });
});

describe('MicrophonePcmStreamer lifecycle', () => {
  test('binds an explicit physical input channel into mono worklet input', async () => {
    const splitterConnects: Array<{ output?: number; input?: number }> = [];
    const capturedBlobs: Blob[] = [];
    const workletOptions: Array<AudioWorkletNodeOptions | undefined> = [];
    const track = {
      readyState: 'live',
      getSettings: () => ({ channelCount: 2 }),
      stop() { this.readyState = 'ended'; },
      addEventListener() {},
      removeEventListener() {},
    };
    const fakeCapture = installFakeCaptureAudioContext({
      tracks: [track],
      analyser: { fftSize: 256, smoothingTimeConstant: 0.8 },
      onSplitterConnect: (output, input) => { splitterConnects.push({ output, input }); },
      onWorkletCreate: (_node, options) => { workletOptions.push(options); },
      createObjectURL: (blob) => {
        if (blob instanceof Blob) capturedBlobs.push(blob);
        return 'blob:fake-worklet';
      },
      revokeObjectURL: () => {},
    });
    try {
      const streamer = new MicrophonePcmStreamer({ inputChannel: 2 });
      expect(await streamer.start()).toBe(true);
      expect(splitterConnects).toEqual([{ output: 1, input: 0 }]);
      expect(workletOptions).toEqual([{ channelCount: 1, channelCountMode: 'explicit', channelInterpretation: 'discrete' }]);
      expect(capturedBlobs).toHaveLength(1);
      expect(await capturedBlobs[0].text()).toContain('const samples = input[0];');
      streamer.stop();
      expect(() => new MicrophonePcmStreamer({ inputChannel: 0 })).toThrow();
      expect(() => new MicrophonePcmStreamer({ inputChannel: 1.5 })).toThrow();
    } finally {
      fakeCapture.restore();
    }
  });

  test('keeps portable browser processing defaults for local Input 1 capture', async () => {
    let requested: MediaStreamConstraints | undefined;
    let resolveStream!: (stream: MediaStream) => void;
    const stream = createFakeMediaStream([{ stop() {} }]);
    const originalNavigator = globalThis.navigator;
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        mediaDevices: {
          getUserMedia: (constraints: MediaStreamConstraints) => {
            requested = constraints;
            return new Promise<MediaStream>((resolve) => { resolveStream = resolve; });
          },
        },
      },
    });
    try {
      const streamer = new MicrophonePcmStreamer({ deviceId: 'local-microphone', inputChannel: 1 });
      const starting = streamer.start();
      streamer.stop();
      resolveStream(stream);

      expect(await starting).toBe(false);
      expect(requested?.audio).toMatchObject({
        deviceId: { exact: 'local-microphone' },
        echoCancellation: true,
        noiseSuppression: true,
        autoGainControl: true,
      });
      const audioConstraints = requested?.audio;
      expect(
        typeof audioConstraints === 'object' && audioConstraints !== null
          ? audioConstraints.channelCount
          : undefined,
      ).toBeUndefined();
    } finally {
      Object.defineProperty(globalThis, 'navigator', {
        configurable: true,
        value: originalNavigator,
      });
    }
  });

  test('retires physical tracks before fallible graph teardown and retains failed handles for retry', async () => {
    const calls: string[] = [];
    let disconnectAttempts = 0;
    const track = {
      readyState: 'live',
      getSettings: () => ({ channelCount: 1 }),
      stop() {
        calls.push('track-stop');
        this.readyState = 'ended';
      },
      addEventListener() {},
      removeEventListener() {},
    };
    const fakeCapture = installFakeCaptureAudioContext({
      tracks: [track],
      analyser: { fftSize: 256, smoothingTimeConstant: 0.8 },
      onWorkletDisconnect: () => {
        calls.push('worklet-disconnect');
        if (++disconnectAttempts === 1) throw new Error('worklet disconnect failed');
      },
      createObjectURL: () => 'blob:fake-worklet',
      revokeObjectURL: () => {},
    });
    try {
      const streamer = new MicrophonePcmStreamer();
      expect(await streamer.start()).toBe(true);

      expect(() => streamer.stop()).toThrow();
      expect(calls).toEqual(['track-stop', 'worklet-disconnect']);

      expect(() => streamer.stop()).not.toThrow();
      expect(calls).toEqual(['track-stop', 'worklet-disconnect', 'worklet-disconnect']);

      expect(() => streamer.stop()).not.toThrow();
      expect(calls).toEqual(['track-stop', 'worklet-disconnect', 'worklet-disconnect']);
    } finally {
      fakeCapture.restore();
    }
  });

  test('rejects capture that cannot prove the selected physical input channel', async () => {
    const track = {
      stopped: false,
      getSettings: () => ({ channelCount: 1 }),
      stop() { this.stopped = true; },
    };
    const stream = createFakeMediaStream([track]);
    const originalNavigator = globalThis.navigator;
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: { mediaDevices: { getUserMedia: async () => stream } },
    });
    try {
      const streamer = new MicrophonePcmStreamer({ inputChannel: 2 });
      await expect(streamer.start()).rejects.toThrow(
        'microphone did not prove physical input channel 2',
      );
      expect(track.stopped).toBe(true);
    } finally {
      Object.defineProperty(globalThis, 'navigator', {
        configurable: true,
        value: originalNavigator,
      });
    }
  });

  test('admits Input 1 before WebKit publishes optional channel settings', async () => {
    const fakeCapture = installFakeCaptureAudioContext({
      tracks: [{ getSettings: () => ({}), stop() {} }],
      analyser: { channelCount: 2, channelCountMode: 'max', channelInterpretation: 'speakers' },
    });
    try {
      const streamer = new MicrophonePcmStreamer({ inputChannel: 1 });
      await expect(streamer.start()).resolves.toBe(true);
      streamer.stop();
    } finally {
      fakeCapture.restore();
    }
  });

  test('rejects incomplete, mismatched, or ambiguous microphone receipts', async () => {
    const originalNavigator = globalThis.navigator;
    const cases = [
      {
        options: { inputChannel: 1, deviceId: 'selected-device' },
        tracks: [{
          getSettings: () => ({ channelCount: 2, deviceId: 'other-device' }),
          stopped: false,
          stop() { this.stopped = true; },
        }],
      },
      {
        options: { inputChannel: 1 },
        tracks: [
          { getSettings: () => ({ channelCount: 2 }), stopped: false, stop() { this.stopped = true; } },
          { getSettings: () => ({ channelCount: 2 }), stopped: false, stop() { this.stopped = true; } },
        ],
      },
    ];
    try {
      for (const testCase of cases) {
        const stream = createFakeMediaStream(testCase.tracks);
        Object.defineProperty(globalThis, 'navigator', {
          configurable: true,
          value: { mediaDevices: { getUserMedia: async () => stream } },
        });
        const streamer = new MicrophonePcmStreamer(testCase.options);
        await expect(streamer.start()).rejects.toThrow('microphone did not prove physical input channel 1');
        expect(testCase.tracks.every((track) => track.stopped)).toBe(true);
      }
    } finally {
      Object.defineProperty(globalThis, 'navigator', { configurable: true, value: originalNavigator });
    }
  });

  test('splits the admitted native layout and routes only the selected physical channel', async () => {
    const splitterConnections: Array<[number | undefined, number | undefined]> = [];
    let splitterOutputs = 0;
    let workletOptions: AudioWorkletNodeOptions | undefined;
    const fakeCapture = installFakeCaptureAudioContext({
      tracks: [{ getSettings: () => ({ channelCount: 2 }), stop() {} }],
      analyser: { channelCount: 2, channelCountMode: 'max', channelInterpretation: 'speakers' },
      onSplitterCreate: (outputs) => { splitterOutputs = outputs; },
      onSplitterConnect: (output, input) => { splitterConnections.push([output, input]); },
      onWorkletCreate: (_node, options) => { workletOptions = options; },
    });
    try {
      const streamer = new MicrophonePcmStreamer({ inputChannel: 2 });
      expect(await streamer.start()).toBe(true);
      expect(splitterOutputs).toBe(2);
      expect(splitterConnections).toContainEqual([1, 0]);
      expect(workletOptions).toMatchObject({
        channelCount: 1,
        channelCountMode: 'explicit',
        channelInterpretation: 'discrete',
      });
      streamer.stop();
    } finally {
      fakeCapture.restore();
    }
  });

  test('stop invalidates an in-flight getUserMedia start before it can publish capture', async () => {
    let resolveStream!: (stream: MediaStream) => void;
    const track = { stopped: false, stop() { this.stopped = true; } };
    const stream = createFakeMediaStream([track]);
    const originalNavigator = globalThis.navigator;
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        mediaDevices: {
          getUserMedia: () => new Promise<MediaStream>((resolve) => { resolveStream = resolve; }),
        },
      },
    });
    try {
      const streamer = new MicrophonePcmStreamer();
      const starting = streamer.start();
      streamer.stop();
      resolveStream(stream);

      expect(await starting).toBe(false);
      expect(track.stopped).toBe(true);
    } finally {
      Object.defineProperty(globalThis, 'navigator', {
        configurable: true,
        value: originalNavigator,
      });
    }
  });

  test('a stopped worklet cannot publish into a later capture generation', async () => {
    const fakeCapture = installFakeCaptureAudioContext({
      getUserMedia: async () => createFakeMediaStream([{ getSettings: () => ({ channelCount: 1 }), stop() {} }]),
    });
    try {
      const frames: MicrophoneAudioFrame[] = [];
      const streamer = new MicrophonePcmStreamer({ sendChunkSamples: 2 });
      streamer.onAudioFrame((frame) => frames.push(frame));
      expect(await streamer.start(false)).toBe(true);
      const staleCallback = fakeCapture.worklets[0].port.onmessage;
      streamer.stop();
      expect(await streamer.start(true)).toBe(true);

      staleCallback?.(new MessageEvent('message', { data: Float32Array.of(0.5, -0.5) }));
      expect(frames).toEqual([]);
      streamer.stop();
    } finally {
      fakeCapture.restore();
    }
  });
});

describe('VoiceGatewayClient local diagnostics', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('forwards trace events and contains asynchronous sink rejection', async () => {
    const received: DiagnosticEntry[] = [];
    const { client } = await createBoundClient({
      clientOptions: {
        onTrace: async (event, data) => {
          received.push({ event, data });
          throw new Error('trace sink failed');
        },
      },
    });

    client.trace('playback_ready', { queued: 3 });
    await flushHarnessTick();

    expect(received).toEqual([{ event: 'playback_ready', data: { queued: 3 } }]);
  });

  test('does not mutate the future session model when a switch request is offline', async () => {
    const { client, socket } = await createBoundClient({
      clientOptions: { model: 'confirmed-model' },
      bindSession: true,
    });
    socket.readyState = WebSocket.CONNECTING;

    expect(client.switchModel('unsent-model')).toBe(false);
    expect(socket.sentJson()).toEqual([]);

    socket.readyState = WebSocket.OPEN;
    expect(client.switchModel('pending-model')).toBe(true);
    expect(socket.sentJson()).toEqual([{ type: 'switch_model', model: 'pending-model' }]);

    // Reconnecting without a model_changed confirmation keeps the prior confirmed model.
    client.reconnect();
    const nextSocket = harnessSockets().at(-1)!;
    nextSocket.onopen?.();
    await completeHarnessHandshake(nextSocket);
    expect(nextSocket.sentJson().find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'start_session')).toMatchObject({
      type: 'start_session',
      model: 'confirmed-model',
    });
  });

  test('binds Persona and voice independently into the replacement session request', async () => {
    const { client, socket } = await createBoundClient({
      clientOptions: {
        persona: 'alex-grant',
        voice: 'onyx-daniel',
        workspaceOverride: 'catalog/agents/operator',
      },
      bindSession: true,
    });

    expect(client.switchPersonaVoice('mira-chen', 'sarah-isabella')).toBe(true);
    expect(socket.sentJson()).toEqual([{ type: 'end_session' }]);
    const replacement = harnessSockets().at(-1)!;
    expect(replacement).not.toBe(socket);
    replacement.onopen?.();
    await completeHarnessHandshake(replacement);
    expect(replacement.sentJson().find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'start_session')).toMatchObject({
      type: 'start_session',
      persona: 'mira-chen',
      voice: 'sarah-isabella',
      workspace: 'catalog/agents/operator',
    });
  });

  test('does not mutate Persona or voice when a replacement session cannot start', async () => {
    const { client, socket } = createOpenedClient({
      clientOptions: { persona: 'alex-grant', voice: 'onyx-daniel' },
    });

    expect(client.switchPersonaVoice('mira-chen', 'sarah-isabella')).toBe(false);
    await completeHarnessHandshake(socket);
    expect(socket.sentJson().find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'start_session')).toMatchObject({
      type: 'start_session',
      persona: 'alex-grant',
      voice: 'onyx-daniel',
    });
  });

  test('rolls a rejected Persona and voice request back to the last confirmed authority', async () => {
    const { client, socket, events } = await createBoundClient({
      clientOptions: { persona: 'alex-grant', voice: 'onyx-daniel' },
      bindSession: true,
    });

    expect(client.switchPersonaVoice('mira-chen', 'sarah-isabella')).toBe(true);
    const pendingSocket = harnessSockets().at(-1)!;
    expect(pendingSocket).not.toBe(socket);
    pendingSocket.onopen?.();
    await completeHarnessHandshake(pendingSocket);
    pendingSocket.sentRaw.length = 0;
    events.length = 0;

    pendingSocket.receive({ type: 'error', code: 'unknown_voice', message: 'voice unavailable' });
    await flushHarnessTick();

    expect(events).toEqual([
      { type: 'pending_profile_selection', selection: null },
      { type: 'error', message: 'unknown_voice: voice unavailable', code: 'unknown_voice' },
    ]);
    expect(pendingSocket.sentJson()).toEqual([{ type: 'end_session' }]);
    const rollbackSocket = harnessSockets().at(-1)!;
    expect(rollbackSocket).not.toBe(pendingSocket);
    rollbackSocket.onopen?.();
    await completeHarnessHandshake(rollbackSocket);
    expect(rollbackSocket.sentJson().find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'start_session')).toMatchObject({
      type: 'start_session',
      persona: 'alex-grant',
      voice: 'onyx-daniel',
    });
  });

  test('maps effective Gateway voice provenance into a typed client event', async () => {
    const { socket, events } = await createBoundClient({
      clientOptions: { persona: 'alex-grant' },
      bindSession: true,
    });

    socket.receive({
      type: 'voice_profiles_available',
      personas: [{
        id: 'alex-grant',
        display_name: 'Alex Grant',
        voices: [{ id: 'onyx-daniel', label: 'Onyx Daniel', description: null }],
        default_voice: 'onyx-daniel',
      }],
      current_persona: 'alex-grant',
      current_voice: 'onyx-daniel',
      current_voice_label: 'Onyx Daniel',
      voice_source: 'persona-manifest',
      voice_selection_locked: false,
    });
    await flushHarnessTick();

    expect(events).toEqual([{
      type: 'voice_profiles_available',
      personas: [{
        id: 'alex-grant',
        displayName: 'Alex Grant',
        voices: [{ id: 'onyx-daniel', label: 'Onyx Daniel', description: null }],
        defaultVoice: 'onyx-daniel',
      }],
      currentPersona: 'alex-grant',
      currentVoice: 'onyx-daniel',
      currentVoiceLabel: 'Onyx Daniel',
      voiceSource: 'persona-manifest',
      selectionLocked: false,
    }]);
  });
});

describe('StreamingAudioPlayer asynchronous lifecycle', () => {
  function fakeBuffer(label: string) {
    return createFakeAudioBuffer({
      duration: 1,
      length: 1,
      sampleRate: 24_000,
      getChannelData: () => Float32Array.of(label === 'first' ? 0.1 : 0.2),
    });
  }

  test('stop invalidates a pending WAV decode before it can schedule stale playback', async () => {
    let resolveDecode!: (buffer: AudioBuffer) => void;
    const starts: string[] = [];
    const fake = installFakePlaybackContext({
      sampleRate: 24_000,
      decodeAudioData: () => new Promise<AudioBuffer>((resolve) => { resolveDecode = resolve; }),
      onStart: () => { starts.push('old'); },
    });
    try {
      const player = new StreamingAudioPlayer();
      const pending = player.enqueueBase64Wav('', 'old', 'old-1');
      await Promise.resolve();
      await Promise.resolve();
      player.stop();
      resolveDecode(fakeBuffer('first'));
      await pending;

      expect(starts).toEqual([]);
    } finally {
      fake.restore();
    }
  });

  test('bounds pending decode work before it can accumulate behind a stalled decode', async () => {
    let resolveDecode!: (buffer: AudioBuffer) => void;
    const debug: DiagnosticEntry[] = [];
    const fake = installFakePlaybackContext({
      sampleRate: 24_000,
      decodeAudioData: () => new Promise<AudioBuffer>((resolve) => { resolveDecode = resolve; }),
    });
    try {
      const player = new StreamingAudioPlayer({ maxPendingEnqueues: 1 });
      player.onDebug = (event, data) => debug.push({ event, data });

      const first = player.enqueueBase64Wav('', 'turn-1', '1');
      const dropped = player.enqueueBase64Wav('', 'turn-1', '2');
      await Promise.resolve();
      await Promise.resolve();

      expect(await dropped).toBeUndefined();
      expect(debug).toContainEqual({
        event: 'playback_enqueue_dropped',
        data: { reason: 'pending_decode_limit', pending: 1 },
      });
      resolveDecode(fakeBuffer('first'));
      await first;
    } finally {
      fake.restore();
    }
  });

  test('stop releases an unresolved decode admission without letting its late completion consume the new generation budget', async () => {
    const decodeResolvers: Array<(buffer: AudioBuffer) => void> = [];
    const fake = installFakePlaybackContext({
      sampleRate: 24_000,
      decodeAudioData: () => new Promise<AudioBuffer>((resolve) => decodeResolvers.push(resolve)),
    });
    try {
      const player = new StreamingAudioPlayer({ maxPendingEnqueues: 1 });
      const stale = player.enqueueBase64Wav('', 'turn-old', 'old');
      await Promise.resolve();
      await Promise.resolve();
      player.stop();
      const current = player.enqueueBase64Wav('', 'turn-current', 'current');
      await Promise.resolve();
      await Promise.resolve();

      expect(decodeResolvers).toHaveLength(2);
      decodeResolvers[0](fakeBuffer('first'));
      await stale;
      expect(player.enqueueBase64Wav('', 'turn-current', 'dropped')).toBeDefined();
      decodeResolvers[1](fakeBuffer('second'));
      await current;
    } finally {
      fake.restore();
    }
  });

  test('serializes WAV decode and scheduling in receive order', async () => {
    const decodeResolvers: Array<(buffer: AudioBuffer) => void> = [];
    const fake = installFakePlaybackContext({
      sampleRate: 24_000,
      decodeAudioData: () => new Promise<AudioBuffer>((resolve) => decodeResolvers.push(resolve)),
    });
    try {
      const player = new StreamingAudioPlayer();
      const first = player.enqueueBase64Wav('', 'first', 'first-1');
      const second = player.enqueueBase64Wav('', 'second', 'second-1');
      await Promise.resolve();
      await Promise.resolve();
      expect(decodeResolvers).toHaveLength(1);
      decodeResolvers[0](fakeBuffer('first'));
      await first;
      await Promise.resolve();
      await Promise.resolve();
      expect(decodeResolvers).toHaveLength(2);
      decodeResolvers[1](fakeBuffer('second'));
      await second;

      expect(fake.starts).toEqual([0, 1]);
    } finally {
      fake.restore();
    }
  });

  test('waits for asynchronous PCM admission before consuming the next gateway frame', async () => {
    installHarnessGlobals();
    try {
      let releaseFirst!: () => void;
      const firstAdmission = new Promise<void>((resolve) => { releaseFirst = resolve; });
      const observed: string[] = [];
      const { client, socket } = await createBoundClient({ bindSession: true });
      client.onEvent(async (event) => {
        if (event.type !== 'audio_pcm') return;
        observed.push(event.playbackId);
        if (event.playbackId === '1') await firstAdmission;
      });
      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([0, 0]).buffer);
      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '2', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([1, 0]).buffer);
      await flushHarnessTick();

      expect(observed).toEqual(['1']);
      releaseFirst();
      await flushHarnessTick();
      expect(observed).toEqual(['1', '2']);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('dispatches urgent reset ahead of blocked PCM and retires queued pre-reset media', async () => {
    installHarnessGlobals();
    try {
      let releaseAdmission!: () => void;
      const admission = new Promise<void>((resolve) => { releaseAdmission = resolve; });
      const observed: string[] = [];
      const { client, socket } = await createBoundClient({ bindSession: true });
      client.onEvent(async (event) => {
        if (event.type === 'audio_pcm') {
          observed.push(`pcm:${event.playbackId}`);
          if (event.playbackId === '1') await admission;
        } else if (event.type === 'audio_reset') {
          observed.push('reset');
        }
      });
      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([0, 0]).buffer);
      await flushHarnessTick();
      expect(observed).toEqual(['pcm:1']);
      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '2', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([1, 0]).buffer);
      socket.receive({ type: 'audio_reset', reason: 'interrupted' });
      await flushHarnessTick();

      expect(observed).toEqual(['pcm:1', 'reset']);
      releaseAdmission();
      await flushHarnessTick();
      expect(observed).toEqual(['pcm:1', 'reset']);
      // Pending audio metadata was cleared: a fresh chunk pair arrives cleanly without 4002 mismatch.
      socket.receive({ type: 'audio_chunk', turn_id: 'turn-2', index: '3', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([2, 0]).buffer);
      await flushHarnessTick();
      expect(observed).toEqual(['pcm:1', 'reset', 'pcm:3']);
      expect(socket.closes).toEqual([]);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('invokes every urgent reset handler when an earlier handler throws synchronously', async () => {
    installHarnessGlobals();
    try {
      const observed: string[] = [];
      const { client, socket } = await createBoundClient({ bindSession: true });
      client.onEvent((event) => {
        if (event.type === 'audio_reset') throw new Error('reset handler failed');
      });
      client.onEvent((event) => {
        if (event.type === 'audio_reset' && event.reason === 'interrupted') observed.push('playback-reset');
      });

      socket.receive({ type: 'audio_reset', reason: 'interrupted' });
      await flushHarnessTick();
      expect(observed).toEqual(['playback-reset']);
      expect(socket.closes).toEqual([[4011, 'gateway message processing failed']]);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('bounds concurrent PCM enqueue payloads while playback capacity is blocked', async () => {
    let resumeContext!: () => void;
    const debug: DiagnosticEntry[] = [];
    const fake = installFakePlaybackContext({
      sampleRate: 24_000,
      state: 'suspended',
      resume: () => new Promise<void>((resolve) => { resumeContext = resolve; }),
    });
    try {
      const player = new StreamingAudioPlayer({ maxPendingPcmEnqueues: 1 });
      player.onDebug = (event, data) => debug.push({ event, data });

      const first = player.enqueuePcm16(btoa('\0\0'), 24_000, 'turn-1', '1');
      await Promise.resolve();
      const rejected = player.enqueuePcm16(btoa('\0\0'), 24_000, 'turn-1', '2');
      await Promise.resolve();

      expect(debug).toContainEqual({
        event: 'playback_enqueue_dropped',
        data: { reason: 'pending_pcm_limit', pending: 1 },
      });
      expect(await rejected).toBeUndefined();
      player.stop();
      resumeContext();
      await first;
    } finally {
      fake.restore();
    }
  });

  test('rejects a second audio metadata frame before the first binary payload', async () => {
    installHarnessGlobals();
    try {
      const { client, socket, events } = await createBoundClient({ bindSession: true });
      socket.receive({
        type: 'audio_chunk',
        turn_id: 'turn-1',
        index: '1',
        byte_len: 2,
        sample_rate_hz: 24_000,
        channels: 1,
      });
      socket.receive({
        type: 'audio_chunk',
        turn_id: 'turn-1',
        index: '2',
        byte_len: 2,
        sample_rate_hz: 24_000,
        channels: 1,
      });
      await flushHarnessTick();

      expect(socket.closes).toEqual([[4002, 'uncorrelated audio metadata']]);
      expect(events).toContainEqual({
        type: 'error',
        message: 'audio_chunk_mismatch: metadata arrived before prior binary payload',
      });
      // Reconnect starts with clean pending metadata: a fresh chunk pair succeeds.
      client.reconnect();
      const nextSocket = harnessSockets().at(-1)!;
      nextSocket.onopen?.();
      await completeHarnessHandshake(nextSocket, { owner: { ...HARNESS_OWNER, lease_generation: 2 }, bindSession: true });
      nextSocket.receive({ type: 'audio_chunk', turn_id: 'turn-2', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      nextSocket.receiveRaw(new Uint8Array([0, 0]).buffer);
      await flushHarnessTick();
      expect(nextSocket.closes).toEqual([]);
    } finally {
      restoreHarnessGlobals();
    }
  });

  for (const outcome of ['resolve', 'reject', 'reset', 'successor'] as const) {
    test(`gateway queue reclaims exact accounting after ${outcome}`, async () => {
      installHarnessGlobals();
      let release!: () => void;
      let entered!: () => void;
      let releaseSuccessor!: () => void;
      let successorEntered!: () => void;
      const held = new Promise<void>((resolve) => { release = resolve; });
      const started = new Promise<void>((resolve) => { entered = resolve; });
      const successorHeld = new Promise<void>((resolve) => { releaseSuccessor = resolve; });
      const successorStarted = new Promise<void>((resolve) => { successorEntered = resolve; });
      const observed: string[] = [];
      const meta = (index: string) => ({ type: 'audio_chunk', turn_id: 'turn', index, byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      const payload = () => new Uint8Array([0, 0]).buffer;
      const secondMetaBytes = JSON.stringify(meta('2')).length * 2;
      try {
        const { client, socket } = await createBoundClient({ bindSession: true });
        client.onEvent(async (event) => {
          if (event.type === 'audio_reset') { observed.push('reset'); return; }
          if (event.type !== 'audio_pcm') return;
          observed.push(event.playbackId);
          if (event.playbackId === '1') {
            entered();
            await held;
            if (outcome === 'reject') throw new Error('controlled PCM rejection');
          }
          if (event.playbackId === '3') { successorEntered(); await successorHeld; }
        });
        const pending = (target: unknown) => [
          Reflect.get(client, 'pendingGatewayMessageCounts').get(target),
          Reflect.get(client, 'pendingGatewayMessageBytes').get(target),
        ];
        let successor: ReturnType<typeof harnessSockets>[number] | undefined;
        try {
          socket.receive(meta('1'));
          socket.receiveRaw(payload());
          await started;
          socket.receive(meta('2'));
          socket.receiveRaw(payload());
          expect(pending(socket)).toEqual([3, 2 + secondMetaBytes + 2]);
          if (outcome === 'reset') {
            socket.receive({ type: 'audio_reset', reason: 'test' });
            await flushHarnessTick();
            expect(observed).toEqual(['1', 'reset']);
            expect(pending(socket)).toEqual([3, 2 + secondMetaBytes + 2]);
          }
          if (outcome === 'successor') {
            client.reconnect();
            successor = harnessSockets().at(-1)!;
            successor.onopen?.();
            await completeHarnessHandshake(successor, { owner: { ...HARNESS_OWNER, lease_generation: 2 }, bindSession: true });
            successor.receive(meta('3'));
            successor.receiveRaw(payload());
            await successorStarted;
            expect(pending(successor)).toEqual([1, 2]);
          }
          release();
          await flushHarnessTick();
          expect(pending(socket)).toEqual([undefined, undefined]);
          if (outcome === 'successor' && successor) {
            expect(pending(successor)).toEqual([1, 2]);
            releaseSuccessor();
            await flushHarnessTick();
            expect(pending(successor)).toEqual([undefined, undefined]);
            expect(observed).toEqual(['1', '3']);
          } else if (outcome === 'reject') {
            expect(socket.closes).toEqual([[4011, 'gateway message processing failed']]);
            expect(observed).toEqual(['1', 'reset']);
            client.reconnect();
            successor = harnessSockets().at(-1)!;
            successor.onopen?.();
            await completeHarnessHandshake(successor, { owner: { ...HARNESS_OWNER, lease_generation: 2 }, bindSession: true });
          } else {
            expect(observed).toEqual(outcome === 'reset' ? ['1', 'reset'] : ['1', '2']);
          }
          const activeSocket = successor ?? socket;
          activeSocket.receive(meta('4'));
          activeSocket.receiveRaw(payload());
          await flushHarnessTick();
          expect(observed[observed.length - 1]).toBe('4');
          expect(pending(activeSocket)).toEqual([undefined, undefined]);
          if (outcome !== 'reject') {
            expect(socket.closes.filter(([code]) => code !== undefined && code !== 1000)).toEqual([]);
          }
          if (successor) expect(successor.closes).toEqual([]);
        } finally {
          release();
          releaseSuccessor();
          await flushHarnessTick();
        }
      } finally {
        restoreHarnessGlobals();
      }
    });
  }

  test('fails closed when blocked PCM admission fills the raw gateway message queue', async () => {
    installHarnessGlobals();
    let releaseAdmission!: () => void;
    let entered!: () => void;
    const admission = new Promise<void>((resolve) => { releaseAdmission = resolve; });
    const started = new Promise<void>((resolve) => { entered = resolve; });
    try {
      const { client, socket } = await createBoundClient({ bindSession: true });
      client.onEvent(async (event) => {
        if (event.type === 'audio_pcm' && event.playbackId === '1') {
          entered();
          await admission;
        }
      });

      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([0, 0]).buffer);
      await started;
      const padFrame = JSON.stringify({ type: 'phase', phase: 'idle' });
      for (let i = 0; i < 4_095; i += 1) socket.receiveRaw(padFrame);
      expect(socket.closes).toEqual([]);
      socket.receiveRaw(padFrame);
      await flushHarnessTick();

      expect(socket.closes).toEqual([[4013, 'gateway message queue full']]);
    } finally {
      releaseAdmission();
      await flushHarnessTick();
      restoreHarnessGlobals();
    }
  });

  test('admits the observed 287-chunk long response inside the default raw queue bound', async () => {
    installHarnessGlobals();
    let releaseAdmission!: () => void;
    let entered!: () => void;
    const admission = new Promise<void>((resolve) => { releaseAdmission = resolve; });
    const started = new Promise<void>((resolve) => { entered = resolve; });
    try {
      let observed = 0;
      const { client, socket } = await createBoundClient({ bindSession: true });
      client.onEvent(async (event) => {
        if (event.type !== 'audio_pcm') return;
        observed += 1;
        if (event.playbackId === '0') {
          entered();
          await admission;
        }
      });

      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '0', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([0, 0]).buffer);
      await started;
      for (let index = 1; index < 287; index += 1) {
        socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: String(index), byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
        socket.receiveRaw(new Uint8Array([index & 0xff, 0]).buffer);
      }
      await flushHarnessTick();

      expect(socket.closes).toEqual([]);
      releaseAdmission();
      await flushHarnessTick();
      expect(observed).toBe(287);
    } finally {
      releaseAdmission();
      restoreHarnessGlobals();
    }
  });

  test('fails closed when blocked gateway messages exceed the pending byte bound', async () => {
    installHarnessGlobals();
    let releaseAdmission!: () => void;
    let entered!: () => void;
    const admission = new Promise<void>((resolve) => { releaseAdmission = resolve; });
    const started = new Promise<void>((resolve) => { entered = resolve; });
    try {
      const { client, socket } = await createBoundClient({ bindSession: true });
      client.onEvent(async (event) => {
        if (event.type === 'audio_pcm' && event.playbackId === '1') {
          entered();
          await admission;
        }
      });

      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([0, 0]).buffer);
      await started;
      socket.receiveRaw(new ArrayBuffer(8 * 1024 * 1024));
      expect(socket.closes).toEqual([]);
      socket.receiveRaw(new ArrayBuffer(8 * 1024 * 1024));
      await flushHarnessTick();

      expect(socket.closes).toEqual([[4013, 'gateway message queue full']]);
    } finally {
      releaseAdmission();
      await flushHarnessTick();
      restoreHarnessGlobals();
    }
  });

  test('non-finite capture timing preserves history and fails closed to echo risk', async () => {
    const fake = installFakePlaybackContext({
      sampleRate: 2,
      currentTime: 0,
      outputTimestamp: () => ({ contextTime: 1, performanceTime: 100 }),
    });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0 });
      await player.enqueuePcm16(encodePcm16Base64([0.2, -0.2]), 2, 'turn-a', 'a-1');
      fake.ctx.currentTime = 1;

      const reference = player.getPlaybackReference(2, 24_000, Number.NaN);
      expect(reference).toMatchObject({
        active: false,
        echoRisk: true,
        turnId: 'turn-a',
        calibrated: false,
      });
      // History remains intact after the failed-closed query.
      expect(player.getPlaybackReference(1, 2, 50)).toMatchObject({
        active: true,
        turnId: 'turn-a',
        calibrated: true,
      });
    } finally {
      fake.restore();
    }
  });
});

describe('VoiceGatewayClient connection ownership', () => {
  test('revokes a socket when asynchronous PCM admission rejects at the browser callback boundary', async () => {
    installHarnessGlobals();
    try {
      const { client, socket } = await createBoundClient({ bindSession: true });
      const origClose = socket.close.bind(socket);
      socket.close = (code?: number, reason?: string) => {
        if (code !== undefined && code !== 1000 && (code < 3000 || code > 4999)) {
          throw new DOMException('invalid close code', 'InvalidAccessError');
        }
        origClose(code, reason);
      };
      const observed: string[] = [];
      client.onEvent(async (event) => {
        observed.push(event.type);
        if (event.type === 'audio_pcm') throw new Error('RED');
      });

      socket.receive({ type: 'audio_chunk', turn_id: 'turn-1', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      await flushHarnessTick();
      const callbackResult = socket.onmessage?.(new MessageEvent('message', { data: new Uint8Array([1, 0]).buffer }));
      const staleCallbackResult = socket.onmessage?.(new MessageEvent('message', {
        data: JSON.stringify({ type: 'audio_chunk', turn_id: 'turn-1', index: '2', byte_len: 2, sample_rate_hz: 24_000, channels: 1 }),
      }));
      await flushHarnessTick();

      expect(callbackResult).toBeUndefined();
      expect(staleCallbackResult).toBeUndefined();
      expect(socket.closes).toEqual([[4011, 'gateway message processing failed']]);
      // the retirement's backoff says its attempt before the disconnect.
      expect(observed).toEqual(['audio_pcm', 'reconnecting', 'disconnected', 'audio_reset', 'error']);

      socket.receive({ type: 'audio_chunk', turn_id: 'turn-2', index: '2', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw(new Uint8Array([2, 0]).buffer);
      await flushHarnessTick();
      expect(observed).toEqual(['audio_pcm', 'reconnecting', 'disconnected', 'audio_reset', 'error']);
      expect(socket.closes).toHaveLength(1);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('revokes gateway admission when asynchronous ordinary or urgent notification handlers reject', async () => {
    installHarnessGlobals();
    try {
      const cases: Array<{ rejectedType: VoiceClientEvent['type']; payload: object }> = [
        {
          rejectedType: 'user_transcript',
          payload: {
            type: 'user_transcript',
            session_id: 'session-1',
            text: 'hello',
            final: true,
            confidence: 1,
          },
        },
        {
          rejectedType: 'audio_reset',
          payload: { type: 'audio_reset', reason: 'interrupted' },
        },
      ];
      for (const { rejectedType, payload } of cases) {
        const { client, socket } = await createBoundClient({ bindSession: true });
        const observed: string[] = [];
        client.onEvent(async (event) => {
          observed.push(event.type);
          if (event.type === rejectedType) throw new Error(`reject:${rejectedType}`);
        });

        expect(socket.onmessage?.(new MessageEvent('message', { data: JSON.stringify(payload) }))).toBeUndefined();
        await flushHarnessTick();
        expect(socket.closes).toEqual([[4011, 'gateway message processing failed']]);
        expect(observed[0]).toBe(rejectedType);
        const settled = [...observed];

        socket.receive({ type: 'phase', phase: 'idle' });
        await flushHarnessTick();
        expect(observed).toEqual(settled);
        client.dispose();
      }
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('retires protocol-failed sockets before pending error notification handlers settle', async () => {
    installHarnessGlobals();
    const timers: Array<() => void> = [];
    Object.defineProperty(globalThis, 'window', {
      configurable: true,
      value: {
        addEventListener() {},
        removeEventListener() {},
        clearTimeout() {},
        setTimeout(callback: () => void) { timers.push(callback); return timers.length; },
      },
    });
    try {
      const cases: Array<{
        stage: 'awaiting_gateway_hello' | 'awaiting_capabilities' | 'accepted' | 'accepted_with_chunk';
        data: string | ArrayBuffer;
        reason: string;
      }> = [
        { stage: 'accepted', data: new Uint8Array([1, 0]).buffer, reason: 'uncorrelated audio payload' },
        {
          stage: 'awaiting_gateway_hello',
          data: JSON.stringify({ type: 'hello', protocol_version: 2, binary_audio: true }),
          reason: 'incompatible gateway hello',
        },
        {
          stage: 'awaiting_capabilities',
          data: JSON.stringify({
            type: 'capabilities_accepted', binary_audio: false,
            input_channels: 1, input_sample_rate_hz: 16_000,
          }),
          reason: 'incompatible capability receipt',
        },
        {
          stage: 'accepted_with_chunk',
          data: JSON.stringify({
            type: 'audio_chunk', turn_id: 'turn-1', index: '2', byte_len: 2,
            sample_rate_hz: 24_000, channels: 1,
          }),
          reason: 'uncorrelated audio metadata',
        },
      ];
      for (const item of cases) {
        const opened = item.stage === 'accepted' || item.stage === 'accepted_with_chunk'
          ? await createBoundClient({ bindSession: true })
          : createOpenedClient();
        const { client, socket } = opened;
        if (item.stage === 'awaiting_capabilities') {
          socket.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true });
          await flushHarnessTick();
        } else if (item.stage === 'accepted_with_chunk') {
          socket.receive({
            type: 'audio_chunk', turn_id: 'turn-1', index: '1', byte_len: 2,
            sample_rate_hz: 24_000, channels: 1,
          });
          await flushHarnessTick();
        }
        client.onEvent((event) => {
          if (event.type === 'error') return new Promise<void>(() => {});
        });

        expect(socket.onmessage?.(new MessageEvent('message', { data: item.data }))).toBeUndefined();
        await flushHarnessTick();

        expect(socket.closes).toEqual([[4002, item.reason]]);
        expect(client.sendAudioPcm16(new ArrayBuffer(2))).toBe(false);
        expect(client.sendUtterance('blocked')).toBe(false);
        client.dispose();
      }
      expect(timers).toHaveLength(cases.length);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('a throwing disconnected handler cannot interrupt reconnect scheduling', () => {
    const timers: Array<() => void> = [];
    installHarnessGlobals({
      initialReadyState: HARNESS_SOCKET_STATES.CONNECTING,
      setTimeout(callback) {
        timers.push(callback);
        return timers.length;
      },
      clearTimeout() {},
    });
    try {
      const client = registerHarnessClient(new VoiceGatewayClient({ clientId: 'test', agent: 'operator' }));
      client.onEvent((event) => {
        if (event.type === 'disconnected') throw new Error('disconnect handler failed');
      });
      client.connect();
      const socket = harnessSockets().at(-1)!;
      socket.open();

      expect(() => socket.onclose?.()).not.toThrow();
      expect(timers).toHaveLength(1);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('declares its room at hello and only after a reconnect once it changes', async () => {
    installHarnessGlobals({ initialReadyState: HARNESS_SOCKET_STATES.CONNECTING });
    const gatewayHello = jsonMessage({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true });
    try {
      const silent = registerHarnessClient(new VoiceGatewayClient({ clientId: 'test', agent: 'operator', ownerStore: { load: () => null, save: () => {} } }));
      silent.connect();
      let socket = harnessSockets().at(-1)!;
      socket.open();
      await flushHarnessTick();
      await socket.onmessage?.(gatewayHello);
      await flushHarnessTick();
      expect(socket.sent).toHaveLength(1);
      const firstSent = socket.sent[0];
      expect(
        typeof firstSent === 'object' && firstSent !== null && 'capabilities' in firstSent
          ? firstSent.capabilities
          : undefined,
      ).not.toHaveProperty('room');
      silent.dispose();

      const client = registerHarnessClient(new VoiceGatewayClient({ clientId: 'test', agent: 'operator', room: ' Office ', ownerStore: { load: () => null, save: () => {} } }));
      client.connect();
      socket = harnessSockets().at(-1)!;
      socket.open();
      await flushHarnessTick();
      await socket.onmessage?.(gatewayHello);
      await flushHarnessTick();
      expect(socket.sent[0]).toMatchObject({ type: 'hello', capabilities: { room: 'office' } });
      expect(client.currentRoom()).toBe('office');

      expect(client.setRoom('Office')).toBe(false);
      expect(client.setRoom(' Living-Room ')).toBe(true);
      expect(client.currentRoom()).toBe('living-room');
      expect(socket.sent).toHaveLength(1);
      client.disconnect();
      client.connect();
      socket = harnessSockets().at(-1)!;
      socket.open();
      await flushHarnessTick();
      await socket.onmessage?.(gatewayHello);
      await flushHarnessTick();
      expect(socket.sent[0]).toMatchObject({ type: 'hello', capabilities: { room: 'living-room' } });
      expect(client.setRoom(null)).toBe(true);
      expect(client.currentRoom()).toBe('');
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('starts a session only after current protocol capabilities and durable ownership are accepted', async () => {
    installHarnessGlobals({ initialReadyState: HARNESS_SOCKET_STATES.CONNECTING });
    try {
      const client = registerHarnessClient(new VoiceGatewayClient({ clientId: 'test', agent: 'operator', ownerStore: { load: () => null, save: () => {} } }));
      client.connect();
      const socket = harnessSockets().at(-1)!;
      socket.open();
      expect(socket.sent).toEqual([]);

      socket.onmessage?.(jsonMessage({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true }));
      await flushHarnessTick();
      expect(socket.sent).toHaveLength(1);
      expect(socket.sent[0]).toMatchObject({ type: 'hello', capabilities: { protocol_version: PROTOCOL_VERSION }, owner: { mode: 'fresh' } });

      socket.onmessage?.(jsonMessage({
        type: 'capabilities_accepted',
        input_sample_rate_hz: 24_000,
        input_channels: 1,
        binary_audio: true,
        owner: { owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101', resume_token: '01'.repeat(32), lease_generation: 1 },
      }));
      await flushHarnessTick();
      expect(socket.sent).toHaveLength(2);
      expect(socket.sent[1]).toMatchObject({ type: 'start_session', agent: 'operator' });
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('new session opens its successor when predecessor send and close throw', () => {
    installHarnessGlobals({ initialReadyState: HARNESS_SOCKET_STATES.CONNECTING });
    class ThrowingSocket extends harnessSocketBase() {
      override send() { throw new Error('send failed'); }
      override close() { throw new Error('close failed'); }
    }
    Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: ThrowingSocket });
    try {
      const client = registerHarnessClient(new VoiceGatewayClient({ clientId: 'glyph', agent: 'home' }));
      client.connect();
      harnessSockets()[0]!.readyState = HARNESS_SOCKET_STATES.OPEN;

      expect(() => client.newSession()).not.toThrow();
      expect(harnessSockets()).toHaveLength(2);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('new session retires a connecting socket without sending on it', () => {
    installHarnessGlobals({ initialReadyState: HARNESS_SOCKET_STATES.CONNECTING });
    try {
      const client = registerHarnessClient(new VoiceGatewayClient({ clientId: 'glyph', agent: 'home' }));
      client.connect();
      expect(() => client.newSession()).not.toThrow();
      expect(harnessSockets()[0]!.sentFrames).toHaveLength(0);
      expect(harnessSockets()).toHaveLength(2);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('dispose removes global reconnect listeners and retained callbacks stay terminal', () => {
    const listeners = new Map<string, () => void>();
    const removed: string[] = [];
    installHarnessGlobals({
      initialReadyState: HARNESS_SOCKET_STATES.CONNECTING,
      onWindowAddEventListener: (type, listener) => { listeners.set(type, listener); },
      onWindowRemoveEventListener: (type, listener) => {
        if (listeners.get(type) === listener) removed.push(type);
      },
      onDocumentAddEventListener: (type, listener) => { listeners.set(type, listener); },
      onDocumentRemoveEventListener: (type, listener) => {
        if (listeners.get(type) === listener) removed.push(type);
      },
    });
    try {
      const client = new VoiceGatewayClient({ clientId: 'glyph', agent: 'home' });
      const online = listeners.get('online');
      const visibility = listeners.get('visibilitychange');

      client.dispose();
      client.connect();
      online?.();
      visibility?.();

      expect(harnessSockets()).toHaveLength(0);
      expect(removed.sort()).toEqual(['online', 'visibilitychange']);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('serializes same-connection Blob payloads with their metadata in receive order', async () => {
    installHarnessGlobals();
    try {
      let resolveFirst!: (value: ArrayBuffer) => void;
      let resolveSecond: ((value: ArrayBuffer) => void) | undefined;
      const { socket, events } = await createBoundClient({ bindSession: true });
      socket.receive({ type: 'audio_chunk', turn_id: 'first', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw({
        arrayBuffer: () => new Promise<ArrayBuffer>((resolve) => { resolveFirst = resolve; }),
      });
      socket.receive({ type: 'audio_chunk', turn_id: 'second', index: '2', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw({
        arrayBuffer: () => new Promise<ArrayBuffer>((resolve) => { resolveSecond = resolve; }),
      });
      await flushHarnessTick();

      expect(resolveFirst).toBeDefined();
      expect(resolveSecond).toBeUndefined();
      expect(events).toEqual([]);
      expect(socket.closes).toEqual([]);

      resolveFirst(Uint8Array.of(1, 0).buffer);
      await flushHarnessTick();
      expect(resolveSecond).toBeDefined();
      resolveSecond?.(Uint8Array.of(2, 2).buffer);
      await flushHarnessTick();

      expect(events).toEqual([
        expect.objectContaining({ type: 'audio_pcm', turnId: 'first', index: 1, playbackId: '1', chunk: 'AQA=' }),
        expect.objectContaining({ type: 'audio_pcm', turnId: 'second', index: 2, playbackId: '2', chunk: 'AgI=' }),
      ]);
      expect(socket.closes).toEqual([]);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('a superseded Blob callback cannot consume successor metadata or close its socket', async () => {
    installHarnessGlobals();
    try {
      let resolveBlob!: (value: ArrayBuffer) => void;
      const { client, socket, events } = await createBoundClient({ bindSession: true });
      socket.receive({ type: 'audio_chunk', turn_id: 'old', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      socket.receiveRaw({
        arrayBuffer: () => new Promise<ArrayBuffer>((resolve) => { resolveBlob = resolve; }),
      });
      await flushHarnessTick();

      client.reconnect();
      const successorSocket = harnessSockets().at(-1)!;
      successorSocket.onopen?.();
      await completeHarnessHandshake(successorSocket, { owner: { ...HARNESS_OWNER, lease_generation: 2 }, bindSession: true });
      events.length = 0;
      successorSocket.receive({ type: 'audio_chunk', turn_id: 'successor', index: '1', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
      await flushHarnessTick();

      resolveBlob(Uint8Array.of(1, 2).buffer);
      await flushHarnessTick();

      expect(events).toEqual([]);
      expect(successorSocket.closes).toEqual([]);
      // Successor metadata remained intact and pairs with its own binary payload cleanly.
      successorSocket.receiveRaw(Uint8Array.of(3, 4).buffer);
      await flushHarnessTick();
      expect(events).toEqual([expect.objectContaining({ type: 'audio_pcm', turnId: 'successor', playbackId: '1' })]);
      expect(successorSocket.closes).toEqual([]);
    } finally {
      restoreHarnessGlobals();
    }
  });
});

describe('Herdr pane focus confirmation', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('surfaces the exact Gateway challenge and sends approval only after an explicit client call', async () => {
    const { client, socket, events } = await createBoundClient({
      sessionStarted: { ...HARNESS_SESSION_STARTED, session_id: 'session-1' },
    });
    const challenge = {
      action: 'herdr.pane.focus' as const,
      capability: 'herdr.pane.focus' as const,
      paneId: 'workspace:pane-1',
      sessionId: 'session-1',
      nonce: 'nonce-1',
      expiresAtMs: 1_725_000_030_000,
    };

    socket.receive({
      type: 'herdr_pane_focus_confirmation_requested',
      action: challenge.action,
      capability: challenge.capability,
      pane_id: challenge.paneId,
      session_id: challenge.sessionId,
      nonce: challenge.nonce,
      expires_at_ms: challenge.expiresAtMs,
    });
    await flushHarnessTick();

    expect(socket.sentRaw).toEqual([]);
    expect(events).toEqual([{ type: 'herdr_pane_focus_confirmation_requested', challenge }]);
    expect(client.confirmHerdrPaneFocus(challenge, true)).toBe(true);
    expect(socket.sentJson()).toEqual([{
      type: 'herdr_pane_focus_confirmation',
      action: challenge.action,
      capability: challenge.capability,
      pane_id: challenge.paneId,
      session_id: challenge.sessionId,
      nonce: challenge.nonce,
      expires_at_ms: challenge.expiresAtMs,
      approved: true,
    }]);
  });

  test('refuses to answer a challenge from a different Gateway session', async () => {
    const { client, socket } = await createBoundClient({
      sessionStarted: { ...HARNESS_SESSION_STARTED, session_id: 'session-current' },
    });

    expect(client.confirmHerdrPaneFocus({
      action: 'herdr.pane.focus',
      capability: 'herdr.pane.focus',
      paneId: 'workspace:pane-1',
      sessionId: 'session-stale',
      nonce: 'nonce-1',
      expiresAtMs: Date.now() + 30_000,
    }, true)).toBe(false);
    expect(socket.sentRaw).toEqual([]);
  });
});

describe('Herdr command confirmation', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('surfaces and answers the exact Gateway command challenge separately from focus', async () => {
    const { client, socket, events } = await createBoundClient({
      sessionStarted: { ...HARNESS_SESSION_STARTED, session_id: 'session-1' },
    });
    const challenge = {
      action: 'herdr.pane.command' as const,
      capability: 'herdr.pane.command' as const,
      ownershipId: 'owned-1',
      recipe: 'working_directory' as const,
      paneId: 'workspace:pane-2',
      sessionId: 'session-1',
      nonce: 'nonce-command-1',
      expiresAtMs: 1_725_000_020_000,
    };

    socket.receive({
      type: 'herdr_command_confirmation_requested',
      action: challenge.action,
      capability: challenge.capability,
      ownership_id: challenge.ownershipId,
      recipe: challenge.recipe,
      pane_id: challenge.paneId,
      session_id: challenge.sessionId,
      nonce: challenge.nonce,
      expires_at_ms: challenge.expiresAtMs,
    });
    await flushHarnessTick();

    expect(socket.sentRaw).toEqual([]);
    expect(events).toEqual([{ type: 'herdr_command_confirmation_requested', challenge }]);
    expect(client.confirmHerdrCommand(challenge, true)).toBe(true);
    expect(socket.sentJson()).toEqual([{
      type: 'herdr_command_confirmation',
      action: challenge.action,
      capability: challenge.capability,
      ownership_id: challenge.ownershipId,
      recipe: challenge.recipe,
      pane_id: challenge.paneId,
      session_id: challenge.sessionId,
      nonce: challenge.nonce,
      expires_at_ms: challenge.expiresAtMs,
      approved: true,
    }]);
  });
});

describe('Gateway transcript identity', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('forwards the transcript session supplied by Gateway', async () => {
    const { socket, events } = await createBoundClient({
      sessionStarted: { ...HARNESS_SESSION_STARTED, session_id: 'mutable-successor-session' },
    });

    socket.receive({
      type: 'user_transcript',
      session_id: 'authoritative-origin-session',
      text: 'open the garage',
      final: true,
      confidence: null,
    });
    await flushHarnessTick();

    expect(events).toEqual([{
      type: 'user_transcript',
      sessionId: 'authoritative-origin-session',
      text: 'open the garage',
      final: true,
      confidence: null,
    }]);
  });
});

describe('Gateway radio hang-up', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('successor session_started updates the session without emitting ready', async () => {
    const { client, socket, events } = await createBoundClient({
      sessionStarted: {
        ...HARNESS_SESSION_STARTED,
        session_id: 'session-one',
        continuity_id: 'room-continuity-one',
      },
    });
    socket.receive({ type: 'audio_chunk', turn_id: 'old', index: '0', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
    await flushHarnessTick();

    socket.receive({
      type: 'session_started',
      interaction_mode: {
        requested: null, effective: 'radio', live: 'radio', schema_version: 1,
        policy_digest: 'ab'.repeat(32), source: 'builtin_default', apply_class: 'session_rebind', generation: 2,
      },
      session_id: 'session-two',
      continuity_id: 'room-continuity-two',
      model: 'xai/grok-4.6',
    });
    await flushHarnessTick();

    expect(events.map((event) => event.type)).toEqual(['session']);
    expect(events[0]).toMatchObject({
      type: 'session',
      sessionId: 'session-two',
      continuityId: 'room-continuity-two',
    });
    expect(client.confirmHerdrPaneFocus({
      action: 'herdr.pane.focus',
      capability: 'herdr.pane.focus',
      paneId: 'ws:p1',
      sessionId: 'session-two',
      nonce: 'n1',
      expiresAtMs: Date.now() + 30_000,
    }, true)).toBe(true);
    // Old pending audio metadata was cleared by successor session_started.
    socket.receive({ type: 'audio_chunk', turn_id: 'new', index: '0', byte_len: 2, sample_rate_hz: 24_000, channels: 1 });
    socket.receiveRaw(new Uint8Array([0, 0]).buffer);
    await flushHarnessTick();
    expect(socket.closes).toEqual([]);
  });
});

describe('Bound tool count', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('session_started.tools_bound reaches the session event; an older frame without it leaves it absent', async () => {
    const receipt = (generation: number) => ({
      requested: null, effective: 'radio', live: 'radio', schema_version: 1,
      policy_digest: 'ab'.repeat(32), source: 'builtin_default', apply_class: 'session_rebind', generation,
    });
    const { socket, events } = await createBoundClient({
      sessionStarted: {
        ...HARNESS_SESSION_STARTED,
        session_id: 'session-one',
        continuity_id: 'room-continuity-one',
      },
    });

    socket.receive({
      type: 'session_started',
      interaction_mode: receipt(2),
      session_id: 'session-two',
      continuity_id: 'room-continuity-two',
      model: null,
      tools_bound: 75,
    });
    socket.receive({ type: 'model_changed', model: 'xai/grok-4.6' });
    socket.receive({
      type: 'session_started',
      interaction_mode: receipt(3),
      session_id: 'session-three',
      continuity_id: 'room-continuity-three',
      model: null,
    });
    await flushHarnessTick();

    const sessions = events.filter((event): event is Extract<VoiceClientEvent, { type: 'session' }> => event.type === 'session');
    expect(sessions.map((event) => [event.sessionId, event.toolsBound])).toEqual([
      ['session-two', 75],
      ['session-two', 75],
      ['session-three', undefined],
    ]);
  });
});

describe('Herdr lifecycle receipts', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('maps exact bounded lifecycle metadata without a transcript excerpt', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({
      type: 'herdr_agent_lifecycle',
      continuity_id: 'room-continuity',
      target: 'reviewer',
      pane_id: 'p_1',
      status: 'blocked',
      observer_generation: 3,
      observed_at_ms: 44,
      fresh: true,
      terminal: false,
    });
    await flushHarnessTick();

    expect(events).toEqual([{
      type: 'herdr_agent_lifecycle',
      continuityId: 'room-continuity',
      target: 'reviewer',
      paneId: 'p_1',
      status: 'blocked',
      observerGeneration: 3,
      observedAtMs: 44,
      fresh: true,
      terminal: false,
    }]);
  });

  test('maps wait terminal metadata without a pane excerpt', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({
      type: 'herdr_semantic_wait_settled',
      wait_id: 'wait-1',
      continuity_id: 'room-continuity',
      target: 'reviewer',
      pane_id: 'p_1',
      observer_generation: 3,
      outcome: 'matched',
      agent_status: 'done',
    });
    await flushHarnessTick();

    expect(events).toEqual([{
      type: 'herdr_semantic_wait_settled',
      waitId: 'wait-1',
      continuityId: 'room-continuity',
      target: 'reviewer',
      paneId: 'p_1',
      observerGeneration: 3,
      outcome: 'matched',
      agentStatus: 'done',
    }]);
    expect(JSON.stringify(events)).not.toContain('paneExcerpt');
    expect(JSON.stringify(events)).not.toContain('matchedLine');
  });

  test('maps Background Brain work exactly once as bounded terminal metadata', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({
      type: 'background_work_settled',
      event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
      work_id: 'fox9-work-0123456789abcdef0123456789abcdef',
      continuity_id: 'room-continuity',
      state: 'completed',
      generation: 2,
      settled_at_ms: 44,
      result: 'bounded result',
      failure: null,
      payload_retained: true,
    });
    await flushHarnessTick();

    expect(events).toEqual([{
      type: 'background_work_settled',
      eventId: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
      workId: 'fox9-work-0123456789abcdef0123456789abcdef',
      continuityId: 'room-continuity',
      state: 'completed',
      generation: 2,
      settledAtMs: 44,
      payloadRetained: true,
      result: 'bounded result',
    }]);
    expect(socket.sentJson()).toEqual([{
      type: 'background_work_settled_ack',
      event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
    }]);
  });

  test('maps a privacy-stripped reconnect settlement and acknowledges its stable event id', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({
      type: 'background_work_settled',
      event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
      work_id: 'fox9-work-0123456789abcdef0123456789abcdef',
      continuity_id: 'room-continuity',
      state: 'completed',
      generation: 2,
      settled_at_ms: 44,
      result: null,
      failure: null,
      payload_retained: false,
    });
    await flushHarnessTick();

    expect(events).toEqual([{
      type: 'background_work_settled',
      eventId: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
      workId: 'fox9-work-0123456789abcdef0123456789abcdef',
      continuityId: 'room-continuity',
      state: 'completed',
      generation: 2,
      settledAtMs: 44,
      payloadRetained: false,
    }]);
    expect(socket.sentJson()).toEqual([{
      type: 'background_work_settled_ack',
      event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
    }]);
  });

  test('deduplicates an ambiguous settlement retry and acknowledges the stable event id', async () => {
    const ackAttempts: unknown[] = [];
    let failFirstAck = true;
    const { client, socket: firstSocket, events } = await createBoundClient({ bindSession: true });
    firstSocket.onSend = (raw) => {
      const parsed = JSON.parse(raw);
      if (parsed.type !== 'background_work_settled_ack') return;
      ackAttempts.push(parsed);
      if (failFirstAck) {
        failFirstAck = false;
        throw new Error('ambiguous ack send');
      }
    };
    const settlement = {
      type: 'background_work_settled',
      event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
      work_id: 'fox9-work-0123456789abcdef0123456789abcdef',
      continuity_id: 'room-continuity',
      state: 'completed',
      generation: 2,
      settled_at_ms: 44,
      result: 'bounded result',
      failure: null,
      payload_retained: true,
    };

    firstSocket.receive(settlement);
    await flushHarnessTick();
    expect(firstSocket.closes).toEqual([[4011, 'gateway message processing failed']]);

    client.reconnect();
    const secondSocket = harnessSockets().at(-1)!;
    secondSocket.onopen?.();
    await completeHarnessHandshake(secondSocket, { owner: { ...HARNESS_OWNER, lease_generation: 2 }, bindSession: true });
    secondSocket.sentRaw.length = 0;
    secondSocket.onSend = (raw) => {
      const parsed = JSON.parse(raw);
      if (parsed.type === 'background_work_settled_ack') ackAttempts.push(parsed);
    };
    secondSocket.receive({
      ...settlement,
      result: null,
      payload_retained: false,
    });
    await flushHarnessTick();

    expect(events.filter((e) => e.type === 'background_work_settled')).toEqual([{
      type: 'background_work_settled',
      eventId: settlement.event_id,
      workId: settlement.work_id,
      continuityId: settlement.continuity_id,
      state: 'completed',
      generation: 2,
      settledAtMs: 44,
      payloadRetained: true,
      result: 'bounded result',
    }]);
    expect(ackAttempts).toEqual([
      { type: 'background_work_settled_ack', event_id: settlement.event_id },
      { type: 'background_work_settled_ack', event_id: settlement.event_id },
    ]);
  });

  test('records settlement identity before fallible handlers and only acknowledges its retry', async () => {
    let successfulHandlerCalls = 0;
    let rejectingHandlerCalls = 0;
    const { client, socket: firstSocket } = await createBoundClient({ bindSession: true });
    client.onEvent((event) => {
      if (event.type === 'background_work_settled') successfulHandlerCalls += 1;
    });
    client.onEvent(async (event) => {
      if (event.type === 'background_work_settled') {
        rejectingHandlerCalls += 1;
        throw new Error('application settlement handler rejected');
      }
    });
    const settlement = {
      type: 'background_work_settled',
      event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
      work_id: 'fox9-work-0123456789abcdef0123456789abcdef',
      continuity_id: 'room-continuity',
      state: 'completed',
      generation: 2,
      settled_at_ms: 44,
      result: 'bounded result',
      failure: null,
      payload_retained: true,
    };

    firstSocket.receive(settlement);
    await flushHarnessTick();
    expect(firstSocket.closes).toEqual([[4011, 'gateway message processing failed']]);
    expect(firstSocket.sentJson()).toEqual([]);

    client.reconnect();
    const secondSocket = harnessSockets().at(-1)!;
    secondSocket.onopen?.();
    await completeHarnessHandshake(secondSocket, { owner: { ...HARNESS_OWNER, lease_generation: 2 }, bindSession: true });
    secondSocket.sentRaw.length = 0;
    secondSocket.receive({
      ...settlement,
      result: null,
      payload_retained: false,
    });
    await flushHarnessTick();

    expect(successfulHandlerCalls).toBe(1);
    expect(rejectingHandlerCalls).toBe(1);
    expect(secondSocket.sentJson()).toEqual([{
      type: 'background_work_settled_ack',
      event_id: settlement.event_id,
    }]);
  });

  test('closes on a conflicting payload for an already recorded settlement id', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });
    const settlement = {
      type: 'background_work_settled',
      event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
      work_id: 'fox9-work-0123456789abcdef0123456789abcdef',
      continuity_id: 'room-continuity',
      state: 'completed',
      generation: 2,
      settled_at_ms: 44,
      result: 'bounded result',
      failure: null,
      payload_retained: true,
    };

    socket.receive(settlement);
    socket.receive({ ...settlement, result: 'conflicting result' });
    await flushHarnessTick();

    expect(socket.closes).toEqual([[4002, 'conflicting background work event id']]);
    expect(events.filter((event) => event.type === 'background_work_settled')).toHaveLength(1);
    expect(socket.sentJson()).toEqual([{
      type: 'background_work_settled_ack',
      event_id: settlement.event_id,
    }]);
  });

  test('does not surface retired agent-message settlement frames, including duplicates', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });
    const retired = {
      type: 'herdr_agent_message_settled',
      operation_id: 'retired-operation',
      status: 'done',
    };

    socket.receive(retired);
    socket.receive(retired);
    socket.receive(retired);
    await flushHarnessTick();

    expect(events).toEqual([]);
  });

  test('forwards invocation feedback kinds and the armed phase as typed events', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    for (const kind of ['armed', 'acknowledged', 'cancelled', 'dropped_long_dump', 'cleared']) {
      socket.receive({ type: 'invocation_feedback', kind });
    }
    socket.receive({ type: 'phase', phase: 'armed' });
    await flushHarnessTick();

    expect(events).toEqual([
      { type: 'invocation_feedback', kind: 'armed' },
      { type: 'invocation_feedback', kind: 'acknowledged' },
      { type: 'invocation_feedback', kind: 'cancelled' },
      { type: 'invocation_feedback', kind: 'dropped_long_dump' },
      { type: 'invocation_feedback', kind: 'cleared' },
      { type: 'phase', phase: 'armed' },
    ]);
  });

  test('forwards the typed session lifecycle verbatim', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({ type: 'session_lifecycle', stage: 'rotating', session_id: 's-2', predecessor_session_id: 's-1' });
    socket.receive({ type: 'session_lifecycle', stage: 'closed', session_id: 's-2', cause: 'end_session', outcome: 'succeeded' });
    // slice item 4: readiness rides the same verbatim path.
    socket.receive({ type: 'readiness', owner: 'tts', state: 'degraded', reason: 'text_only', generation: 1 });
    await flushHarnessTick();

    expect(events).toEqual([
      { type: 'session_lifecycle', lifecycle: { stage: 'rotating', session_id: 's-2', predecessor_session_id: 's-1' } },
      { type: 'session_lifecycle', lifecycle: { stage: 'closed', session_id: 's-2', cause: 'end_session', outcome: 'succeeded' } },
      { type: 'readiness', readiness: { owner: 'tts', state: 'degraded', reason: 'text_only', generation: 1 } },
    ]);
    expect(CLIENT_FEATURES).toContain('session_lifecycle');
    expect(CLIENT_FEATURES).toContain('readiness');
  });

  test('forwards the typed stt_error verbatim, beside the untyped error', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({ type: 'stt_error', reason: 'transport_closed', recoverable: false, session_id: 's-1' });
    socket.receive({ type: 'stt_error', reason: 'duplicate_ready', recoverable: true });
    await flushHarnessTick();

    expect(events).toEqual([
      { type: 'stt_error', sttError: { reason: 'transport_closed', recoverable: false, session_id: 's-1' } },
      { type: 'stt_error', sttError: { reason: 'duplicate_ready', recoverable: true } },
    ]);
  });

  test('passes stt_recovered through as a typed event; an unknown event type is ignored', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({ type: 'stt_recovered', session_id: 's-1' });
    socket.receive({ type: 'stt_recovered' });
    // An event type this client does not know (a newer gateway's optional
    // addition) is dropped quietly: no error, no retirement.
    socket.receive({ type: 'some_future_event', session_id: 's-1' });
    await flushHarnessTick();

    expect(events).toEqual([
      { type: 'stt_recovered', sttRecovered: { session_id: 's-1' } },
      { type: 'stt_recovered', sttRecovered: {} },
    ]);
    expect(socket.closes).toEqual([]);
    expect(voiceEventDiagnosticData(events[0])).toEqual({ sessionId: 's-1' });
    expect(voiceEventDiagnosticData(events[1])).toEqual({ sessionId: null });
  });

  test('drops an event type it does not know without throwing or closing (protocol 5 additive events)', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    socket.receive({ type: 'zz_future_event_from_a_newer_gateway', session_id: 's-1', detail: { n: 1 } });
    socket.receive({ type: 'stt_error', reason: 'transport_closed', recoverable: true, session_id: 's-1' });
    await flushHarnessTick();

    expect(socket.closes).toEqual([]);
    expect(events).toEqual([
      { type: 'stt_error', sttError: { reason: 'transport_closed', recoverable: true, session_id: 's-1' } },
    ]);
  });

  test('passes the armed request identity and its one terminal receipt through', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });

    for (const event of [
      { type: 'invocation_feedback', kind: 'armed', armed_request_id: 'req-1', rearm_generation: 0 },
      {
        type: 'invocation_feedback',
        kind: 'dropped_long_dump',
        armed_request_id: 'req-1',
        rearm_generation: 0,
        terminal: 'discarded',
        rearmed_request_id: 'req-2',
      },
      { type: 'invocation_feedback', kind: 'committed', armed_request_id: 'req-2', rearm_generation: 1, terminal: 'committed' },
    ]) {
      socket.receive(event);
    }
    await flushHarnessTick();

    expect(events).toEqual([
      { type: 'invocation_feedback', kind: 'armed', armedRequestId: 'req-1', rearmGeneration: 0 },
      {
        type: 'invocation_feedback',
        kind: 'dropped_long_dump',
        armedRequestId: 'req-1',
        rearmGeneration: 0,
        terminal: 'discarded',
        rearmedRequestId: 'req-2',
      },
      { type: 'invocation_feedback', kind: 'committed', armedRequestId: 'req-2', rearmGeneration: 1, terminal: 'committed' },
    ]);
    expect(Object.keys(events[0])).not.toContain('terminal');
  });
});

describe('playback observation independent of the microphone', () => {
  type Timer = { callback: () => void; delayMs: number; cancelled: boolean };

  function playerWithManualClock(pcmLookaheadSeconds = 0.3) {
    const fake = installFakePlaybackContext({ sampleRate: 10, currentTime: 0 });
    const timers: Timer[] = [];
    const timerByHandle = new Map<ReturnType<typeof globalThis.setTimeout>, Timer>();
    const player = new StreamingAudioPlayer({
      pcmLookaheadSeconds,
      scheduleAudible: (callback, delayMs) => {
        const timer = { callback, delayMs, cancelled: false };
        timers.push(timer);
        const handle = globalThis.setTimeout(() => {}, 0);
        globalThis.clearTimeout(handle);
        timerByHandle.set(handle, timer);
        return handle;
      },
      cancelScheduledAudible: (handle) => {
        const timer = timerByHandle.get(handle);
        if (timer) timer.cancelled = true;
      },
    });
    const chunk = encodePcm16Base64([0.25]);
    const events: string[] = [];
    player.onPlaybackObserved = (lease, active) => {
      events.push(`${active ? 'audible' : 'silent'}:${lease.turnId}:${lease.playbackId}`);
    };
    player.onPlaybackFinished = (lease) => { events.push(`finished:${lease.turnId}:${lease.playbackId}`); };
    player.onStopped = () => { events.push('stopped'); };
    const fire = () => {
      const pending = timers.filter((timer) => !timer.cancelled);
      timers.length = 0;
      for (const timer of pending) timer.callback();
    };
    return {
      player,
      fake,
      enqueue: (turnId: string, playbackId: string) => player.enqueuePcm16(chunk, 10, turnId, playbackId),
      timers,
      events,
      fire,
    };
  }

  test('raises the audible edge at the scheduled start, once per turn, and closes it after a natural drain', async () => {
    const { fake, enqueue, timers, events, fire } = playerWithManualClock(0.3);
    try {
      await enqueue('turn-1', '0');
      expect(timers).toHaveLength(1);
      expect(timers[0].delayMs).toBe(300);
      expect(events).toEqual([]);

      // A second chunk of the same turn is continuation, not a new edge.
      await enqueue('turn-1', '1');
      expect(timers).toHaveLength(1);

      fake.ctx.currentTime = 0.3;
      fire();
      expect(events).toEqual(['audible:turn-1:0']);

      // Natural drain: the finishes stay first (the gateway's reply-finished
      // transition), the silent edge follows, then the UI stop.
      fake.sources[0]?.onended?.();
      fake.sources[1]?.onended?.();
      expect(events).toEqual([
        'audible:turn-1:0',
        'finished:turn-1:0',
        'finished:turn-1:1',
        'silent:turn-1:0',
        'stopped',
      ]);
    } finally {
      fake.restore();
    }
  });

  test('a barge-in stop closes the audible edge before the finishes, and never twice', async () => {
    const { player, fake, enqueue, events, fire } = playerWithManualClock(0);
    try {
      await enqueue('turn-1', '0');
      fire();
      fake.ctx.currentTime = 0.05;
      await enqueue('turn-1', '1');
      expect(events).toEqual(['audible:turn-1:0']);

      player.stop();
      player.stop();
      expect(events).toEqual([
        'audible:turn-1:0',
        'silent:turn-1:0',
        'finished:turn-1:0',
        'finished:turn-1:1',
        'stopped',
      ]);
    } finally {
      fake.restore();
    }
  });

  test('a stop before the start time cancels the arm without raising a silent edge', async () => {
    const { player, fake, enqueue, timers, events, fire } = playerWithManualClock(0.3);
    try {
      await enqueue('turn-1', '0');
      player.stop();
      expect(timers[0].cancelled).toBe(true);
      fire();
      expect(events).toEqual(['finished:turn-1:0', 'stopped']);
    } finally {
      fake.restore();
    }
  });

  test('a new turn scheduled behind a running one closes the old edge when its start time arrives', async () => {
    const { fake, enqueue, events, fire } = playerWithManualClock(0);
    try {
      await enqueue('turn-1', '0');
      fire();
      fake.ctx.currentTime = 0.05;
      await enqueue('turn-2', '0');
      expect(events).toEqual(['audible:turn-1:0']);
      fake.ctx.currentTime = 0.1;
      fire();
      expect(events).toEqual(['audible:turn-1:0', 'silent:turn-1:0', 'audible:turn-2:0']);
    } finally {
      fake.restore();
    }
  });

  test('the client sends the player edges as their own messages with the mic off and dedups them', async () => {
    installHarnessGlobals();
    try {
      const { client, socket } = await createBoundClient({ bindSession: true });

      // Nothing to stop yet.
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, false)).toBe(false);
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, true)).toBe(true);
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, true)).toBe(false);
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '3' }, true)).toBe(false);
      // Barge-in: the stop names the lease last reported and goes out once.
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, false)).toBe(true);
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, false)).toBe(false);
      expect(socket.sentJson()).toEqual([
        { type: 'audio_playback_observed', turn_id: 'turn-1', playback_id: '0', active: true },
        { type: 'audio_playback_observed', turn_id: 'turn-1', playback_id: '0', active: false },
      ]);

      // Natural end: the finish retires the lease, so the trailing edge is a no-op on the wire.
      socket.sentRaw.length = 0;
      socket.sentFrames.length = 0;
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-2', playbackId: '0' }, true)).toBe(true);
      expect(client.finishAudioPlayback('turn-2', '0')).toBe(true);
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-2', playbackId: '0' }, false)).toBe(false);
      expect(
        socket.sentJson()
          .map((message) => (typeof message === 'object' && message !== null && 'type' in message ? message.type : undefined)),
      ).toEqual(['audio_playback_observed', 'audio_playback_finished']);

      // Closed socket: nothing is sent and nothing is remembered.
      socket.readyState = WebSocket.CLOSED;
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-3', playbackId: '0' }, true)).toBe(false);
      socket.readyState = WebSocket.OPEN;
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-3', playbackId: '0' }, false)).toBe(false);
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-3', playbackId: '0' }, true)).toBe(true);
    } finally {
      restoreHarnessGlobals();
    }
  });

  test('with the mic on, the microphone path keeps its heartbeat and the player stop names the advanced lease', async () => {
    installHarnessGlobals();
    try {
      const { client, socket } = await createBoundClient({ bindSession: true });
      const frame: MicrophoneAudioFrame = {
        chunksSent: 1,
        samples: 2_048,
        level: 0.45,
        float32: deterministicSignal(2_048, 51),
        pcm16: new ArrayBuffer(4_096),
        capturedAtPerformanceMs: 0,
        mode: 'live',
      };

      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, true)).toBe(true);
      for (const playbackId of ['0', '1', '2']) {
        expect(client.sendMicrophoneAudioFrame(frame, {
          turnId: 'turn-1',
          playbackId,
          active: true,
          samples: deterministicSignal(4_096, 33),
        }, 0)).toBe(true);
      }
      expect(client.reportAudioPlaybackObserved({ turnId: 'turn-1', playbackId: '0' }, false)).toBe(true);
      const observed = socket.sentJson()
        .filter(
          (message): message is { type: string; playback_id?: string; active?: boolean } =>
            typeof message === 'object' && message !== null && 'type' in message && message.type === 'audio_playback_observed',
        )
        .map((message) => `${message.playback_id}:${message.active}`);
      expect(observed).toEqual(['0:true', '0:true', '1:true', '2:true', '2:false']);
    } finally {
      restoreHarnessGlobals();
    }
  });
});

describe('StreamingAudioPlayer playout report', () => {
  const chunk85ms = encodePcm16Base64(2_040);

  test('counts silent gaps across the leases of one turn and reports the running total at every finish', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 24_000, currentTime: 0 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0.1 });
      const finished: Array<[string, PlaybackPlayoutReport | undefined]> = [];
      player.onPlaybackFinished = (lease, playout) => finished.push([lease.playbackId, playout]);

      // The gateway leases every chunk separately: lease 0 at t=0 sounds
      // 0.1..0.185; lease 1 arrives at t=0.5, long after — a 0.415 s gap;
      // lease 2 arrives right away with 185 ms still ahead — no gap.
      await player.enqueuePcm16(chunk85ms, 24_000, 'turn-1', '0');
      fake.ctx.currentTime = 0.5;
      await player.enqueuePcm16(chunk85ms, 24_000, 'turn-1', '1');
      await player.enqueuePcm16(chunk85ms, 24_000, 'turn-1', '2');

      player.stop();
      const reported = finished.filter(([, playout]) => playout !== undefined);
      expect(reported).toHaveLength(3);
      // Every lease of the turn carries the same cumulative turn report.
      // the one gap was a real drain (lease 1 found nothing
      // buffered), so `drains` counts it apart from inserted silence.
      for (const [, playout] of reported) {
        expect(playout).toEqual({
          chunks: 3,
          gaps: 1,
          gap_ms: 415,
          max_gap_ms: 415,
          min_buffer_ahead_ms: 0,
          drains: 1,
        });
      }
    } finally {
      fake.restore();
    }
  });

  test('a gapless turn reports zero gaps and a positive margin; a new turn starts fresh', async () => {
    const fake = installFakePlaybackContext({ sampleRate: 24_000, currentTime: 0 });
    try {
      const player = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0.1 });
      const finished: Array<[string, PlaybackPlayoutReport | undefined]> = [];
      player.onPlaybackFinished = (lease, playout) => finished.push([lease.turnId, playout]);
      for (let index = 0; index < 4; index += 1) {
        if (index > 0) fake.ctx.currentTime = index * 0.05; // chunks arrive faster than they play
        await player.enqueuePcm16(chunk85ms, 24_000, 'turn-2', String(index));
      }
      fake.ctx.currentTime = 5;
      await player.enqueuePcm16(chunk85ms, 24_000, 'turn-3', '0');
      player.stop();
      const turn2 = finished.filter(([turnId]) => turnId === 'turn-2').map(([, playout]) => playout);
      const turn3 = finished.filter(([turnId]) => turnId === 'turn-3').map(([, playout]) => playout);
      expect(turn2).toHaveLength(4);
      expect(turn2[0]).toMatchObject({ chunks: 4, gaps: 0, gap_ms: 0, max_gap_ms: 0 });
      expect(turn2[0]?.min_buffer_ahead_ms).toBeGreaterThan(100);
      // turn-3's first chunk arrived while turn-2 was still "playing" on the
      // fake clock (no onended fired), so its late start counts as a gap for
      // turn-3 — the pause a listener hears between replies.
      expect(turn3[0]).toMatchObject({ chunks: 1, gaps: 1 });
    } finally {
      fake.restore();
    }
  });
});

describe('VoiceGatewayClient presence and unknown gateway events', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('an unknown server event type is ignored without throwing (analysis §3.0)', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });
    socket.receive({ type: 'zorkmid', value: 1 });
    socket.receive({ type: 'attention', items: [] });
    await flushHarnessTick();
    expect(events).toEqual([]);
  });

  test('a procedure event is forwarded with its wire fields', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });
    const procedure = { word: 'sitrep', outcome: 'completed', turn_id: null, session_id: 's-1', seq: 2, at_ms: 1788747842131 };
    socket.receive({ type: 'procedure', ...procedure });
    await flushHarnessTick();
    expect(events).toEqual([{ type: 'procedure', procedure }]);
  });

  test('a mood event is forwarded and mood feedback is sent as a control', async () => {
    const { client, socket, events } = createOpenedClient();
    expect(client.sendMoodFeedback('t-1', 'wrong')).toBe(false);
    expect(socket.sentJson()).toEqual([]);

    await completeHarnessHandshake(socket, { bindSession: true });
    socket.sentRaw.length = 0;
    events.length = 0;

    const mood = { mood: 'unknown', voice: null, source: 'brain', turn_id: 't-1', seq: 1, at_ms: 1788747842131 };
    socket.receive({ type: 'mood', ...mood });
    await flushHarnessTick();
    expect(events).toEqual([{ type: 'mood', mood }]);
    expect(client.sendMoodFeedback('t-1', 'wrong')).toBe(true);
    expect(socket.sentJson()).toEqual([{ type: 'mood_feedback', turn_id: 't-1', verdict: 'wrong' }]);
  });

  test(': signed_approval is forwarded and the card answers go out as controls', async () => {
    const { client, socket, events } = createOpenedClient();
    const redemption = { id: 'a7deadbeef', nonce: '0f'.repeat(32), exp: 1788747882, sig: 'MEUCIQ==' };
    expect(client.redeemSignedApproval(redemption)).toBe(false);
    expect(client.denySignedApproval('a7deadbeef')).toBe(false);
    expect(socket.sentJson()).toEqual([]);

    await completeHarnessHandshake(socket, { bindSession: true });
    socket.sentRaw.length = 0;
    events.length = 0;

    const signed = { id: 'a7deadbeef', words: 'golden mountain', state: 'pending', deadline_ms: 1788747902131 };
    socket.receive({ type: 'signed_approval', ...signed });
    await flushHarnessTick();
    expect(events).toEqual([{ type: 'signed_approval', signed }]);
    expect(client.redeemSignedApproval(redemption)).toBe(true);
    expect(client.denySignedApproval('a7deadbeef')).toBe(true);
    expect(socket.sentJson()).toEqual([
      { type: 'approval_redeem', ...redemption },
      { type: 'approval_deny', id: 'a7deadbeef' },
    ]);
  });

  test(': the inject span opens and closes as a control, only once admitted', async () => {
    const { client, socket } = createOpenedClient();
    expect(client.markInjectSpan(true, 'inject-7')).toBe(false);
    expect(socket.sentJson()).toEqual([]);

    await completeHarnessHandshake(socket, { bindSession: true });
    socket.sentRaw.length = 0;
    expect(client.markInjectSpan(true, 'inject-7')).toBe(true);
    expect(client.markInjectSpan(false, 'inject-7')).toBe(true);
    expect(socket.sentJson()).toEqual([
      { type: 'inject_span', open: true, span_id: 'inject-7' },
      { type: 'inject_span', open: false, span_id: 'inject-7' },
    ]);
  });

  test('chip and chip_cleared events are forwarded with their wire fields', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });
    const chip = { id: 7, kind: 'radio', text_key: 'go_ahead', tone: 'armed', turn_id: null, ttl_ms: 0, seq: 3, at_ms: 1788747842131 };
    const cleared = { id: 7, kind: 'radio', reason: 'consumed', seq: 4, at_ms: 1788747842631 };
    socket.receive({ type: 'chip', ...chip });
    socket.receive({ type: 'chip_cleared', ...cleared });
    await flushHarnessTick();
    expect(events).toEqual([{ type: 'chip', chip }, { type: 'chip_cleared', cleared }]);
  });

  test('requestState sends get_state and the state snapshot is forwarded', async () => {
    const { client, socket, events } = createOpenedClient();
    expect(client.requestState()).toBe(false);
    expect(socket.sentJson()).toEqual([]);

    await completeHarnessHandshake(socket, { bindSession: true });
    socket.sentRaw.length = 0;
    events.length = 0;

    expect(client.requestState()).toBe(true);
    expect(socket.sentJson()).toEqual([{ type: 'get_state' }]);
    const state = { presence: null, chips: [], mood_current: null, features: ['presence'], seq: 1, at_ms: 1788747842131 };
    socket.receive({ type: 'state', ...state });
    await flushHarnessTick();
    expect(events).toEqual([{ type: 'state', state }]);
  });

  test(': the state snapshot forwards the pending signed approval a reconnecting card redraws', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });
    const state: StateSnapshot = {
      presence: null,
      chips: [],
      mood_current: null,
      features: [],
      seq: 2,
      at_ms: 1788747842131,
      signed_approval: { id: 'a7deadbeef', words: 'golden mountain', deadline_ms: 1788747902131 },
    };
    socket.receive({ type: 'state', ...state });
    await flushHarnessTick();
    expect(events).toEqual([{ type: 'state', state }]);
  });

  test('call sends the call control only after the handshake', async () => {
    const { client, socket } = createOpenedClient();
    expect(client.call()).toBe(false);
    expect(socket.sentJson()).toEqual([]);

    await completeHarnessHandshake(socket, { bindSession: true });
    socket.sentRaw.length = 0;
    expect(client.call()).toBe(true);
    expect(socket.sentJson()).toEqual([{ type: 'call' }]);
  });

  test('a presence event is forwarded with its wire fields', async () => {
    const { socket, events } = await createBoundClient({ bindSession: true });
    const presence = {
      bound: true,
      phase: 'armed',
      radio_mode: 'cancel_assistant',
      idle_s: 0,
      anchor: null,
      last_activity_at_ms: 1788747842131,
      turn_id: null,
      source: 'operator',
      reason: 'interrupted',
      seq: 33,
    };
    socket.receive({ type: 'presence', ...presence });
    await flushHarnessTick();
    expect(events).toEqual([{ type: 'presence', presence }]);
  });
});

describe('VoiceGatewayClient protocol negotiation', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  function helloClient() {
    return createOpenedClient({
      clientOptions: {
        url: 'ws://gateway.test',
        clientId: 'test',
        debugTraces: false,
        protocolVersion: PROTOCOL_VERSION,
        inputSampleRatesHz: [24_000],
        tools: [],
        avatarActions: [],
        confirmationActions: [],
      },
    });
  }

  test('the current owner-aware gateway hello accepts optional feature negotiation', async () => {
    const { socket, events } = helloClient();
    socket.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['presence', 'procedure'] });
    await flushHarnessTick();
    expect(events).toEqual([]);
    expect(socket.sentJson()).toHaveLength(1);
    expect(socket.sentJson()[0]).toMatchObject({ type: 'hello', capabilities: { protocol_version: PROTOCOL_VERSION, features: ['presence', 'procedure', 'mood', 'chips', 'get_state', 'session_lifecycle', 'readiness'] }, owner: { mode: 'fresh' } });
  });

  test('a gateway below the floor is refused', async () => {
    const { socket, events } = helloClient();
    socket.receive({ type: 'hello', protocol_version: 2, binary_audio: true });
    await flushHarnessTick();
    expect(socket.sentJson()).toEqual([]);
    expect(events).toContainEqual({ type: 'error', message: 'protocol_handshake_failed: incompatible gateway hello' });
  });
});

// an explicit empty workspaceOverride sends no workspace.: so does an unset one, so the gateway's
// [frontend] default_workspace applies (a friend's Gateway.app has no the brain's catalog to resolve a relative path against).
describe('start_session workspace', () => {
  const workspaceOf = (options: { workspaceOverride?: string }) => {
    const originalWindow = globalThis.window;
    const originalDocument = globalThis.document;
    Object.defineProperty(globalThis, 'window', { configurable: true, value: { addEventListener() {}, removeEventListener() {}, clearTimeout() {}, setTimeout() {} } });
    Object.defineProperty(globalThis, 'document', { configurable: true, value: { visibilityState: 'visible', addEventListener() {}, removeEventListener() {} } });
    try {
      const client = new VoiceGatewayClient({ clientId: 'test', agent: 'operator', ownerStore: { load: () => null, save: () => {} }, ...options });
      const workspace = client.workspace();
      client.dispose();
      return workspace;
    } finally {
      Object.defineProperty(globalThis, 'window', { configurable: true, value: originalWindow });
      Object.defineProperty(globalThis, 'document', { configurable: true, value: originalDocument });
    }
  };
  test('empty override names no workspace', () => expect(workspaceOf({ workspaceOverride: '' })).toBe(''));
  test('unset names no workspace either', () => expect(workspaceOf({})).toBe(''));
  test('named override passes through', () => expect(workspaceOf({ workspaceOverride: '/abs/x' })).toBe('/abs/x'));
});
