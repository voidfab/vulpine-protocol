import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';

import {
  AUDIO_CONTEXT_RETIRE_BOUND_MS,
  MicrophonePcmStreamer,
  StreamingAudioPlayer,
} from '../src/index';
import {
  createOpenedClient,
  encodePcm16Base64,
  harnessSockets,
  harnessWindowTimers,
  installFakeCaptureAudioContext,
  installFakeDateNow,
  installFakePlaybackAudioContext,
  installFakeTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
  type FakeCaptureAudioContext,
} from './clientHarness';

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// / (2026-10-04): a mic switch stops one streamer and
// starts a NEW one. The old capture's AudioContext close() is kept, and the
// new start() waits on it (bounded) before it opens the device and builds
// its own context: WebKit tears the CoreAudio unit down inside close().

let capture: ReturnType<typeof installFakeCaptureAudioContext>;

beforeEach(() => {
  capture = installFakeCaptureAudioContext();
});

afterEach(() => {
  capture.restore();
});

/** A streamer the way a skin builds one on a mic switch, with its diagnostics. */
function streamer(diagnostics: Array<{ event: string; data?: JsonRecord }>) {
  const microphone = new MicrophonePcmStreamer({ rawCapture: true, deviceId: '' });
  microphone.onDiagnostic((event, data) => diagnostics.push({ event, data }));
  return microphone;
}

