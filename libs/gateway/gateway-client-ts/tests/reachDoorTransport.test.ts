import { afterEach, describe, expect, test } from 'bun:test';
import { DoorVoice, doorDialOptions, doorRecord, type DoorRecord } from '../src/reach/door';
import { datagramWriter, dialRtcDoor } from '../src/reach/doorRtc';
import { MEDIA_KIND_REPLY, decodeRtcFrame, encodeMediaFrame, encodeRtcFrame, frameLen32, rtcStreamId } from '../src/reach/doorWire';

// what the door client asks of a browser's WebTransport, held to what each engine has.
// Safari (26.4 and later) never had `datagrams.writable`: it sends datagrams through `createWritable()` alone.
// Chromium before 159 and Firefox before 155 have only `writable`.

/** A stream that writes down what it was given. */
function sink(into: string[], name: string): WritableStream<Uint8Array> {
  return new WritableStream<Uint8Array>({ write: (chunk) => void into.push(`${name} ${chunk.length}`) });
}

const readable = new ReadableStream<Uint8Array>();

describe('the stream a door session sends its datagrams on', () => {
  test('a browser with createWritable alone (Safari) sends through it', async () => {
    const sent: string[] = [];
    const writer = datagramWriter({ readable, createWritable: () => sink(sent, 'created'), maxDatagramSize: 1200 });
    await writer?.write(new Uint8Array(7));
    expect(sent).toEqual(['created 7']);
  });

  test('a browser with writable alone (Chromium before 159) sends through it', async () => {
    const sent: string[] = [];
    const writer = datagramWriter({ readable, writable: sink(sent, 'kept'), maxDatagramSize: 1200 });
    await writer?.write(new Uint8Array(3));
    expect(sent).toEqual(['kept 3']);
  });

  test('a browser with both sends through the standard one and leaves the other unlocked', async () => {
    const sent: string[] = [];
    const writable = sink(sent, 'kept');
    const writer = datagramWriter({ readable, writable, createWritable: () => sink(sent, 'created'), maxDatagramSize: 1200 });
    await writer?.write(new Uint8Array(5));
    expect(sent).toEqual(['created 5']);
    expect(writable.locked).toBe(false);
  });

  test('a transport with neither has no writer', () => {
    expect(datagramWriter({ readable, maxDatagramSize: 1200 })).toBeNull();
  });
});

describe('what a door is dialed with', () => {
  test('every pin as a SHA-256 certificate hash, and no fallback to a transport without datagrams', () => {
    const pins = [new Uint8Array(32).fill(1), new Uint8Array(32).fill(2)];
    const options = doorDialOptions(pins);
    expect(options.requireUnreliable).toBe(true);
    expect(options.serverCertificateHashes).toEqual([
      { algorithm: 'sha-256', value: pins[0]! },
      { algorithm: 'sha-256', value: pins[1]! },
    ]);
  });
});

