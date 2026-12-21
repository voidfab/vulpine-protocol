/**
 * Opus for `vulpine/voice/1` in a browser, through WebCodecs. The mic goes up as 20 ms
 * Opus packets at 24 kHz mono and the reply comes back the same way (docs/contracts/reach-voice.v1.md). A browser
 * without WebCodecs' audio codecs has no Opus here: `opusSupport` says so, and no fallback encoder is shipped.
 *
 * Plain TypeScript: does not accept Effect's bundle cost for browser-clean `packages/`.
 */
import type { Bytes } from './doorWire';

const RATE_HZ = 24_000;
/** Samples in one 20 ms frame. */
export const OPUS_FRAME_SAMPLES = 480;
const FRAME_US = 20_000;
const OPUS_CONFIG = { codec: 'opus', sampleRate: RATE_HZ, numberOfChannels: 1 } as const;

interface CloseableOpusUnit {
  readonly state: string;
  close(): void;
  flush(): Promise<void>;
}

function isSupportedResult(result: unknown): boolean {
  return result !== null && typeof result === 'object' && Reflect.get(result, 'supported') === true;
}

async function unitSupportsOpus(ctor: unknown): Promise<boolean> {
  if (typeof ctor !== 'function') return false;
  const check: unknown = Reflect.get(ctor, 'isConfigSupported');
  if (typeof check !== 'function') return false;
  try {
    return isSupportedResult(await Reflect.apply(check, ctor, [OPUS_CONFIG]));
  } catch {
    /* REASON: WebCodecs probe rejections fail closed to unsupported */
    return false;
  }
}

function validateBitrateKbps(kbps: number): void {
  if (!Number.isFinite(kbps) || kbps <= 0 || kbps > 512) {
    throw new RangeError('opus bitrate kbps must be finite and within (0, 512]');
  }
}

function isUnitClosed(closed: boolean, unit: CloseableOpusUnit): boolean {
  return closed || unit.state === 'closed';
}

function safeCloseUnit(unit: CloseableOpusUnit): void {
  if (unit.state === 'closed') return;
  try {
    unit.close();
  } catch {
    // REASON: idempotent close absorbs already-closed state errors.
  }
}

function configureUnit(unit: CloseableOpusUnit, apply: () => void, onFail: () => void): void {
  try {
    apply();
  } catch (err) {
    onFail();
    safeCloseUnit(unit);
    throw err;
  }
}

async function flushUnit(unit: CloseableOpusUnit, isClosed: () => boolean): Promise<void> {
  if (isUnitClosed(isClosed(), unit)) return;
  try {
    await unit.flush();
  } catch (err) {
    if (!isClosed()) throw err;
  }
}

function isNonEmptyPacket(packet: unknown): packet is Uint8Array {
  return packet instanceof Uint8Array && packet.byteLength > 0;
}

function extractPcm(data: AudioData, closed: boolean): Float32Array<ArrayBuffer> | null {
  try {
    if (closed || data.numberOfFrames <= 0) return null;
    const pcm = new Float32Array(data.numberOfFrames);
    data.copyTo(pcm, { planeIndex: 0, format: 'f32-planar' });
    return pcm;
  } finally {
    data.close();
  }
}

/** Whether this browser can encode and decode the session's Opus. */
export async function opusSupport(scope: typeof globalThis = globalThis): Promise<boolean> {
  if (!scope || typeof scope !== 'object') return false;
  const [encode, decode] = await Promise.all([
    unitSupportsOpus(Reflect.get(scope, 'AudioEncoder')),
    unitSupportsOpus(Reflect.get(scope, 'AudioDecoder')),
  ]);
  return encode && decode;
}

/** The mic's encoder: 480-sample PCM16 frames in, one Opus packet out per frame. */
export class MicEncoder {
  private readonly encoder: AudioEncoder;
  private frames = 0;
  private closed = false;

  constructor(kbps: number, onPacket: (packet: Bytes) => void) {
    validateBitrateKbps(kbps);
    if (typeof onPacket !== 'function') {
      throw new TypeError('opus packet callback must be a function');
    }
    this.encoder = new AudioEncoder({
      output: (chunk) => {
        this.emitChunk(chunk, onPacket);
      },
      error: () => {
        this.closed = true;
      },
    });
    configureUnit(
      this.encoder,
      () => {
        this.encoder.configure({ ...OPUS_CONFIG, bitrate: kbps * 1000, opus: { frameDuration: FRAME_US, format: 'opus' } });
      },
      () => {
        this.closed = true;
      },
    );
  }

  private emitChunk(chunk: EncodedAudioChunk, onPacket: (packet: Bytes) => void): void {
    if (this.closed || chunk.byteLength <= 0) return;
    const packet = new Uint8Array(chunk.byteLength);
    chunk.copyTo(packet);
    if (!this.closed) onPacket(packet);
  }

  /** Encode one frame of exactly 480 samples. */
  encode(pcm: Int16Array<ArrayBuffer>): void {
    if (!(pcm instanceof Int16Array) || pcm.length !== OPUS_FRAME_SAMPLES) {
      throw new RangeError(`opus frame must be exactly ${OPUS_FRAME_SAMPLES} samples`);
    }
    if (isUnitClosed(this.closed, this.encoder)) return;
    const data = new AudioData({ format: 's16', sampleRate: RATE_HZ, numberOfFrames: OPUS_FRAME_SAMPLES, numberOfChannels: 1, timestamp: this.frames * FRAME_US, data: pcm });
    this.frames += 1;
    try {
      this.encoder.encode(data);
    } finally {
      data.close();
    }
  }

  /** Wait for every frame given so far to come out. */
  async flush(): Promise<void> {
    await flushUnit(this.encoder, () => this.closed);
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    safeCloseUnit(this.encoder);
  }
}

/** The reply's decoder: one Opus packet in, its PCM out as floats. */
export class ReplyDecoder {
  private readonly decoder: AudioDecoder;
  private packets = 0;
  private closed = false;

  constructor(onPcm: (pcm: Float32Array<ArrayBuffer>) => void) {
    if (typeof onPcm !== 'function') {
      throw new TypeError('opus pcm callback must be a function');
    }
    this.decoder = new AudioDecoder({
      output: (data) => {
        this.emitDecoded(data, onPcm);
      },
      error: () => {
        this.closed = true;
      },
    });
    configureUnit(
      this.decoder,
      () => {
        this.decoder.configure(OPUS_CONFIG);
      },
      () => {
        this.closed = true;
      },
    );
  }

  private emitDecoded(data: AudioData, onPcm: (pcm: Float32Array<ArrayBuffer>) => void): void {
    const pcm = extractPcm(data, this.closed);
    if (pcm !== null && !this.closed) onPcm(pcm);
  }

  decode(packet: Uint8Array): void {
    if (isUnitClosed(this.closed, this.decoder) || !isNonEmptyPacket(packet)) return;
    this.decoder.decode(new EncodedAudioChunk({ type: 'key', timestamp: this.packets * FRAME_US, data: packet }));
    this.packets += 1;
  }

  async flush(): Promise<void> {
    await flushUnit(this.decoder, () => this.closed);
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    safeCloseUnit(this.decoder);
  }
}
