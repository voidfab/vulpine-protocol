/**
 * (lane, the gemma-chat vet line): the browser STT fallback.
 *
 * When the gateway's recogniser is lost but the session stays up
 * (`stt_error {recoverable: true}` under `[stt] on_fault = "text_only"`), a
 * browser skin may offer dictation through an in-browser Whisper
 * (transformers.js: WebGPU first, WASM when WebGPU fails — the shape of
 * gemma-chat's whisper.ts). Three rules hold here:
 *
 * - the offer fires only on that unavailability and is withdrawn the moment
 *   the recogniser is back (`stt_recovered`, its words, a new session, a
 *   disconnect);
 * - the words go out as a TYPED turn (`text_utterance`) flagged
 *   `stt_source: "browser"`; the flag never rides any other frame, and the
 *   browser never sends audio for it;
 * - the library and the model are fetched from the CDN only when `load()` is
 *   called (the operator's click), never at page load. The model is pinned by
 *   commit (2026-10-08): `load()` first checks that the pinned commit
 *   still resolves, then asks the hub for that commit only; its size is said
 *   in the UI before the click.
 *
 * Words transcribed while the gateway is away (the socket dropped during the
 * transcription) are queued, bounded by `BROWSER_DICTATION_QUEUE`, and sent as
 * one flagged typed turn once the reconnected session is bound.
 */

import { isPlainObject, normalizeBoundedMultilineText, ownProp, utf8ByteLength } from '#textBoundary';
import type { VoiceClientEvent } from './index';

const MAX_BROWSER_DICTATION_CHARS = 16_000;
const MAX_BROWSER_DICTATION_BYTES = 64_000;

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

/**
 * The pinned model, by commit: `revision` is the Hugging Face commit of
 * `Xenova/whisper-tiny.en` read from the hub API on 2026-10-08. Size, from the
 * hub's file list at that commit: the q8 encoder (10.1 MB) and merged decoder
 * (30.7 MB) plus the tokenizer and configs (3.7 MB), about 45 MB in all.
 */
export const BROWSER_STT_MODEL = {
  id: 'Xenova/whisper-tiny.en',
  revision: '79fb389fc764e7c395bd330e9531d9d32ada7049',
  dtype: 'q8',
  approxMegabytes: 45,
  hubUrl: 'https://huggingface.co',
  libraryUrl: 'https://cdn.jsdelivr.net/npm/@huggingface/transformers@3.0.2',
  sampleRateHz: 16000,
} as const;

/** The small file `load()` fetches first, to prove the pinned commit resolves. */
export function browserSttPinUrl(): string {
  const { hubUrl, id, revision } = BROWSER_STT_MODEL;
  return `${hubUrl}/${id}/resolve/${revision}/config.json`;
}

/** The wire flag on a browser-dictated typed turn. */
export type BrowserDictationControl = { type: 'text_utterance'; text: string; stt_source: 'browser' };

export function browserDictationControl(text: string): BrowserDictationControl | null {
  const normalized = normalizeBoundedMultilineText(text, MAX_BROWSER_DICTATION_CHARS, MAX_BROWSER_DICTATION_BYTES);
  return normalized ? { type: 'text_utterance', text: normalized, stt_source: 'browser' } : null;
}

/** The offline queue's bounds: the newest `maxLines` lines are kept (older
 * ones dropped), and a line older than `maxAgeMs` when the session comes back
 * is not sent (stale words must not become a turn minutes later). */
export const BROWSER_DICTATION_QUEUE = { maxLines: 5, maxAgeMs: 300_000 } as const;

type QueuedLine = { text: string; at: number };

function reanchorLine(line: QueuedLine, now: number): QueuedLine {
  return now < line.at ? { text: line.text, at: now } : line;
}

function isLineFresh(line: QueuedLine, now: number): boolean {
  const age = now - line.at;
  return Number.isFinite(age) && age <= BROWSER_DICTATION_QUEUE.maxAgeMs;
}

