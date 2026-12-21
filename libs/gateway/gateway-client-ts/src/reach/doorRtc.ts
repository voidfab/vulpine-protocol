/**
 * A browser's connection to a reach WebRTC door, for a browser that cannot use the
 * WebTransport one. The contract is the WebRTC section of docs/contracts/reach-door.v1.md; the Rust side is
 * the reach library.
 *
 * - There is no signalling. The page makes an offer, builds the door's answer itself from the door's address and
 *   one pinned certificate hash, and applies it. The browser then refuses any door whose certificate is not that
 *   one.
 * - A WebRTC connection has two data channels and nothing else. `RtcDoorTransport` gives the door client what it
 *   uses of a WebTransport: streams (multiplexed as frames on the reliable channel) and datagrams (the unreliable
 *   channel).
 *
 * Plain TypeScript: does not accept Effect's bundle cost for browser-clean `packages/`.
 */
import { isPlainObject, ownProp } from '#textBoundary';
import {
  RTC_CHUNK_MAX,
  RTC_DATAGRAMS,
  RTC_DATAGRAM_MAX,
  RTC_STREAMS,
  decodeRtcFrame,
  encodeRtcFrame,
  rtcDoorAnswer,
  rtcStreamId,
  type Bytes,
  type RtcFrame,
} from './doorWire';

/** One two-way stream, as the door client reads and writes it. */
export interface DoorStream {
  readonly readable: ReadableStream<Uint8Array>;
  readonly writable: WritableStream<Uint8Array>;
}

/** How a session closed. */
interface CloseInfo {
  closeCode?: number;
  reason?: string;
}

/** What the door client needs of a connection to a door. A WebTransport is one; `RtcDoorTransport` is the other. */
export interface DoorTransport {
  readonly incomingBidirectionalStreams: ReadableStream<DoorStream>;
  createBidirectionalStream(): Promise<DoorStream>;
  readonly datagrams: {
    readonly readable: ReadableStream<Uint8Array>;
    /** What a browser from before `createWritable` has in its place. Safari never had it. */
    readonly writable?: WritableStream<Uint8Array>;
    /** The standard's way to a stream that sends datagrams (Safari 26.4, Chromium 159, Firefox 155). */
    createWritable?(): WritableStream<Uint8Array>;
    readonly maxDatagramSize: number;
  };
  readonly closed: Promise<CloseInfo>;
  close(info?: CloseInfo): void;
}

function selectDatagramWritable(datagrams: DoorTransport['datagrams']): WritableStream<Uint8Array> | undefined {
  return typeof datagrams.createWritable === 'function' ? datagrams.createWritable() : datagrams.writable;
}

/**
 * A writer for a session's datagrams: through the standard's `createWritable()` where the browser has it, and
 * through the older `writable` where it does not. Null when the transport has neither.
 */
export function datagramWriter(datagrams: DoorTransport['datagrams']): WritableStreamDefaultWriter<Uint8Array> | null {
  if (!datagrams || typeof datagrams !== 'object') return null;
  const stream = selectDatagramWritable(datagrams);
  return stream === undefined ? null : stream.getWriter();
}

/** A stream or a session that ended without a clean end. The door client knows it by its name. */
class DoorClosed extends Error {
  constructor(why: string, cause?: unknown) {
    super(`door: ${why}`, cause === undefined ? undefined : { cause });
    this.name = 'DoorClosed';
  }
}

/** Why a dial failed. `unpinned`: a door answered, and its certificate was not the one this attempt named. */
export class RtcDialError extends Error {
  constructor(readonly unpinned: boolean) {
    super(unpinned ? 'door: unpinned' : 'door: unreachable');
    this.name = 'RtcDialError';
  }
}

/** The most unread bytes one stream holds: a data channel cannot be told to wait, so a session over it is closed. */
const UNREAD_MAX = 8 << 20;
/** How much may wait in the reliable channel before a writer waits. */
const SEND_HIGH = 1 << 20;
/** How many datagrams wait for a reader; a newer one is dropped when it is full. */
const DATAGRAMS_QUEUED = 256;
/** How far ahead of the last stream it opened the door may name one. */
const STREAMS_AHEAD_MAX = 256;
/** How long a closed session is given to hand its close frame to the door. */
const LINGER_MS = 1_000;
/** Safe fallback wake when a mock or engine channel drains without firing `bufferedamountlow`. */
const SEND_FALLBACK_MS = 25;