describe('RtcDoorTransport listener and close hygiene', () => {
  const origRtc = globalThis.RTCPeerConnection;

  afterEach(() => {
    Reflect.set(globalThis, 'RTCPeerConnection', origRtc);
  });

  test('close() detaches channel/peer listeners and ignores post-close frames', async () => {
    class FakeChannel extends EventTarget {
      readyState: RTCDataChannelState = 'open';
      binaryType: BinaryType = 'arraybuffer';
      bufferedAmount = 0;
      sent: Uint8Array[] = [];
      send(data: Uint8Array) {
        this.sent.push(new Uint8Array(data));
      }
    }
    const createdChannels: FakeChannel[] = [];
    let pcClosed = 0;
    class FakePeerConnection extends EventTarget {
      connectionState: RTCPeerConnectionState = 'connected';
      iceConnectionState: RTCIceConnectionState = 'connected';
      createDataChannel() {
        const ch = new FakeChannel();
        createdChannels.push(ch);
        return ch;
      }
      async createOffer() {
        return { type: 'offer' as const, sdp: 'v=0\r\na=mid:0\r\n' };
      }
      async setLocalDescription() {}
      async setRemoteDescription() {}
      close() {
        pcClosed += 1;
        this.connectionState = 'closed';
      }
    }
    // SAFETY: test double substitutes RTCPeerConnection for headless transport lifecycle testing
    Reflect.set(globalThis, 'RTCPeerConnection', FakePeerConnection);

    const transport = await dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(7), 1000);
    const [streams, lossy] = createdChannels;
    expect(streams).toBeDefined();
    expect(lossy).toBeDefined();

    const closedInfo = transport.closed;
    transport.close({ closeCode: 0, reason: 'done' });
    expect(await closedInfo).toEqual({ closeCode: 0, reason: 'done' });
    expect(pcClosed).toBe(1);

    const sentAfterClose = streams!.sent.length;
    // Dispatch malformed frame and datagram after close: listeners were aborted so no fail/close re-entry occurs.
    streams!.dispatchEvent(new MessageEvent('message', { data: new Uint8Array([0xff]).buffer }));
    lossy!.dispatchEvent(new MessageEvent('message', { data: new Uint8Array([1, 2, 3]).buffer }));
    expect(streams!.sent.length).toBe(sentAfterClose);
    expect(pcClosed).toBe(1);
  });

  test('write() wakes immediately on bufferedamountlow without 10ms poll jitter, settles immediately on close/error/stop, and falls back safely', async () => {
    const origSetTimeout = globalThis.setTimeout;
    const origClearTimeout = globalThis.clearTimeout;
    const activeTimers = new Map<number, { fn: () => void; ms: number }>();
    let nextTimerId = 1;
    const fakeSetTimeout = (fn: () => void, ms?: number) => {
      const id = nextTimerId++;
      activeTimers.set(id, { fn, ms: ms ?? 0 });
      return id;
    };
    const fakeClearTimeout = (id?: number) => {
      if (id !== undefined) activeTimers.delete(id);
    };

    class BackpressureChannel extends EventTarget {
      readyState: RTCDataChannelState = 'open';
      binaryType: BinaryType = 'arraybuffer';
      bufferedAmount = 0;
      bufferedAmountLowThreshold = 0;
      sent: Uint8Array[] = [];
      send(data: Uint8Array) {
        this.sent.push(new Uint8Array(data));
      }
    }
    let createdChannels: BackpressureChannel[] = [];
    let pcClosed = 0;
    class BackpressurePC extends EventTarget {
      connectionState: RTCPeerConnectionState = 'connected';
      iceConnectionState: RTCIceConnectionState = 'connected';
      createDataChannel() {
        const ch = new BackpressureChannel();
        createdChannels.push(ch);
        return ch;
      }
      async createOffer() {
        return { type: 'offer' as const, sdp: 'v=0\r\na=mid:0\r\n' };
      }
      async setLocalDescription() {}
      async setRemoteDescription() {}
      close() {
        pcClosed += 1;
        this.connectionState = 'closed';
      }
    }

    const dialFixture = async () => {
      createdChannels = [];
      pcClosed = 0;
      Reflect.set(globalThis, 'RTCPeerConnection', BackpressurePC);
      const transport = await dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(8), 1000);
      return { transport, streams: createdChannels[0]! };
    };

    Reflect.set(globalThis, 'setTimeout', fakeSetTimeout);
    Reflect.set(globalThis, 'clearTimeout', fakeClearTimeout);
    try {
      const SEND_HIGH = 1 << 20;

      // 1. Event-driven wake on bufferedamountlow: zero fallback timer execution, zero leaked timers.
      {
        const { transport, streams } = await dialFixture();
        expect(streams.bufferedAmountLowThreshold).toBe(SEND_HIGH);
        const s = await transport.createBidirectionalStream();
        const writer = s.writable.getWriter();

        streams.bufferedAmount = SEND_HIGH + 4096;
        let resolved = false;
        const writePromise = writer.write(new Uint8Array(64)).then(() => {
          resolved = true;
        });
        await Promise.resolve();
        expect(resolved).toBe(false);
        expect(streams.sent).toHaveLength(0);
        expect(activeTimers.size).toBe(1);

        // Channel drains and fires bufferedamountlow -> resumes immediately without firing any timer.
        streams.bufferedAmount = SEND_HIGH;
        streams.dispatchEvent(new Event('bufferedamountlow'));
        await writePromise;
        expect(resolved).toBe(true);
        expect(streams.sent).toHaveLength(1);
        expect(decodeRtcFrame(streams.sent[0]!)?.kind).toBe('data');
        expect(activeTimers.size).toBe(0);
        streams.bufferedAmount = 0;
        transport.close();
        expect(activeTimers.size).toBe(0);
      }

      // 2. Teardown (transport.close) wakes blocked write immediately and clears fallback timer.
      {
        const { transport, streams } = await dialFixture();
        const s = await transport.createBidirectionalStream();
        const writer = s.writable.getWriter();
        streams.bufferedAmount = SEND_HIGH + 1024;
        const writePromise = writer.write(new Uint8Array(32));
        await Promise.resolve();
        expect(activeTimers.size).toBe(1);

        streams.bufferedAmount = 0;
        transport.close({ closeCode: 0, reason: 'done' });
        await expect(writePromise).rejects.toThrow('door: lost');
        expect(activeTimers.size).toBe(0);
        expect(pcClosed).toBe(1);
      }

      // 3. Reliable channel error wakes blocked write immediately and closes transport.
      {
        const { transport, streams } = await dialFixture();
        const s = await transport.createBidirectionalStream();
        const writer = s.writable.getWriter();
        streams.bufferedAmount = SEND_HIGH + 1024;
        const writePromise = writer.write(new Uint8Array(32));
        await Promise.resolve();
        expect(activeTimers.size).toBe(1);

        streams.dispatchEvent(new Event('error'));
        await expect(writePromise).rejects.toThrow('door: lost');
        expect(activeTimers.size).toBe(0);
        expect(pcClosed).toBe(1);
      }

      // 4. Peer STOP_SENDING wakes blocked write immediately with door: stopped <code>.
      {
        const { transport, streams } = await dialFixture();
        const s = await transport.createBidirectionalStream();
        const writer = s.writable.getWriter();
        streams.bufferedAmount = SEND_HIGH + 1024;
        const writePromise = writer.write(new Uint8Array(32));
        await Promise.resolve();
        expect(activeTimers.size).toBe(1);

        const stopBytes = encodeRtcFrame({ kind: 'stop', stream: rtcStreamId(0, false, false), code: 42 })!;
        streams.dispatchEvent(new MessageEvent('message', { data: stopBytes.buffer.slice(stopBytes.byteOffset, stopBytes.byteOffset + stopBytes.byteLength) }));
        await expect(writePromise).rejects.toThrow('door: stopped 42');
        expect(activeTimers.size).toBe(0);
        streams.bufferedAmount = 0;
        transport.close();
      }

      // 5. Safe fallback when a mock channel drops bufferedAmount without emitting bufferedamountlow.
      {
        const { transport, streams } = await dialFixture();
        const s = await transport.createBidirectionalStream();
        const writer = s.writable.getWriter();
        streams.bufferedAmount = SEND_HIGH + 2048;
        const writePromise = writer.write(new Uint8Array(48));
        await Promise.resolve();
        expect(activeTimers.size).toBe(1);

        streams.bufferedAmount = 0;
        const [timerId, entry] = [...activeTimers.entries()][0]!;
        activeTimers.delete(timerId);
        entry.fn();
        await writePromise;
        expect(streams.sent).toHaveLength(1);
        expect(activeTimers.size).toBe(0);
        transport.close();
      }

      // 6. Event-driven finish() close-linger: sets bufferedAmountLowThreshold=0, wakes immediately on bufferedamountlow,
      //    ignores spurious bufferedamountlow/transient disconnected, wakes on close/error/connectionstatechange,
      //    and falls back safely on the single LINGER_MS (1000ms) deadline timer with zero poll ticks.
      {
        const { transport, streams } = await dialFixture();
        streams.bufferedAmount = 128;
        transport.close({ closeCode: 0, reason: 'drain' });
        expect(streams.bufferedAmountLowThreshold).toBe(0);
        expect(pcClosed).toBe(0);
        expect(activeTimers.size).toBe(1);
        expect([...activeTimers.values()][0]!.ms).toBe(1_000);

        // Spurious bufferedamountlow while bufferedAmount > 0 must keep lingering.
        streams.dispatchEvent(new Event('bufferedamountlow'));
        expect(pcClosed).toBe(0);
        expect(activeTimers.size).toBe(1);

        // Buffer drains -> bufferedamountlow closes pc immediately and cancels deadline timer.
        streams.bufferedAmount = 0;
        streams.dispatchEvent(new Event('bufferedamountlow'));
        expect(pcClosed).toBe(1);
        expect(activeTimers.size).toBe(0);
        // Post-linger events must never double-close pc.
        streams.dispatchEvent(new Event('close'));
        expect(pcClosed).toBe(1);
      }

      {
        // Close-linger wakes immediately on channel close or pc connectionstatechange failed, ignoring disconnected.
        const { transport, streams } = await dialFixture();
        let activePc: BackpressurePC | undefined;
        Reflect.set(globalThis, 'RTCPeerConnection', class extends BackpressurePC {
          constructor() {
            super();
            activePc = this;
          }
        });
        transport.close();
        const t2 = await dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(8), 1000);
        const s2 = createdChannels[createdChannels.length - 2]!;
        pcClosed = 0;
        s2.bufferedAmount = 64;
        t2.close({ closeCode: 0, reason: 'pc-fail' });
        expect(activeTimers.size).toBe(1);
        activePc!.connectionState = 'disconnected';
        activePc!.dispatchEvent(new Event('connectionstatechange'));
        expect(pcClosed).toBe(0);
        activePc!.connectionState = 'failed';
        activePc!.dispatchEvent(new Event('connectionstatechange'));
        expect(pcClosed).toBe(1);
        expect(activeTimers.size).toBe(0);
        expect(streams.sent.length).toBeGreaterThanOrEqual(0);
      }

      {
        // Safe mock fallback: bufferedAmount drains or stays buffered without bufferedamountlow -> single LINGER_MS deadline closes pc once.
        const { transport, streams } = await dialFixture();
        streams.bufferedAmount = 64;
        transport.close({ closeCode: 0, reason: 'fallback' });
        expect(pcClosed).toBe(0);
        expect(activeTimers.size).toBe(1);
        const [timerId, entry] = [...activeTimers.entries()][0]!;
        expect(entry.ms).toBe(1_000);
        activeTimers.delete(timerId);
        entry.fn();
        expect(pcClosed).toBe(1);
        expect(activeTimers.size).toBe(0);
      }
    } finally {
      Reflect.set(globalThis, 'setTimeout', origSetTimeout);
      Reflect.set(globalThis, 'clearTimeout', origClearTimeout);
    }
  });

  test('dialRtcDoor short-circuits pre-aborted signals and close() ignores prototype-inherited close info', async () => {
    let constructed = 0;
    let pcClosed = 0;
    class GuardChannel extends EventTarget {
      readyState: RTCDataChannelState = 'open';
      binaryType: BinaryType = 'arraybuffer';
      bufferedAmount = 0;
      bufferedAmountLowThreshold = 0;
      send() {}
    }
    class GuardPC extends EventTarget {
      connectionState: RTCPeerConnectionState = 'connected';
      iceConnectionState: RTCIceConnectionState = 'connected';
      constructor() {
        super();
        constructed += 1;
      }
      createDataChannel() {
        return new GuardChannel();
      }
      async createOffer() {
        return { type: 'offer' as const, sdp: 'v=0\r\na=mid:0\r\n' };
      }
      async setLocalDescription() {}
      async setRemoteDescription() {}
      close() {
        pcClosed += 1;
        this.connectionState = 'closed';
      }
    }
    Reflect.set(globalThis, 'RTCPeerConnection', GuardPC);

    const aborted = new AbortController();
    aborted.abort();
    await expect(dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(3), 500, aborted.signal)).rejects.toThrow('door: unreachable');
    expect(constructed).toBe(0);
    expect(datagramWriter(JSON.parse('null'))).toBeNull();

    const transport = await dialRtcDoor('127.0.0.1', 28845, new Uint8Array(32).fill(3), 500);
    const closedPromise = transport.closed;
    transport.close(Object.create({ closeCode: 99, reason: 'spoofed' }));
    expect(await closedPromise).toEqual({ closeCode: 0, reason: '' });
    expect(pcClosed).toBe(1);
  });
});