/** Browser dictation held while the gateway is away. */
export class BrowserDictationQueue {
  private lines: QueuedLine[] = [];
  /** Lines dropped by the count bound since the queue was made. */
  dropped = 0;

  get size() {
    return this.lines.length;
  }

  push(text: string, now: number): boolean {
    if (!Number.isFinite(now)) return false;
    const normalized = normalizeBoundedMultilineText(text, MAX_BROWSER_DICTATION_CHARS, MAX_BROWSER_DICTATION_BYTES);
    if (!normalized) return false;
    this.lines.push({ text: normalized, at: now });
    while (this.lines.length > BROWSER_DICTATION_QUEUE.maxLines) {
      this.lines.shift();
      this.dropped += 1;
    }
    while (this.lines.length > 1) {
      const joined = this.lines.map((line) => line.text).join(' ');
      if ([...joined].length <= MAX_BROWSER_DICTATION_CHARS && utf8ByteLength(joined) <= MAX_BROWSER_DICTATION_BYTES) {
        break;
      }
      this.lines.shift();
      this.dropped += 1;
    }
    return true;
  }

  /** Drops stale lines and returns the fresh lines joined without removing them, or null. */
  peek(now: number): string | null {
    if (!Number.isFinite(now)) return null;
    this.lines = this.lines
      .map((line) => reanchorLine(line, now))
      .filter((line) => isLineFresh(line, now));
    return this.lines.length ? this.lines.map((line) => line.text).join(' ') : null;
  }

  /** Removes queued lines after a confirmed send (defaults to all lines). */
  clear(count = this.lines.length) {
    if (!Number.isFinite(count) || count <= 0) return;
    this.lines.splice(0, Math.floor(count));
  }

  /** Empties the queue; the fresh lines joined as one turn's words, or null. */
  take(now: number): string | null {
    const words = this.peek(now);
    if (Number.isFinite(now)) this.clear();
    return words;
  }
}

/** What `sendBrowserDictation` did with the words. */
export type BrowserDictationSend = 'sent' | 'queued' | 'refused';

export type BrowserSttOffer = { offered: boolean; reason: string | null; sessionId: string | null };

export const initialBrowserSttOffer: BrowserSttOffer = { offered: false, reason: null, sessionId: null };

const WITHDRAWN = initialBrowserSttOffer;

function coerceOfferReason(reason: unknown): string {
  if (typeof reason === 'string') return reason;
  if (typeof reason === 'number') return Number.isFinite(reason) ? String(reason) : '';
  return typeof reason === 'boolean' ? String(reason) : '';
}

function nonEmptyString(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null;
}

function reduceSttErrorOffer(sttError: unknown): BrowserSttOffer {
  if (!isPlainObject(sttError) || ownProp(sttError, 'recoverable') !== true) return WITHDRAWN;
  return {
    offered: true,
    reason: coerceOfferReason(ownProp(sttError, 'reason')),
    sessionId: nonEmptyString(ownProp(sttError, 'session_id')),
  };
}

function reduceRecoveredOffer(state: BrowserSttOffer, sttRecovered: unknown): BrowserSttOffer {
  const raw = isPlainObject(sttRecovered) ? nonEmptyString(ownProp(sttRecovered, 'session_id')) : null;
  if (raw === null || state.sessionId === null || raw === state.sessionId) return WITHDRAWN;
  return state;
}

function reduceSessionOffer(state: BrowserSttOffer, sessionId: unknown): BrowserSttOffer {
  const next = nonEmptyString(sessionId);
  return next !== null && next !== state.sessionId ? WITHDRAWN : state;
}

function reduceOfferedEvent(state: BrowserSttOffer, type: string, event: object): BrowserSttOffer {
  if (type === 'stt_recovered') return reduceRecoveredOffer(state, ownProp(event, 'sttRecovered'));
  if (type === 'user_transcript' || type === 'disconnected') return WITHDRAWN;
  if (type === 'session') return reduceSessionOffer(state, ownProp(event, 'sessionId'));
  return state;
}