interface Entry {
  /** Where this stream's bytes go; null once nobody reads it. */
  reader: ReadableStreamDefaultController<Uint8Array> | null;
  /** The door reads no more of this stream: writing fails with this code. */
  stopped: number | null;
  /** True once this end closed or aborted its writable side. */
  writeClosed: boolean;
  /** Wakes a write paused on channel backpressure if the peer stops this stream. */
  wakeWrite?: () => void;
}

function isU32Code(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 0xffff_ffff;
}

function normalizeCloseInfo(info: unknown): { code: number; reason: string } {
  if (!isPlainObject(info)) return { code: 0, reason: '' };
  const rawCode = ownProp(info, 'closeCode');
  const rawReason = ownProp(info, 'reason');
  return {
    code: isU32Code(rawCode) ? rawCode : 0,
    reason: typeof rawReason === 'string' ? rawReason : '',
  };
}

function safeErrorReader(reader: ReadableStreamDefaultController<Uint8Array> | null, err: Error): void {
  if (reader === null) return;
  try {
    reader.error(err);
  } catch {
    // REASON: Stream reader may already be closed/cancelled during teardown; continue releasing peers.
  }
}

function safeCloseController<T>(controller: ReadableStreamDefaultController<T> | undefined): void {
  if (controller === undefined) return;
  try {
    controller.close();
  } catch {
    // REASON: Stream controller may already be closed/cancelled during teardown; continue releasing peers.
  }
}

function safeClosePeerConnection(pc: RTCPeerConnection): void {
  try {
    pc.close();
  } catch {
    // REASON: PeerConnection close during teardown must not block session cleanup.
  }
}

function decodeIncomingFrame(data: unknown): RtcFrame | null {
  return data instanceof ArrayBuffer ? decodeRtcFrame(new Uint8Array(data)) : null;
}

function isIncomingBidiId(id: number, theirs: number): boolean {
  return (id & 1) !== 0 && (id & 2) === 0 && (id >>> 2) >= theirs;
}

function clampDialWaitMs(waitMs: number): number {
  return Number.isFinite(waitMs) && waitMs >= 0 ? Math.min(waitMs, 0x7fff_ffff) : 0;
}

function isRtcReached(pc: RTCPeerConnection): boolean {
  return pc.iceConnectionState === 'connected' || pc.iceConnectionState === 'completed';
}

function isRtcConnectionFailed(pc: RTCPeerConnection): boolean {
  return pc.connectionState === 'failed' || pc.connectionState === 'closed';
}

function isRtcFailed(pc: RTCPeerConnection, channels: readonly RTCDataChannel[]): boolean {
  return isRtcConnectionFailed(pc) || channels.some((channel) => channel.readyState === 'closed');
}

function allChannelsOpen(channels: readonly RTCDataChannel[]): boolean {
  return channels.every((channel) => channel.readyState === 'open');
}

/** One connection to a WebRTC door, shaped as the part of WebTransport the door client uses. */
class RtcDoorTransport implements DoorTransport {
  readonly incomingBidirectionalStreams: ReadableStream<DoorStream>;
  readonly datagrams: DoorTransport['datagrams'];
  readonly closed: Promise<CloseInfo>;
  private readonly entries = new Map<number, Entry>();
  private readonly listeners = new AbortController();
  private incoming: ReadableStreamDefaultController<DoorStream> | undefined;
  private inbox: ReadableStreamDefaultController<Uint8Array> | undefined;
  private settle: { resolve: (info: CloseInfo) => void; reject: (err: DoorClosed) => void } | undefined;
  private lingerTimer: ReturnType<typeof setTimeout> | undefined;
  private over = false;
  /** This end's next two-way stream, and how many the door has opened. */
  private next = 0;
  private theirs = 0;

