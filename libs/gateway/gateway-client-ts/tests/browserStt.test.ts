// (lane): Vigil's browser STT fallback — the offer fires only on
// a recoverable STT fault, a browser dictation is a typed turn flagged
// `stt_source: "browser"`, the flag never rides any other frame, and the model
// is fetched only when the loader is asked (the loader is mocked: no download).

import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import {
  BROWSER_DICTATION_QUEUE,
  BROWSER_STT_MODEL,
  BrowserDictationQueue,
  browserDictationControl,
  browserSttPinUrl,
  createBrowserSttLoader,
  initialBrowserSttOffer,
  reduceBrowserSttOffer,
  type VoiceClientEvent,
} from '../src/index';
import {
  HARNESS_SESSION_STARTED,
  createBoundClient,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

const fault = (recoverable: boolean, session_id = 's1'): VoiceClientEvent => ({
  type: 'stt_error',
  sttError: { reason: 'transport_closed', recoverable, session_id },
});

describe('browser STT offer', () => {
  test('starts withdrawn', () => {
    expect(initialBrowserSttOffer.offered).toBe(false);
  });

  test('fires on a recoverable STT fault and names the reason', () => {
    const offer = reduceBrowserSttOffer(initialBrowserSttOffer, fault(true));
    expect(offer).toEqual({ offered: true, reason: 'transport_closed', sessionId: 's1' });
  });

  test('does not fire on a fault that ends the session', () => {
    expect(reduceBrowserSttOffer(initialBrowserSttOffer, fault(false)).offered).toBe(false);
  });

  test('does not fire on ordinary traffic', () => {
    const events: VoiceClientEvent[] = [
      { type: 'phase', phase: 'listening' },
      { type: 'user_transcript', text: 'hello', final: true, confidence: null },
      { type: 'readiness', readiness: { owner: 'tts', state: 'degraded', generation: 1 } },
      { type: 'error', message: 'stt_error: transport_closed' },
      { type: 'stt_recovered', sttRecovered: {} },
    ];
    let offer = initialBrowserSttOffer;
    for (const event of events) offer = reduceBrowserSttOffer(offer, event);
    expect(offer.offered).toBe(false);
  });

  test('is withdrawn when the recogniser returns, its words arrive or the session changes', () => {
    const on = reduceBrowserSttOffer(initialBrowserSttOffer, fault(true));
    const back: VoiceClientEvent[] = [
      { type: 'stt_recovered', sttRecovered: { session_id: 's1' } },
      { type: 'user_transcript', text: 'words', final: false, confidence: null },
      { type: 'session', sessionId: 's2', model: null },
      { type: 'disconnected' },
    ];
    for (const event of back) expect(reduceBrowserSttOffer(on, event).offered).toBe(false);
    // A recovery naming another session is not this fault's end.
    const other: VoiceClientEvent = { type: 'stt_recovered', sttRecovered: { session_id: 's9' } };
    expect(reduceBrowserSttOffer(on, other).offered).toBe(true);
    // The same session confirmed again keeps the offer.
    const same: VoiceClientEvent = { type: 'session', sessionId: 's1', model: null };
    expect(reduceBrowserSttOffer(on, same).offered).toBe(true);
  });
});

describe('browser dictation on the wire', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('is a typed turn carrying stt_source browser', () => {
    expect(browserDictationControl('  turn the lights off ')).toEqual({
      type: 'text_utterance',
      text: 'turn the lights off',
      stt_source: 'browser',
    });
    expect(browserDictationControl('   ')).toBeNull();
  });

  test('sendBrowserDictation sends the flagged typed turn', async () => {
    const { client, socket } = await createBoundClient({ clientId: 'browser-stt-send' });
    expect(client.sendBrowserDictation('what time is it')).toBe('sent');
    expect(socket.sentJson()).toEqual([{ type: 'text_utterance', text: 'what time is it', stt_source: 'browser' }]);
  });

  test('the flag never rides an ordinary typed turn or a direct readout', async () => {
    const { client, socket } = await createBoundClient({ clientId: 'browser-stt-flag' });
    client.sendUtterance('typed by hand');
    client.speakText('read this');
    const sent = socket.sentJson();
    expect(sent).toHaveLength(2);
    for (const frame of sent) expect(typeof frame === 'object' && frame !== null && 'stt_source' in frame).toBe(false);
  });

  test('queues, and sends nothing, before the handshake is accepted', () => {
    const { client, socket } = createOpenedClient({ clientId: 'browser-stt-queue' });
    expect(client.sendBrowserDictation('hello')).toBe('queued');
    expect(client.sendBrowserDictation('   ')).toBe('refused');
    expect(socket.sentJson()).toEqual([]);
  });

  test('throwing ws.send queues dictation instead of throwing or dropping on flush', async () => {
    const { client, socket } = await createBoundClient({ clientId: 'browser-stt-throw', bindSession: true });
    let shouldThrow = true;
    socket.onSend = () => {
      if (shouldThrow) throw new Error('socket reset');
    };
    expect(client.sendBrowserDictation('first line')).toBe('queued');
    // Session flush while ws.send still throws retains the queued line.
    socket.receive(HARNESS_SESSION_STARTED);
    await flushHarnessTick();
    expect(socket.sentJson()).toEqual([]);
    // Once transport recovers, sending a second line flushes both in FIFO order.
    shouldThrow = false;
    expect(client.sendBrowserDictation('second line')).toBe('sent');
    expect(socket.sentJson()).toEqual([{ type: 'text_utterance', text: 'first line second line', stt_source: 'browser' }]);
  });

  test('re-entrant push during full-queue flush preserves the new line without wiping it', async () => {
    const { client, socket } = await createBoundClient({ clientId: 'browser-stt-reentrant', bindSession: true });
    let failSend = true;
    let injected = false;
    socket.onSend = () => {
      if (failSend) throw new Error('offline');
      if (!injected) {
        injected = true;
        // Re-entrant dictation arrives while the full 5-line batch is being flushed, shifting line 1 off!
        client.sendBrowserDictation('reentrant line 6');
      }
    };
    for (let i = 1; i <= 5; i += 1) {
      expect(client.sendBrowserDictation(`line ${i}`)).toBe('queued');
    }
    failSend = false;
    socket.receive(HARNESS_SESSION_STARTED);
    await flushHarnessTick();
    // Flush the preserved re-entrant line cleanly on the next session/send.
    socket.receive(HARNESS_SESSION_STARTED);
    await flushHarnessTick();
    expect(socket.sentJson()).toEqual([
      { type: 'text_utterance', text: 'line 1 line 2 line 3 line 4 line 5', stt_source: 'browser' },
      { type: 'text_utterance', text: 'reentrant line 6', stt_source: 'browser' },
    ]);
  });
});