export function reduceBrowserSttOffer(state: BrowserSttOffer, event: VoiceClientEvent): BrowserSttOffer {
  if (!isPlainObject(event)) return state;
  const type = ownProp(event, 'type');
  if (typeof type !== 'string') return state;
  if (type === 'stt_error') return reduceSttErrorOffer(ownProp(event, 'sttError'));
  return state.offered ? reduceOfferedEvent(state, type, event) : state;
}

/** The slice of transformers.js this loader uses. */
type AsrPipeline = (audio: Float32Array, options?: JsonRecord) => Promise<{ text?: unknown } | Array<{ text?: unknown }>>;
type TransformersModule = {
  pipeline: (
    task: string,
    model: string,
    options: { device: string; dtype?: string; revision?: string },
  ) => Promise<AsrPipeline>;
};

export type BrowserSttEngine = {
  device: 'webgpu' | 'wasm';
  /** 16 kHz mono PCM in, the trimmed text out. */
  transcribe(pcm16k: Float32Array): Promise<string>;
};

export type BrowserSttLoaderState = 'idle' | 'loading' | 'ready' | 'failed';

export type BrowserSttLoaderOptions = {
  /** The CDN import; tests pass a mock (no download in a test). */
  importModule?: (url: string) => Promise<unknown>;
  /** The pin check's fetch; tests pass a fake (no network in a test). */
  fetch?: (url: string) => Promise<Pick<Response, 'ok' | 'status'>>;
  hasWebGpu?: () => boolean;
};

export type BrowserSttLoader = {
  readonly state: BrowserSttLoaderState;
  load(): Promise<BrowserSttEngine>;
};

const cdnImport = (url: string): Promise<unknown> => import(/* @vite-ignore */ url);
const browserHasWebGpu = () => typeof navigator !== 'undefined' && 'gpu' in navigator;
const defaultFetchPin = (url: string) => globalThis.fetch(url, { method: 'HEAD' });

function readPinStatus(pin: unknown): number {
  if (!pin || typeof pin !== 'object') return 0;
  const status: unknown = Reflect.get(pin, 'status');
  return typeof status === 'number' && Number.isFinite(status) ? status : 0;
}

async function verifyModelPin(fetchPin: (url: string) => Promise<Pick<Response, 'ok' | 'status'>>): Promise<void> {
  const pin = await fetchPin(browserSttPinUrl());
  if (!pin || typeof pin !== 'object' || pin.ok !== true) {
    throw new Error(`model pin ${BROWSER_STT_MODEL.revision.slice(0, 7)} is not available (HTTP ${readPinStatus(pin)})`);
  }
}

async function loadTransformersLibrary(importModule: (url: string) => Promise<unknown>): Promise<TransformersModule> {
  const rawLibrary = await importModule(BROWSER_STT_MODEL.libraryUrl);
  if (!rawLibrary || typeof rawLibrary !== 'object' || typeof Reflect.get(rawLibrary, 'pipeline') !== 'function') {
    throw new Error('browser STT library missing pipeline export');
  }
  // SAFETY: runtime verified rawLibrary is a non-null object with a pipeline function.
  return rawLibrary as TransformersModule;
}

function detectPreferredDevice(hasWebGpu: () => boolean): 'webgpu' | 'wasm' {
  try {
    return hasWebGpu() ? 'webgpu' : 'wasm';
  } catch {
    // REASON: Restricted or hostile navigator.gpu probes fall back to WASM instead of failing STT load.
    return 'wasm';
  }
}

async function openAsrPipeline(library: TransformersModule, device: 'webgpu' | 'wasm'): Promise<AsrPipeline> {
  const asr = await library.pipeline('automatic-speech-recognition', BROWSER_STT_MODEL.id, {
    device,
    dtype: BROWSER_STT_MODEL.dtype,
    revision: BROWSER_STT_MODEL.revision,
  });
  if (typeof asr !== 'function') {
    throw new Error(`browser STT ${device} pipeline did not return a function`);
  }
  return asr;
}