  constructor(
    private readonly pc: RTCPeerConnection,
    private readonly streams: RTCDataChannel,
    private readonly lossy: RTCDataChannel,
  ) {
    // A reader that cancels takes its queue with it: there is then nothing here to close.
    this.incomingBidirectionalStreams = new ReadableStream<DoorStream>({
      start: (controller) => void (this.incoming = controller),
      cancel: () => void (this.incoming = undefined),
    });
    this.closed = new Promise<CloseInfo>((resolve, reject) => void (this.settle = { resolve, reject }));
    // A session nobody is waiting on still ends: settling it here keeps its rejection from being an unhandled one.
    void Promise.allSettled([this.closed]);
    this.datagrams = {
      readable: new ReadableStream<Uint8Array>(
        { start: (controller) => void (this.inbox = controller), cancel: () => void (this.inbox = undefined) },
        new CountQueuingStrategy({ highWaterMark: DATAGRAMS_QUEUED }),
      ),
      writable: new WritableStream<Uint8Array>({ write: (chunk) => this.sendDatagram(chunk) }),
      maxDatagramSize: RTC_DATAGRAM_MAX,
    };
    this.attachChannelListeners();
  }

  private attachChannelListeners(): void {
    const on = { signal: this.listeners.signal };
    this.streams.bufferedAmountLowThreshold = SEND_HIGH;
    this.streams.addEventListener('message', (event) => this.onMessage(event.data), on);
    this.lossy.addEventListener('message', (event) => this.onDatagram(event.data), on);
    const lost = () => this.lost();
    // (An event carries no cause: the channel or the connection simply ended.)
    this.streams.addEventListener('close', lost, on);
    this.streams.addEventListener('error', lost, on);
    this.lossy.addEventListener('close', lost, on);
    this.pc.addEventListener('connectionstatechange', () => {
      if (isRtcConnectionFailed(this.pc)) lost();
    }, on);
  }

  createBidirectionalStream(): Promise<DoorStream> {
    if (this.over) return Promise.reject(new DoorClosed('lost'));
    const id = rtcStreamId(this.next, false, false);
    this.next += 1;
    return Promise.resolve(this.stream(id));
  }

  /** Close the session: the door is told the code and the reason. */
  close(info: CloseInfo = {}): void {
    if (this.over) return;
    const { code, reason } = normalizeCloseInfo(info);
    this.send({ kind: 'close', code, reason });
    this.finish({ closeCode: code, reason }, LINGER_MS);
  }

  /** The connection is gone without a close frame; `cause` is what said so, when something did. */
  lost(cause?: unknown): void {
    if (this.over) return;
    this.over = true;
    this.settle?.reject(new DoorClosed('lost', cause));
    this.release();
    safeClosePeerConnection(this.pc);
  }

  private hasBufferedClose(): boolean {
    return this.streams.readyState === 'open' && this.streams.bufferedAmount > 0 && !isRtcConnectionFailed(this.pc);
  }

  private shouldLinger(lingerMs: number): boolean {
    return Number.isFinite(lingerMs) && lingerMs > 0 && this.hasBufferedClose();
  }

  private armLingerClose(lingerMs: number): void {
    // The close frame is still on its way out: wait for bufferedamountlow / close / connectionstatechange,
    // bounded by a single LINGER_MS deadline timer (also the safe fallback when a mock never emits bufferedamountlow).
    const waiter = new AbortController();
    let closed = false;
    const closeNow = () => {
      if (closed) return;
      closed = true;
      waiter.abort();
      this.clearLingerTimer();
      safeClosePeerConnection(this.pc);
    };
    const check = () => {
      if (!this.shouldLinger(lingerMs)) closeNow();
    };
    this.streams.bufferedAmountLowThreshold = 0;
    const on = { signal: waiter.signal };
    this.streams.addEventListener('bufferedamountlow', check, on);
    this.streams.addEventListener('closing', check, on);
    this.streams.addEventListener('close', closeNow, on);
    this.streams.addEventListener('error', closeNow, on);
    this.pc.addEventListener('connectionstatechange', check, on);
    this.lingerTimer = setTimeout(closeNow, clampDialWaitMs(lingerMs));
    check();
  }

  private clearLingerTimer(): void {
    if (this.lingerTimer === undefined) return;
    clearTimeout(this.lingerTimer);
    this.lingerTimer = undefined;
  }