/** A fake `fetch` (no download in a test): records each URL, answers `status`. */
function fakeFetch(status = 200) {
  const urls: string[] = [];
  const fetch = async (url: string) => {
    urls.push(url);
    return new Response(null, { status });
  };
  return { urls, fetch };
}

describe('browser STT loader', () => {
  test('pins the model by commit and says its size', () => {
    expect(BROWSER_STT_MODEL.id).toBe('Xenova/whisper-tiny.en');
    expect(BROWSER_STT_MODEL.revision).toBe('79fb389fc764e7c395bd330e9531d9d32ada7049');
    expect(browserSttPinUrl()).toBe(
      'https://huggingface.co/Xenova/whisper-tiny.en/resolve/79fb389fc764e7c395bd330e9531d9d32ada7049/config.json',
    );
    expect(BROWSER_STT_MODEL.libraryUrl).toMatch(/^https:\/\/cdn\.jsdelivr\.net\/npm\/@huggingface\/transformers@\d+\.\d+\.\d+$/);
    expect(BROWSER_STT_MODEL.approxMegabytes).toBeGreaterThan(0);
  });

  test('fetches nothing until load() is called, then once', async () => {
    const imported: string[] = [];
    const pipelines: Array<{ task: string; model: string; device: string; revision?: string }> = [];
    const net = fakeFetch();
    const loader = createBrowserSttLoader({
      hasWebGpu: () => true,
      fetch: net.fetch,
      importModule: async (url) => {
        imported.push(url);
        return {
          pipeline: async (task: string, model: string, options: { device: string; revision?: string }) => {
            pipelines.push({ task, model, device: options.device, revision: options.revision });
            return async () => ({ text: ' hello there ' });
          },
        };
      },
    });
    expect(imported).toEqual([]);
    expect(net.urls).toEqual([]);
    expect(loader.state).toBe('idle');
    const [a, b] = await Promise.all([loader.load(), loader.load()]);
    expect(a).toBe(b);
    expect(imported).toEqual([BROWSER_STT_MODEL.libraryUrl]);
    // One pin check, at the pinned commit, then the library; the pipeline
    // asks the hub for that same commit.
    expect(net.urls).toEqual([browserSttPinUrl()]);
    expect(pipelines).toEqual([
      { task: 'automatic-speech-recognition', model: BROWSER_STT_MODEL.id, device: 'webgpu', revision: BROWSER_STT_MODEL.revision },
    ]);
    expect(loader.state).toBe('ready');
    expect(await a.transcribe(new Float32Array(16000))).toBe('hello there');
  });

  test('falls back to wasm when WebGPU fails', async () => {
    const devices: string[] = [];
    const loader = createBrowserSttLoader({
      hasWebGpu: () => true,
      fetch: fakeFetch().fetch,
      importModule: async () => ({
        pipeline: async (_task: string, _model: string, options: { device: string }) => {
          devices.push(options.device);
          if (options.device === 'webgpu') throw new Error('no adapter');
          return async () => ({ text: 'ok' });
        },
      }),
    });
    const engine = await loader.load();
    expect(devices).toEqual(['webgpu', 'wasm']);
    expect(engine.device).toBe('wasm');
  });

  test('a failed fetch leaves the loader retryable', async () => {
    let calls = 0;
    const loader = createBrowserSttLoader({
      hasWebGpu: () => false,
      fetch: fakeFetch().fetch,
      importModule: async () => {
        calls += 1;
        if (calls === 1) throw new Error('offline');
        return { pipeline: async () => async () => ({ text: 'x' }) };
      },
    });
    await expect(loader.load()).rejects.toThrow('offline');
    expect(loader.state).toBe('failed');
    await loader.load();
    expect(loader.state).toBe('ready');
  });

  test('a pin that no longer resolves refuses before the library is fetched', async () => {
    const imported: string[] = [];
    const net = fakeFetch(404);
    const loader = createBrowserSttLoader({
      hasWebGpu: () => false,
      fetch: net.fetch,
      importModule: async (url) => {
        imported.push(url);
        return { pipeline: async () => async () => ({ text: 'x' }) };
      },
    });
    await expect(loader.load()).rejects.toThrow('model pin 79fb389 is not available (HTTP 404)');
    expect(net.urls).toEqual([browserSttPinUrl()]);
    expect(imported).toEqual([]);
    expect(loader.state).toBe('failed');
  });
});