async function openAsrWithFallback(
  library: TransformersModule,
  hasWebGpu: () => boolean,
): Promise<{ device: 'webgpu' | 'wasm'; asr: AsrPipeline }> {
  const preferred = detectPreferredDevice(hasWebGpu);
  try {
    return { device: preferred, asr: await openAsrPipeline(library, preferred) };
  } catch (error) {
    if (preferred !== 'webgpu') throw error;
    return { device: 'wasm', asr: await openAsrPipeline(library, 'wasm') };
  }
}

function hasNonFiniteSample(pcm16k: Float32Array): boolean {
  for (let i = 0; i < pcm16k.length; i += 1) {
    if (!Number.isFinite(pcm16k[i])) return true;
  }
  return false;
}

function sanitizePcm16k(pcm16k: Float32Array): Float32Array {
  if (!hasNonFiniteSample(pcm16k)) return pcm16k;
  return Float32Array.from(pcm16k, (sample) => (Number.isFinite(sample) ? sample : 0));
}

function firstAsrEntry(out: unknown): unknown {
  if (!Array.isArray(out)) return out;
  return Object.hasOwn(out, 0) ? out[0] : undefined;
}

function extractTranscriptText(out: unknown): string {
  const first = firstAsrEntry(out);
  if (!isPlainObject(first)) return '';
  const text = ownProp(first, 'text');
  return typeof text === 'string' ? text.trim() : '';
}

function createBrowserSttEngine(device: 'webgpu' | 'wasm', asr: AsrPipeline): BrowserSttEngine {
  return {
    device,
    async transcribe(pcm16k) {
      if (!(pcm16k instanceof Float32Array) || pcm16k.length === 0) return '';
      return extractTranscriptText(await asr(sanitizePcm16k(pcm16k)));
    },
  };
}

function resolveImportModule(options: BrowserSttLoaderOptions): (url: string) => Promise<unknown> {
  return isPlainObject(options) && typeof ownProp(options, 'importModule') === 'function'
    ? (options.importModule ?? cdnImport)
    : cdnImport;
}

function resolveHasWebGpu(options: BrowserSttLoaderOptions): () => boolean {
  return isPlainObject(options) && typeof ownProp(options, 'hasWebGpu') === 'function'
    ? (options.hasWebGpu ?? browserHasWebGpu)
    : browserHasWebGpu;
}

function resolveFetchPin(options: BrowserSttLoaderOptions): (url: string) => Promise<Pick<Response, 'ok' | 'status'>> {
  return isPlainObject(options) && typeof ownProp(options, 'fetch') === 'function'
    ? (options.fetch ?? defaultFetchPin)
    : defaultFetchPin;
}

function resolveLoaderCallbacks(options: BrowserSttLoaderOptions) {
  return {
    importModule: resolveImportModule(options),
    hasWebGpu: resolveHasWebGpu(options),
    fetchPin: resolveFetchPin(options),
  };
}

export function createBrowserSttLoader(options: BrowserSttLoaderOptions = {}): BrowserSttLoader {
  const { importModule, hasWebGpu, fetchPin } = resolveLoaderCallbacks(options);
  let state: BrowserSttLoaderState = 'idle';
  let pending: Promise<BrowserSttEngine> | null = null;

  async function build(): Promise<BrowserSttEngine> {
    await verifyModelPin(fetchPin);
    const library = await loadTransformersLibrary(importModule);
    const { device, asr } = await openAsrWithFallback(library, hasWebGpu);
    return createBrowserSttEngine(device, asr);
  }

  return {
    get state() { return state; },
    load() {
      if (pending) return pending;
      state = 'loading';
      pending = build().then(
        (engine) => { state = 'ready'; return engine; },
        (error) => { state = 'failed'; pending = null; throw error; },
      );
      return pending;
    },
  };
}