  private finish(info: CloseInfo, lingerMs: number): void {
    if (this.over) return;
    this.over = true;
    this.settle?.resolve(info);
    this.release();
    if (!this.shouldLinger(lingerMs)) {
      safeClosePeerConnection(this.pc);
      return;
    }
    this.armLingerClose(lingerMs);
  }

  /** End every stream and the two queues: nothing more arrives. */
  private release(): void {
    this.listeners.abort();
    this.clearLingerTimer();
    const closedErr = new DoorClosed('closed');
    for (const entry of this.entries.values()) {
      const wake = entry.wakeWrite;
      entry.wakeWrite = undefined;
      wake?.();
      safeErrorReader(entry.reader, closedErr);
      entry.reader = null;
    }
    this.entries.clear();
    safeCloseController(this.incoming);
    this.incoming = undefined;
    safeCloseController(this.inbox);
    this.inbox = undefined;
  }

  private sendBytes(bytes: Bytes | null): void {
    if (bytes === null) return;
    try {
      this.streams.send(bytes);
    } catch (err) {
      // A reliable channel that will not take a frame has lost it, and a stream with a hole is no stream.
      this.lost(err);
    }
  }

  private send(frame: RtcFrame): void {
    if (this.over || this.streams.readyState !== 'open') return;
    this.sendBytes(encodeRtcFrame(frame));
  }

  private sendLossyChunk(chunk: Uint8Array): Promise<void> {
    if (this.lossy.readyState !== 'open') return Promise.resolve();
    try {
      this.lossy.send(Uint8Array.from(chunk));
      return Promise.resolve();
    } catch (err) {
      // The channel's own refusals (closing, no room) are that loss. Anything else is a fault and is said.
      return err instanceof DOMException ? Promise.resolve() : Promise.reject(new DoorClosed('datagram', err));
    }
  }

  private sendDatagram(chunk: Uint8Array): Promise<void> {
    if (!(chunk instanceof Uint8Array) || chunk.length > RTC_DATAGRAM_MAX) {
      return Promise.reject(new DoorClosed('datagram-too-large'));
    }
    return this.over ? Promise.reject(new DoorClosed('lost')) : this.sendLossyChunk(chunk);
  }

  private canReceiveDatagram(data: unknown): data is ArrayBuffer {
    return !this.over && data instanceof ArrayBuffer && this.inbox !== undefined;
  }

  private onDatagram(data: unknown): void {
    if (!this.canReceiveDatagram(data)) return;
    if ((this.inbox!.desiredSize ?? 0) > 0) this.inbox!.enqueue(new Uint8Array(data));
  }

  private dispatchFrame(frame: RtcFrame): void {
    if (frame.kind === 'close') return this.finish({ closeCode: frame.code, reason: frame.reason }, 0);
    const entry = this.entryOf(frame.stream);
    if (entry !== null) this.deliver(frame, entry);
  }

  private onMessage(data: unknown): void {
    if (this.over) return;
    const frame = decodeIncomingFrame(data);
    if (frame === null) return this.fail(1, 'frame');
    this.dispatchFrame(frame);
  }

  private deliverStop(stream: number, code: number, entry: Entry): void {
    entry.stopped = code;
    const wake = entry.wakeWrite;
    entry.wakeWrite = undefined;
    wake?.();
    this.reapEntry(stream, entry);
  }

  private deliverData(bytes: Uint8Array, reader: ReadableStreamDefaultController<Uint8Array>): void {
    reader.enqueue(bytes);
    if ((reader.desiredSize ?? 0) < 0) this.fail(7, 'unread');
  }

  private deliverEnd(frame: { kind: 'fin' | 'reset'; stream: number; code?: number }, entry: Entry, reader: ReadableStreamDefaultController<Uint8Array>): void {
    entry.reader = null;
    if (frame.kind === 'fin') reader.close();
    else reader.error(new DoorClosed(`reset ${frame.code}`));
    this.reapEntry(frame.stream, entry);
  }