describe('browser dictation queue', () => {
  test('is bounded: the newest lines win, the oldest are dropped', () => {
    const queue = new BrowserDictationQueue();
    expect(BROWSER_DICTATION_QUEUE).toEqual({ maxLines: 5, maxAgeMs: 300_000 });
    for (let line = 1; line <= 7; line += 1) queue.push(`line ${line}`, 1_000);
    expect(queue.size).toBe(5);
    expect(queue.dropped).toBe(2);
    expect(queue.take(2_000)).toBe('line 3 line 4 line 5 line 6 line 7');
    expect(queue.size).toBe(0);
    expect(queue.take(2_000)).toBeNull();
  });

  test('a line older than the age bound is not sent', () => {
    const queue = new BrowserDictationQueue();
    queue.push('stale words', 0);
    queue.push('fresh words', 200_000);
    expect(queue.take(300_001)).toBe('fresh words');
    queue.push('stale too', 0);
    expect(queue.take(300_001)).toBeNull();
  });

  test('a blank line is not queued', () => {
    const queue = new BrowserDictationQueue();
    expect(queue.push('   ', 0)).toBe(false);
    expect(queue.size).toBe(0);
  });

  test('peek retains fresh lines until clear(count) commits them and keeps newer pushes', () => {
    const queue = new BrowserDictationQueue();
    queue.push('stale', 0);
    queue.push('fresh one', 200_000);
    expect(queue.peek(300_001)).toBe('fresh one');
    expect(queue.size).toBe(1);
    const count = queue.size;
    queue.push('reentrant two', 300_002);
    queue.clear(count);
    expect(queue.size).toBe(1);
    expect(queue.take(300_003)).toBe('reentrant two');
    expect(queue.size).toBe(0);
  });
});