describe('a mic switch waits for the old capture context', () => {
  test('a slow close: the new capture opens only after the old context has closed; no slow log', async () => {
    const diagnostics: Array<{ event: string; data?: JsonRecord }> = [];
    const first = streamer(diagnostics);
    expect(await first.start()).toBe(true);
    capture.setCloseMode('slow', 150);
    const stoppedAt = performance.now();
    first.stop(); // never blocks: returns before the close settles
    expect(performance.now() - stoppedAt).toBeLessThan(50);
    const second = streamer(diagnostics);
    expect(await second.start()).toBe(true);
    const waited = performance.now() - stoppedAt;
    expect(waited).toBeGreaterThanOrEqual(140);
    expect(waited).toBeLessThan(AUDIO_CONTEXT_RETIRE_BOUND_MS);
    const closedAt = capture.events.indexOf('closed 1');
    expect(closedAt).toBeGreaterThan(-1);
    expect(capture.events.slice(closedAt + 1)).toEqual(['open device', 'build 2']);
    expect(diagnostics).toEqual([]);
    second.stop();
  });

  test('a close that never settles: the next start waits the bound, logs capture_retire_slow, and starts', async () => {
    const diagnostics: Array<{ event: string; data?: JsonRecord }> = [];
    const first = streamer(diagnostics);
    expect(await first.start()).toBe(true);
    capture.setCloseMode('never');
    first.stop();
    capture.setCloseMode('instant');
    const second = streamer(diagnostics);
    const startedAt = performance.now();
    expect(await second.start()).toBe(true);
    const waited = performance.now() - startedAt;
    expect(waited).toBeGreaterThanOrEqual(AUDIO_CONTEXT_RETIRE_BOUND_MS - 10);
    expect(waited).toBeLessThan(AUDIO_CONTEXT_RETIRE_BOUND_MS + 500);
    expect(diagnostics.map((entry) => entry.event)).toEqual(['capture_retire_slow']);
    const data = diagnostics[0]!.data!;
    expect(data.bound_ms).toBe(AUDIO_CONTEXT_RETIRE_BOUND_MS);
    expect(/* SAFETY: test fixture narrows runtime value to asserted type */ data.waited_ms as number).toBeGreaterThanOrEqual(AUDIO_CONTEXT_RETIRE_BOUND_MS - 10);
    // The bound is spent once: the next switch does not wait on it again.
    second.stop();
    const third = streamer(diagnostics);
    const thirdAt = performance.now();
    expect(await third.start()).toBe(true);
    expect(performance.now() - thirdAt).toBeLessThan(100);
    expect(diagnostics).toHaveLength(1);
    third.stop();
  });

  test('a context already closed has nothing to wait for', async () => {
    const diagnostics: Array<{ event: string; data?: JsonRecord }> = [];
    const first = streamer(diagnostics);
    expect(await first.start()).toBe(true);
    // The engine closed it under the capture (a device loss); stop() has no
    // close to keep, even with a close that would never settle.
    const lastCtx: FakeCaptureAudioContext = capture.contexts.at(-1)!;
    lastCtx.state = 'closed';
    capture.setCloseMode('never');
    first.stop();
    capture.setCloseMode('instant');
    expect(capture.releases).toHaveLength(0);
    const second = streamer(diagnostics);
    const startedAt = performance.now();
    expect(await second.start()).toBe(true);
    expect(performance.now() - startedAt).toBeLessThan(50);
    expect(diagnostics).toEqual([]);
    second.stop();
  });

  test('a switch superseded during the wait does not open the device', async () => {
    const diagnostics: Array<{ event: string; data?: JsonRecord }> = [];
    const first = streamer(diagnostics);
    expect(await first.start()).toBe(true);
    capture.setCloseMode('slow', 150);
    first.stop();
    const second = streamer(diagnostics);
    const pending = second.start();
    second.stop();
    expect(await pending).toBe(false);
    expect(capture.events.filter((event) => event === 'open device')).toHaveLength(1);
  });

  test('a permanently hung close cannot poison later retirements or cause repeated bound stalls', async () => {
    const diagnostics: Array<{ event: string; data?: JsonRecord }> = [];
    const first = streamer(diagnostics);
    const extra = streamer(diagnostics);
    expect(await first.start()).toBe(true);
    expect(await extra.start()).toBe(true);
    // Permanently hung close on first's context.
    capture.setCloseMode('never');
    first.stop();

    // While second.start() awaits the hung close, extra retires with an instant close via public stop().
    // Under the old chainRetiring() Promise.all chain, this poisoned the retiring slot so every later switch stalled 1000 ms.
    capture.setCloseMode('instant');
    const second = streamer(diagnostics);
    const pendingSecond = second.start();
    extra.stop();

    expect(await pendingSecond).toBe(true);
    expect(diagnostics.map((entry) => entry.event)).toEqual(['capture_retire_slow']);

    // Subsequent switches must NOT stall for 1000 ms or log capture_retire_slow again.
    second.stop();
    const third = streamer(diagnostics);
    const thirdAt = performance.now();
    expect(await third.start()).toBe(true);
    expect(performance.now() - thirdAt).toBeLessThan(100);
    expect(diagnostics).toHaveLength(1);

    third.stop();
    const fourth = streamer(diagnostics);
    const fourthAt = performance.now();
    expect(await fourth.start()).toBe(true);
    expect(performance.now() - fourthAt).toBeLessThan(100);
    expect(diagnostics).toHaveLength(1);
    fourth.stop();
  });

  test('retiring context added mid-wait is awaited before opening device and stays within one total budget', async () => {
    const diagnostics: Array<{ event: string; data?: JsonRecord }> = [];
    const first = streamer(diagnostics);
    const extra = streamer(diagnostics);
    expect(await first.start()).toBe(true);
    expect(await extra.start()).toBe(true);

    // First context retires with a manual gate.
    capture.setCloseMode('never');
    first.stop();
    expect(capture.releases).toHaveLength(1);
    const releaseFirst = capture.releases.shift()!;

    const second = streamer(diagnostics);
    const pendingSecond = second.start();
    // While second.start() awaits first's close, extra retires with its own manual gate via public stop().
    extra.stop();
    expect(capture.releases).toHaveLength(1);
    const releaseExtra = capture.releases.shift()!;

    // Settling the first close alone must NOT open the device while extra is still closing.
    const opensBefore = capture.events.filter((e) => e === 'open device').length;
    releaseFirst();
    for (let i = 0; i < 8; i += 1) await Promise.resolve();
    expect(capture.events.filter((e) => e === 'open device').length).toBe(opensBefore);

    // Once extra finishes closing too, second.start() opens the device with zero slow diagnostic.
    releaseExtra();
    capture.setCloseMode('instant');
    expect(await pendingSecond).toBe(true);
    expect(capture.events.filter((e) => e === 'open device').length).toBe(opensBefore + 1);
    expect(diagnostics).toEqual([]);
    second.stop();

    // Budget bound: ctx A closes after 300ms while ctx B (added mid-wait) hangs forever ->
    // wait() must stay within the single AUDIO_CONTEXT_RETIRE_BOUND_MS total budget (not 300 + 1000 ms).
    const third = streamer(diagnostics);
    const hungStreamer = streamer(diagnostics);
    expect(await third.start()).toBe(true);
    expect(await hungStreamer.start()).toBe(true);
    capture.setCloseMode('slow', 300);
    third.stop();
    const fourth = streamer(diagnostics);
    const startedAt = performance.now();
    const pendingFourth = fourth.start();
    capture.setCloseMode('never');
    hungStreamer.stop();
    capture.setCloseMode('instant');
    expect(await pendingFourth).toBe(true);
    const totalWaited = performance.now() - startedAt;
    expect(totalWaited).toBeGreaterThanOrEqual(AUDIO_CONTEXT_RETIRE_BOUND_MS - 10);
    expect(totalWaited).toBeLessThan(AUDIO_CONTEXT_RETIRE_BOUND_MS + 250);
    expect(diagnostics.map((d) => d.event)).toEqual(['capture_retire_slow']);
    fourth.stop();
  });
});