  private deliver(frame: Exclude<RtcFrame, { kind: 'close' }>, entry: Entry): void {
    if (frame.kind === 'stop') return this.deliverStop(frame.stream, frame.code, entry);
    const reader = entry.reader;
    if (reader === null) return;
    if (frame.kind === 'data') return this.deliverData(frame.bytes, reader);
    this.deliverEnd(frame, entry, reader);
  }

  private isEntryDone(entry: Entry): boolean {
    return entry.reader === null && (entry.writeClosed || entry.stopped !== null);
  }

  private reapEntry(id: number, entry: Entry): void {
    if (this.isEntryDone(entry) && this.entries.get(id) === entry) this.entries.delete(id);
  }

  private openIncomingUpTo(ordinal: number): void {
    for (let at = this.theirs; at <= ordinal; at += 1) {
      this.incoming?.enqueue(this.stream(rtcStreamId(at, false, true)));
    }
    this.theirs = ordinal + 1;
  }

  private openIncomingEntry(id: number): Entry | null {
    if (!isIncomingBidiId(id, this.theirs)) return null;
    const ordinal = id >>> 2;
    if (ordinal - this.theirs >= STREAMS_AHEAD_MAX) {
      this.fail(7, 'streams');
      return null;
    }
    this.openIncomingUpTo(ordinal);
    return this.entries.get(id) ?? null;
  }

  /** The stream a frame names. A two-way stream the door opens exists from its first frame, as do the lower ones. */
  private entryOf(id: number): Entry | null {
    return this.entries.get(id) ?? this.openIncomingEntry(id);
  }

  private stream(id: number): DoorStream {
    const entry: Entry = { reader: null, stopped: null, writeClosed: false };
    this.entries.set(id, entry);
    const readable = new ReadableStream<Uint8Array>(
      {
        start: (controller) => void (entry.reader = controller),
        cancel: () => {
          entry.reader = null;
          this.send({ kind: 'stop', stream: id, code: 0 });
          this.reapEntry(id, entry);
        },
      },
      new ByteLengthQueuingStrategy({ highWaterMark: UNREAD_MAX }),
    );
    const writable = new WritableStream<Uint8Array>({
      write: (chunk) => this.write(id, entry, chunk),
      close: () => {
        entry.writeClosed = true;
        this.send({ kind: 'fin', stream: id });
        this.reapEntry(id, entry);
      },
      abort: () => {
        entry.writeClosed = true;
        this.send({ kind: 'reset', stream: id, code: 0 });
        this.reapEntry(id, entry);
      },
    });
    return { readable, writable };
  }

  private isSendBufferFull(): boolean {
    return this.streams.readyState === 'open' && this.streams.bufferedAmount > SEND_HIGH;
  }

  private needsSendRoom(entry: Entry): boolean {
    return !this.over && entry.stopped === null && this.isSendBufferFull();
  }

  private waitForSendRoom(entry: Entry): Promise<void> {
    if (!this.needsSendRoom(entry)) return Promise.resolve();
    return new Promise<void>((resolve) => {
      const waiter = new AbortController();
      let fallback: ReturnType<typeof setTimeout> | undefined;
      let settled = false;
      const wake = () => {
        if (settled) return;
        settled = true;
        if (fallback !== undefined) clearTimeout(fallback);
        waiter.abort();
        if (entry.wakeWrite === wake) entry.wakeWrite = undefined;
        resolve();
      };
      entry.wakeWrite = wake;
      const on = { signal: waiter.signal, once: true };
      this.streams.addEventListener('bufferedamountlow', wake, on);
      this.streams.addEventListener('closing', wake, on);
      this.streams.addEventListener('close', wake, on);
      this.streams.addEventListener('error', wake, on);
      this.listeners.signal.addEventListener('abort', wake, on);
      fallback = setTimeout(wake, SEND_FALLBACK_MS);
      if (!this.needsSendRoom(entry)) wake();
    });
  }

  private assertWritable(id: number, entry: Entry): void {
    if (this.over) throw new DoorClosed('lost');
    if (entry.stopped !== null) {
      entry.writeClosed = true;
      this.reapEntry(id, entry);
      throw new DoorClosed(`stopped ${entry.stopped}`);
    }
  }