describe('DoorVoice fatal UTF-8, callback isolation, control cap, and stored prototype hardening', () => {
  const origIdb = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB');
  const origWt = Object.getOwnPropertyDescriptor(globalThis, 'WebTransport');

  afterEach(() => {
    if (origIdb) Object.defineProperty(globalThis, 'indexedDB', origIdb);
    else Reflect.deleteProperty(globalThis, 'indexedDB');
    if (origWt) Object.defineProperty(globalThis, 'WebTransport', origWt);
    else Reflect.deleteProperty(globalThis, 'WebTransport');
  });

  function installFakeIdb(storeMap: Map<string, unknown>): void {
    type FakeReq = { result: unknown; onsuccess: (() => void) | null; onerror: (() => void) | null; onupgradeneeded?: (() => void) | null };
    Object.defineProperty(globalThis, 'indexedDB', {
      configurable: true,
      value: {
        open() {
          const req: FakeReq = { result: null, onsuccess: null, onerror: null, onupgradeneeded: null };
          const db = {
            close() {},
            transaction: () => ({
              objectStore: () => ({
                get(k: string) {
                  const r: FakeReq = { result: storeMap.get(k), onsuccess: null, onerror: null };
                  queueMicrotask(() => r.onsuccess?.());
                  return r;
                },
              }),
            }),
          };
          req.result = db;
          queueMicrotask(() => req.onsuccess?.());
          return req;
        },
      },
    });
  }

  async function flushStreams(): Promise<void> {
    for (let i = 0; i < 4; i += 1) {
      await new Promise<void>((resolve) => setImmediate(resolve));
    }
  }

  test('doorRecord rejects prototype-inherited fields and invalid rtcPort/relay values', async () => {
    const pin = new Uint8Array(32).fill(0x33);
    const validPins = { gateway: new Uint8Array(32).fill(0x11), port: 28844, pins: [{ sha256: pin, notAfter: Math.floor(Date.now() / 1000) + 3600 }] };
    const protoRecord = Object.create({ label: 'spoof', pins: validPins, hosts: ['127.0.0.1'], rtcPort: 28845 });
    installFakeIdb(new Map<string, unknown>([['record', protoRecord]]));
    expect(await doorRecord()).toBeNull();

    const badPortRecord = Object.assign(Object.create({ rtcPort: 28845 }), {
      label: 'ok',
      pins: validPins,
      hosts: ['127.0.0.1'],
      rtcPort: Number.NaN,
      relay: { host: 'relay.test', port: 99999, rtcPort: null },
    });
    installFakeIdb(new Map<string, unknown>([['record', badPortRecord]]));
    const loaded = await doorRecord();
    expect(loaded?.label).toBe('ok');
    expect(loaded?.rtcPort).toBeNull();
    expect(loaded?.relay).toBeNull();
  });

  test('DoorVoice isolates throwing callbacks, rejects oversized sendControl, and tears down on invalid UTF-8 control frame', async () => {
    const pair = await crypto.subtle.generateKey({ name: 'Ed25519' }, false, ['sign', 'verify']);
    const pin = new Uint8Array(32).fill(0x44);
    const record: DoorRecord = {
      label: 'boundary-voice',
      pins: { gateway: new Uint8Array(32).fill(0x22), port: 28844, pins: [{ sha256: pin, notAfter: Math.floor(Date.now() / 1000) + 3600 }] },
      hosts: ['192.0.2.1'],
      rtcPort: null,
      passkey: null,
      relay: null,
    };
    installFakeIdb(new Map<string, unknown>([['keys', pair], ['record', record]]));

    let controlCtrl!: ReadableStreamDefaultController<Uint8Array>;
    let dgramCtrl!: ReadableStreamDefaultController<Uint8Array>;
    let closeInfo: { closeCode?: number; reason?: string } | undefined;
    let resolveClosed!: (info: { closeCode?: number; reason?: string }) => void;

    class BoundaryWT {
      readonly ready = Promise.resolve();
      readonly closed = new Promise<{ closeCode?: number; reason?: string }>((resolve) => {
        resolveClosed = resolve;
      });
      readonly incomingBidirectionalStreams: ReadableStream<{ readable: ReadableStream<Uint8Array>; writable: WritableStream<Uint8Array> }>;
      readonly datagrams = {
        readable: new ReadableStream<Uint8Array>({ start: (c) => { dgramCtrl = c; } }),
        writable: new WritableStream<Uint8Array>({ write() {} }),
        maxDatagramSize: 1200,
      };
      constructor() {
        const challenge = new Uint8Array(65);
        challenge[0] = 1;
        challenge.fill(9, 1, 33);
        challenge.set(pin, 33);
        const verdict = new Uint8Array([1, 1, 0, 0, 0, 0, 2, 0x6f, 0x6b]);
        const knockStream = {
          readable: new ReadableStream<Uint8Array>({
            start(c) {
              c.enqueue(frameLen32(challenge));
              c.enqueue(frameLen32(verdict));
              c.close();
            },
          }),
          writable: new WritableStream<Uint8Array>({ write() {} }),
        };
        this.incomingBidirectionalStreams = new ReadableStream({ start(c) { c.enqueue(knockStream); } });
      }
      async createBidirectionalStream() {
        return {
          readable: new ReadableStream<Uint8Array>({
            start(c) {
              controlCtrl = c;
              const accept = new TextEncoder().encode(JSON.stringify({ codec: 'opus', media: 'datagram', epoch: 1, uplink_kbps: 24, reply_kbps: 24 }));
              c.enqueue(frameLen32(accept));
            },
          }),
          writable: new WritableStream<Uint8Array>({ write() {} }),
        };
      }
      close(info?: { closeCode?: number; reason?: string }) {
        closeInfo = info;
        resolveClosed(info ?? { closeCode: 0, reason: '' });
      }
    }
    Object.defineProperty(globalThis, 'WebTransport', { configurable: true, value: BoundaryWT });

    const seenCtrl: string[] = [];
    const seenReplies: number[] = [];
    const voice = await DoorVoice.open({
      onControl(text) {
        seenCtrl.push(text);
        if (seenCtrl.length === 1) throw new Error('owner control boom');
      },
      onReply(header) {
        seenReplies.push(header.seq);
        if (seenReplies.length === 1) throw new Error('owner reply boom');
      },
    });

    // Oversized control frame is refused before writing to the wire.
    await expect(voice.sendControl('a'.repeat((1 << 20) + 1))).rejects.toThrow('door: frame-too-large');

    // Throwing onControl does not kill the session; voice-internal frame is suppressed; next frame still arrives.
    controlCtrl.enqueue(frameLen32(new TextEncoder().encode(JSON.stringify({ type: 'state', id: 1 }))));
    controlCtrl.enqueue(frameLen32(new TextEncoder().encode(JSON.stringify({ voice: 'ping' }))));
    controlCtrl.enqueue(frameLen32(new TextEncoder().encode(JSON.stringify({ type: 'state', id: 2 }))));
    // Throwing onReply does not kill datagram pump; second reply still arrives.
    dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 1, seq: 1, mediaTs: 0 }, Uint8Array.of(1))!);
    dgramCtrl.enqueue(encodeMediaFrame({ kind: MEDIA_KIND_REPLY, flags: 0, epoch: 1, seq: 2, mediaTs: 480 }, Uint8Array.of(2))!);
    await flushStreams();
    expect(seenCtrl).toHaveLength(2);
    expect(seenReplies).toEqual([1, 2]);
    expect(closeInfo).toBeUndefined();

    // Fatal invalid UTF-8 bytes in a control frame tear down the session with closeCode=1, reason='control'.
    controlCtrl.enqueue(frameLen32(new Uint8Array([0xff, 0xfe])));
    await flushStreams();
    expect(closeInfo).toEqual({ closeCode: 1, reason: 'control' });
    expect(await voice.closed).toEqual({ code: 1, reason: 'control' });
  });
});