describe('timer and retire leak audit under fake timers', () => {
  test('MicrophonePcmStreamer.stop() cancels an active retire-wait timer immediately without clearing pending close for the next start', async () => {
    const timers = installFakeTimers();
    try {
      const first = streamer([]);
      expect(await first.start()).toBe(true);
      capture.setCloseMode('never');
      first.stop();
      expect(capture.releases).toHaveLength(1);

      const second = streamer([]);
      const pending = second.start();
      await Promise.resolve();
      expect(timers.active.size).toBe(1);

      second.stop();
      expect(await pending).toBe(false);
      expect(timers.active.size).toBe(0);

      // The still-closing context from `first` remains tracked for the next streamer.
      const third = streamer([]);
      const pendingThird = third.start();
      await Promise.resolve();
      expect(timers.active.size).toBe(1);
      capture.releases.shift()!();
      capture.setCloseMode('instant');
      expect(await pendingThird).toBe(true);
      expect(timers.active.size).toBe(0);
      third.stop();
    } finally {
      timers.restore();
    }
  });

  test('RetiringContextSlot reports slow (never false settled) when budget exhausts as batch settles while a mid-wait entry remains pending', async () => {
    const timers = installFakeTimers();
    const origNow = performance.now.bind(performance);
    let fakeNow = 10_000;
    performance.now = () => fakeNow;
    try {
      const diagnostics: Array<{ event: string; data?: JsonRecord }> = [];
      const first = streamer(diagnostics);
      const extra = streamer(diagnostics);
      expect(await first.start()).toBe(true);
      expect(await extra.start()).toBe(true);
      capture.setCloseMode('never');
      first.stop();
      const releaseFirst = capture.releases.shift()!;

      const second = streamer(diagnostics);
      const pendingSecond = second.start();
      await Promise.resolve();
      expect(timers.active.size).toBe(1);

      // Mid-wait at +500ms, another retiring context is added via public stop() and stays pending.
      fakeNow += 500;
      extra.stop();
      const releaseExtra = capture.releases.shift()!;

      // At exact budgetEnd (+1000ms from start), first's close settles while extra is still pending.
      fakeNow += AUDIO_CONTEXT_RETIRE_BOUND_MS - 500;
      releaseFirst();
      capture.setCloseMode('instant');
      expect(await pendingSecond).toBe(true);
      expect(timers.active.size).toBe(0);
      expect(diagnostics.map((d) => d.event)).toEqual(['capture_retire_slow']);

      releaseExtra();
      await Promise.resolve();
      second.stop();
    } finally {
      performance.now = origNow;
      timers.restore();
    }
  });

  test('StreamingAudioPlayer close/stop/retireContext leaves zero leaked timers across retire-wait, resumeBounded, backpressure, pause, and re-entrant audible edge', async () => {
    const timers = installFakeTimers();
    let resumeHang = false;
    let closeHang = false;
    const playback = installFakePlaybackAudioContext({
      resume(ctx) {
        if (resumeHang) return new Promise<void>(() => {});
        ctx.state = 'running';
        return Promise.resolve();
      },
      close(ctx) {
        if (closeHang) return new Promise<void>(() => {});
        ctx.state = 'closed';
        return Promise.resolve();
      },
    });
    const pcmHalfSec = encodePcm16Base64(12_000);
    try {
      // 1. close() during hung AudioContext.resume() cancels resumeBounded timer immediately.
      const p1 = new StreamingAudioPlayer({ resumeTimeoutMs: 1_000 });
      await p1.enqueuePcm16(pcmHalfSec, 24_000, 't1', '0');
      p1.stop();
      playback.latest!.state = 'suspended';
      resumeHang = true;
      const hungResume = p1.enqueuePcm16(pcmHalfSec, 24_000, 't1', '1');
      for (let i = 0; i < 6; i += 1) await Promise.resolve();
      expect(timers.active.size).toBe(1);
      p1.close();
      await hungResume;
      expect(timers.active.size).toBe(0);
      resumeHang = false;

      // 2. stop()/close() during hung retire-wait cancels RetiringContextSlot timer immediately.
      const p2 = new StreamingAudioPlayer({ resumeTimeoutMs: 1_000 });
      await p2.enqueuePcm16(pcmHalfSec, 24_000, 't2', '0');
      closeHang = true;
      p2.resetOutput('test_hang_close');
      expect(timers.active.size).toBe(0);
      const waitingRetire = p2.enqueuePcm16(pcmHalfSec, 24_000, 't2', '1');
      for (let i = 0; i < 6; i += 1) await Promise.resolve();
      expect(timers.active.size).toBe(1);
      p2.close();
      await waitingRetire;
      expect(timers.active.size).toBe(0);
      closeHang = false;

      // 3. Re-entrant close() and pause() inside onPlaybackObserved(lease, true) must NOT arm a leaked clockWatch timer.
      for (const action of ['close', 'pause'] as const) {
        const p3 = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0.05 });
        p3.onPlaybackObserved = (_lease, active) => {
          if (!active) return;
          if (action === 'close') p3.close();
          else void p3.pause('reentrant');
        };
        await p3.enqueuePcm16(pcmHalfSec, 24_000, 't3', '0');
        expect(timers.active.size).toBe(1); // audibleArm
        timers.fireOldest();
        await Promise.resolve();
        if (action === 'close') {
          expect(timers.active.size).toBe(0);
        } else {
          // Only the 160s pause backstop may remain; clockWatch (500ms) must NOT be armed.
          expect([...timers.active.values()].map((t) => t.delayMs)).toEqual([StreamingAudioPlayer.pauseBackstopMs]);
          p3.close();
          expect(timers.active.size).toBe(0);
        }
      }

      // 4. Backpressure polling loop exits cleanly with zero timers on close() or dead closed context.
      const p4 = new StreamingAudioPlayer({ pcmLookaheadSeconds: 0.1, maxBufferedPlaybackSeconds: 0.7 });
      await p4.enqueuePcm16(pcmHalfSec, 24_000, 't4', '0'); // buffered 0.6s
      const parked = p4.enqueuePcm16(pcmHalfSec, 24_000, 't4', '1'); // candidate 1.1s > 0.7s -> parked in waitForPlaybackCapacity
      for (let i = 0; i < 6; i += 1) await Promise.resolve();
      expect([...timers.active.values()].some((t) => t.delayMs === 20)).toBe(true);
      playback.latest!.state = 'closed';
      const pollEntry = [...timers.active.values()].find((t) => t.delayMs === 20)!;
      timers.active.delete(pollEntry.id);
      pollEntry.fn();
      await parked;
      p4.close();
      expect(timers.active.size).toBe(0);
    } finally {
      playback.restore();
      timers.restore();
    }
  });

  test('VoiceGatewayClient.dispose() cancels hung ownerStore timeout, liveness, hello, and reconnect timers with zero leaks', async () => {
    const timers = installFakeTimers();
    const dateNow = installFakeDateNow(1_700_000_000_000);
    installHarnessGlobals();

    try {
      // 1. Hung ownerStore.load() 10s timer is canceled immediately by dispose().
      const { client: client1, socket: ws1 } = createOpenedClient({
        clientId: 'timer-audit-1',
        clientOptions: {
          ownerStore: {
            load: () => new Promise(() => {}),
            save: () => {},
          },
          helloTimeoutMs: 5_000,
          livenessProbeIdleMs: 5_000,
        },
      });
      expect(timers.active.size).toBe(1); // helloTimer
      ws1.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true });
      for (let i = 0; i < 12; i += 1) await Promise.resolve();
      // helloTimer cleared; 10s ownerStore timeout timer is now armed.
      expect([...timers.active.values()].map((t) => t.delayMs)).toEqual([10_000]);
      client1.dispose();
      expect(timers.active.size).toBe(0);
      expect(harnessWindowTimers().size).toBe(0);

      // 2. Re-entrant disconnect() inside liveness probe ws.send must NOT arm a leaked livenessTimer,
      // and re-entrant reconnect() inside ws.onclose error handler must NOT arm a rogue reconnectTimer.
      const { client: client2, socket: ws2 } = createOpenedClient({
        clientId: 'timer-audit-2',
        clientOptions: {
          helloTimeoutMs: 5_000,
          livenessProbeIdleMs: 5_000,
        },
      });
      ws2.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true });
      for (let i = 0; i < 12; i += 1) await Promise.resolve();
      ws2.receive({
        type: 'capabilities_accepted',
        input_sample_rate_hz: 24_000,
        input_channels: 1,
        binary_audio: true,
        owner: { owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101', resume_token: '01'.repeat(32), lease_generation: 1 },
      });
      for (let i = 0; i < 12; i += 1) await Promise.resolve();
      expect([...timers.active.values()].map((t) => t.delayMs)).toEqual([5_000]); // livenessTimer
      ws2.onSend = (raw) => {
        if (JSON.parse(raw).type === 'get_state') client2.disconnect();
      };
      // Trigger connect() on OPEN socket -> calls probeLiveness('resume') -> ws.send -> disconnect().
      client2.connect();
      expect(timers.active.size).toBe(0);
      expect(harnessWindowTimers().size).toBe(0);

      // Re-entrant reconnect() during ws.onclose pre-hello error event leaves zero rogue reconnectTimer.
      let reconnected = false;
      client2.onEvent((ev) => {
        if (ev.type === 'error' && !reconnected) {
          reconnected = true;
          client2.reconnect();
        }
      });
      client2.connect();
      const ws3 = harnessSockets().at(-1)!;
      ws3.onopen?.();
      ws3.onclose?.(new CloseEvent('close', { code: 1006 }));
      expect(reconnected).toBe(true);
      expect(harnessWindowTimers().size).toBe(0);
      client2.dispose();
      expect(timers.active.size).toBe(0);
      expect(harnessWindowTimers().size).toBe(0);
    } finally {
      restoreHarnessGlobals();
      dateNow.restore();
      timers.restore();
    }
  });
});