  private async write(id: number, entry: Entry, chunk: Uint8Array): Promise<void> {
    this.assertWritable(id, entry);
    for (let at = 0; at < chunk.length; at += RTC_CHUNK_MAX) {
      // A writer that outruns the network waits here: the channel's own buffer is the only one.
      while (this.needsSendRoom(entry)) await this.waitForSendRoom(entry);
      this.assertWritable(id, entry);
      this.send({ kind: 'data', stream: id, bytes: chunk.slice(at, at + RTC_CHUNK_MAX) });
    }
  }

  /** The door broke the contract or went over a cap: both ends read the code. */
  private fail(code: number, word: string): void {
    if (this.over) return;
    this.send({ kind: 'close', code, reason: word });
    this.finish({ closeCode: code, reason: word }, LINGER_MS);
  }
}

/** Resolves when every channel is open; rejects when the connection failed, the wait ran out or `signal` fired. */
function opened(pc: RTCPeerConnection, channels: readonly RTCDataChannel[], waitMs: number, signal: AbortSignal | undefined): Promise<void> {
  return new Promise((resolve, reject) => {
    const listening = new AbortController();
    let reached = false;
    let done = false;
    const stop = (err?: RtcDialError) => {
      if (done) return;
      done = true;
      clearTimeout(timer);
      listening.abort();
      if (err === undefined) resolve();
      else reject(err);
    };
    const check = () => {
      // ICE reached the door: a failure after this is the certificate's, not the network's.
      if (isRtcReached(pc)) reached = true;
      if (allChannelsOpen(channels)) stop();
      else if (isRtcFailed(pc, channels)) stop(new RtcDialError(reached));
    };
    const timer = setTimeout(() => stop(new RtcDialError(false)), clampDialWaitMs(waitMs));
    const on = { signal: listening.signal };
    pc.addEventListener('iceconnectionstatechange', check, on);
    pc.addEventListener('connectionstatechange', check, on);
    for (const channel of channels) {
      channel.addEventListener('open', check, on);
      channel.addEventListener('close', check, on);
    }
    signal?.addEventListener('abort', () => stop(new RtcDialError(false)), on);
    if (signal?.aborted === true) stop(new RtcDialError(false));
    else check();
  });
}

function offerMid(sdp: string | undefined): string {
  return /^a=mid:(\S+)/m.exec(sdp ?? '')?.[1] ?? '0';
}

function toRtcDialError(err: unknown): RtcDialError {
  return err instanceof RtcDialError ? err : new RtcDialError(false);
}

/** This end's offer, then the door's answer as the contract fixes it: no description is ever exchanged. */
async function describe(pc: RTCPeerConnection, host: string, port: number, pin: Uint8Array): Promise<void> {
  const offer = await pc.createOffer();
  await pc.setLocalDescription(offer);
  const sdp = rtcDoorAnswer(host, port, pin, offerMid(offer.sdp));
  if (sdp === null) throw new RtcDialError(false);
  await pc.setRemoteDescription({ type: 'answer', sdp });
}

/**
 * Dial the WebRTC door at `host` and UDP `port`, trusting the one certificate whose SHA-256 is `pin`. Resolves
 * once both channels are open. One certificate per dial: a browser checks a single hash per connection.
 */
export async function dialRtcDoor(host: string, port: number, pin: Uint8Array, waitMs: number, signal?: AbortSignal): Promise<DoorTransport> {
  if (signal?.aborted === true) throw new RtcDialError(false);
  const pc = new RTCPeerConnection({ iceServers: [] });
  const streams = pc.createDataChannel(RTC_STREAMS.label, { negotiated: true, id: RTC_STREAMS.id });
  const lossy = pc.createDataChannel(RTC_DATAGRAMS.label, { negotiated: true, id: RTC_DATAGRAMS.id, ordered: false, maxRetransmits: 0 });
  streams.binaryType = 'arraybuffer';
  lossy.binaryType = 'arraybuffer';
  // The door writes its hello as soon as the channels open, so the transport listens before they do.
  const transport = new RtcDoorTransport(pc, streams, lossy);
  try {
    await describe(pc, host, port, pin);
    await opened(pc, [streams, lossy], waitMs, signal);
    return transport;
  } catch (err) {
    transport.lost();
    throw toRtcDialError(err);
  }
}
