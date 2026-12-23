import type { PlaybackOutputStall } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '#textBoundary';
import type { JsonRecord } from './clientTypes';
import { clampUnit, float32ToPcm16 } from './echoResidual';

export const AUDIO_CONTEXT_RETIRE_BOUND_MS = 1_000;
export const DEAD_CAPTURE_ZERO_SECONDS = 8;

export type PlaybackLease = {
  turnId: string;
  playbackId: string;
};

export type PlaybackSegmentRead = {
  seq: number;
  turn_id: string;
  generation: number;
  chunks: number;
  bytes: number;
  first_audio_ms: number | null;
  end_ms: number | null;
  play_observed: boolean;
  stalled: PlaybackOutputStall['edge'] | null;
};

export type PlaybackHistoryRead = {
  live_generation: number | null;
  segments: PlaybackSegmentRead[];
};

export type MicrophoneAudioFrame = {
  chunksSent: number;
  samples: number;
  level: number;
  float32: Float32Array;
  pcm16: ArrayBuffer;
  capturedAtPerformanceMs: number;
  mode: 'PTT' | 'live';
};

export type MicrophoneCaptureFault =
  | { kind: 'track_ended' }
  | { kind: 'exact_zero'; zeroSeconds: number };

export type PlaybackHistoryEntry = {
  startAt: number;
  endAt: number;
  sampleRate: number;
  samples: Float32Array;
  turnId: string;
  playbackId: string;
  mediaStartSeconds?: number;
  chunkIndex?: number;
};

type RetiringContextEntry = { promise: Promise<void>; deadlineMs: number };
type RetiringWaitOutcome = 'settled' | 'timeout' | 'cancelled';

export function settledClose(close: () => unknown): Promise<void> {
  return Promise.resolve(close()).then(
    () => {},
    () => {
      // REASON: retiring AudioContext close rejections are non-fatal once close is initiated.
    },
  );
}

export function registerWaitCancel(set: Set<() => void>, cancel: () => void): () => void {
  set.add(cancel);
  return () => {
    set.delete(cancel);
  };
}

export function flushWaitCancels(set: Set<() => void>) {
  for (const cancel of Array.from(set)) cancel();
}

async function awaitRetiringEntry(
  entry: RetiringContextEntry,
  now: number,
  budgetEnd: number,
  activeAborts?: Set<() => void>,
): Promise<RetiringWaitOutcome> {
  const remainingMs = Math.ceil(Math.min(entry.deadlineMs, budgetEnd) - now);
  if (remainingMs <= 0) return 'timeout';
  let timer: ReturnType<typeof globalThis.setTimeout> | undefined;
  let onAbort: (() => void) | undefined;
  try {
    return await Promise.race<RetiringWaitOutcome>([
      entry.promise.then(
        () => 'settled',
        () => {
          // REASON: a rejecting close promise still settles the retiring slot without blocking future contexts.
          return 'settled';
        },
      ),
      new Promise<RetiringWaitOutcome>((resolve) => {
        onAbort = () => {
          if (timer !== undefined) {
            globalThis.clearTimeout(timer);
            timer = undefined;
          }
          resolve('cancelled');
        };
        activeAborts?.add(onAbort);
        timer = globalThis.setTimeout(() => resolve('timeout'), remainingMs);
      }),
    ]);
  } finally {
    if (onAbort) activeAborts?.delete(onAbort);
    if (timer !== undefined) globalThis.clearTimeout(timer);
  }
}

export class RetiringContextSlot {
  private readonly pending = new Set<RetiringContextEntry>();

  get hasPending(): boolean {
    return this.pending.size > 0;
  }

  add(closing: Promise<void>) {
    const entry: RetiringContextEntry = {
      promise: closing,
      deadlineMs: globalThis.performance.now() + AUDIO_CONTEXT_RETIRE_BOUND_MS,
    };
    this.pending.add(entry);
    const remove = () => {
      this.pending.delete(entry);
    };
    void closing.then(remove, remove);
  }

  private collectLiveSnapshot(now: number): RetiringContextEntry[] {
    const snapshot: RetiringContextEntry[] = [];
    for (const entry of this.pending) {
      if (entry.deadlineMs <= now) this.pending.delete(entry);
      else snapshot.push(entry);
    }
    return snapshot;
  }

  private applyBatchOutcomes(
    snapshot: RetiringContextEntry[],
    outcomes: RetiringWaitOutcome[],
    budgetEnd: number,
    after: number,
  ): { timedOut: boolean; budgetExhausted: boolean } {
    let timedOut = false;
    let budgetExhausted = after >= budgetEnd;
    for (let i = 0; i < snapshot.length; i += 1) {
      if (outcomes[i] !== 'timeout') continue;
      timedOut = true;
      const entry = snapshot[i]!;
      if (entry.deadlineMs <= budgetEnd || entry.deadlineMs <= after) {
        this.pending.delete(entry);
      } else {
        budgetExhausted = true;
      }
    }
    return { timedOut, budgetExhausted };
  }

  private async runWaitLoop(
    budgetEnd: number,
    isCancelled: () => boolean,
    activeAborts: Set<() => void>,
  ): Promise<boolean> {
    let settled = true;
    while (this.pending.size > 0 && !isCancelled()) {
      const now = globalThis.performance.now();
      const snapshot = this.collectLiveSnapshot(now);
      if (snapshot.length === 0) break;
      if (now >= budgetEnd) return false;
      const outcomes = await Promise.all(
        snapshot.map((entry) => awaitRetiringEntry(entry, now, budgetEnd, activeAborts)),
      );
      if (isCancelled()) break;
      const after = globalThis.performance.now();
      const batch = this.applyBatchOutcomes(snapshot, outcomes, budgetEnd, after);
      if (batch.timedOut) settled = false;
      if (batch.budgetExhausted) {
        if (this.pending.size > 0) {
          this.collectLiveSnapshot(after);
          settled = false;
        }
        break;
      }
    }
    return settled;
  }

  async wait(
    registerCancel?: (cancel: () => void) => () => void,
  ): Promise<{ settled: boolean; waitedMs: number; cancelled: boolean }> {
    const started = globalThis.performance.now();
    let cancelled = false;
    const activeAborts = new Set<() => void>();
    const unregister = registerCancel?.(() => {
      cancelled = true;
      flushWaitCancels(activeAborts);
    });
    try {
      const settled = await this.runWaitLoop(started + AUDIO_CONTEXT_RETIRE_BOUND_MS, () => cancelled, activeAborts);
      return { settled: !cancelled && settled, waitedMs: Math.round(globalThis.performance.now() - started), cancelled };
    } finally {
      unregister?.();
    }
  }
}

export function clampFiniteOption(value: number | undefined, min: number, max: number, fallback: number): number {
  if (typeof value !== 'number' || !Number.isFinite(value) || value < min) return fallback;
  return Math.min(value, max);
}

export function positiveIntOption(value: number | undefined, fallback: number, max = 1_000_000): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return fallback;
  return Math.min(max, Math.max(1, Math.floor(value)));
}

export function readValidOutputTimestamp(ctx: AudioContext): { contextTime: number; performanceTime: number } | null {
  const outputTimestamp = typeof ctx.getOutputTimestamp === 'function' ? ctx.getOutputTimestamp() : undefined;
  const contextTime = outputTimestamp?.contextTime;
  const performanceTime = outputTimestamp?.performanceTime;
  if (typeof contextTime !== 'number' || typeof performanceTime !== 'number') return null;
  if (!Number.isFinite(contextTime) || !Number.isFinite(performanceTime)) return null;
  return { contextTime, performanceTime };
}

function isValidPlaybackHistoryEntry(entry: PlaybackHistoryEntry): boolean {
  return Number.isFinite(entry.startAt)
    && Number.isFinite(entry.endAt)
    && entry.endAt > entry.startAt
    && Number.isFinite(entry.sampleRate)
    && entry.sampleRate > 0
    && entry.samples instanceof Float32Array;
}

function mixEntryIntoWindow(
  output: Float32Array,
  entry: PlaybackHistoryEntry,
  windowStart: number,
  captureAt: number,
  sampleRate: number,
) {
  const overlapStart = Math.max(windowStart, entry.startAt);
  const overlapEnd = Math.min(captureAt, entry.endAt);
  if (overlapStart >= overlapEnd) return;
  const firstOutput = Math.max(0, Math.floor((overlapStart - windowStart) * sampleRate));
  const lastOutput = Math.min(output.length, Math.ceil((overlapEnd - windowStart) * sampleRate));
  for (let outputIndex = firstOutput; outputIndex < lastOutput; outputIndex += 1) {
    const at = windowStart + outputIndex / sampleRate;
    const sourceIndex = Math.floor((at - entry.startAt) * entry.sampleRate);
    if (sourceIndex < 0 || sourceIndex >= entry.samples.length) continue;
    const sample = entry.samples[sourceIndex];
    if (Number.isFinite(sample)) output[outputIndex] += sample;
  }
}

export function mixPlaybackReferenceWindow(
  history: readonly PlaybackHistoryEntry[],
  windowStart: number,
  captureAt: number,
  sampleRate: number,
  historySamples: number,
): Float32Array {
  if (!Number.isSafeInteger(historySamples) || historySamples <= 0) return new Float32Array(0);
  const output = new Float32Array(historySamples);
  if (!Number.isFinite(windowStart) || !Number.isFinite(captureAt) || !Number.isFinite(sampleRate) || sampleRate <= 0 || windowStart >= captureAt) {
    return output;
  }
  for (const entry of history) {
    if (!isValidPlaybackHistoryEntry(entry)) continue;
    mixEntryIntoWindow(output, entry, windowStart, captureAt, sampleRate);
  }
  return output;
}

export function findReferenceOwner(
  history: readonly PlaybackHistoryEntry[],
  captureAt: number,
  active: boolean,
  echoTailSeconds: number,
): PlaybackHistoryEntry | undefined {
  if (!Number.isFinite(captureAt) || !Number.isFinite(echoTailSeconds) || echoTailSeconds < 0) return undefined;
  return history
    .filter((entry) => {
      if (!Number.isFinite(entry.startAt) || !Number.isFinite(entry.endAt) || entry.endAt < entry.startAt) return false;
      return active
        ? captureAt >= entry.startAt && captureAt < entry.endAt
        : captureAt >= entry.endAt && captureAt < entry.endAt + echoTailSeconds;
    })
    .sort((left, right) => (active ? right.startAt - left.startAt : right.endAt - left.endAt))[0];
}

export function computeReferencePlayoutStamp(
  history: readonly PlaybackHistoryEntry[],
  owner: PlaybackHistoryEntry | undefined,
  captureAt: number,
): { playedMs?: number; mediaChunks?: number } {
  if (!owner || !Number.isFinite(captureAt)) return {};
  const sounded = history
    .filter((entry) => entry.turnId === owner.turnId
      && Number.isFinite(entry.startAt)
      && Number.isFinite(entry.endAt)
      && entry.endAt >= entry.startAt
      && entry.startAt <= captureAt)
    .sort((left, right) => right.startAt - left.startAt)[0];
  if (!sounded) return {};
  const within = Math.min(Math.max(captureAt - sounded.startAt, 0), sounded.endAt - sounded.startAt);
  const mediaStart = typeof sounded.mediaStartSeconds === 'number'
    && Number.isFinite(sounded.mediaStartSeconds)
    && sounded.mediaStartSeconds >= 0
    ? sounded.mediaStartSeconds
    : 0;
  const chunkIndex = typeof sounded.chunkIndex === 'number'
    && Number.isSafeInteger(sounded.chunkIndex)
    && sounded.chunkIndex >= 0
    ? sounded.chunkIndex
    : 0;
  return {
    playedMs: (mediaStart + within) * 1000,
    mediaChunks: chunkIndex + 1,
  };
}

function isExactZeroChunk(samples: Float32Array): boolean {
  for (let i = 0; i < samples.length; i += 1) {
    if (samples[i] !== 0) return false;
  }
  return true;
}

function finiteRmsLevel(samples: Float32Array): number {
  if (samples.length === 0) return 0;
  let sum = 0;
  for (let i = 0; i < samples.length; i += 1) {
    const v = samples[i];
    if (Number.isFinite(v)) sum += v * v;
  }
  return clampUnit(Math.sqrt(sum / samples.length) * 14);
}

function normalizeCaptureSampleRate(value: number | undefined): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 && value <= 384_000 ? value : 24_000;
}

function normalizeCaptureChunkSamples(value: number | undefined): number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value > 0 && value <= 1_000_000 ? value : 2048;
}

function normalizeDeadCaptureZeroSamples(
  deadCaptureZeroSeconds: number | undefined,
  rawCapture: boolean,
  sampleRate: number,
): number {
  const zeroSeconds = deadCaptureZeroSeconds ?? (rawCapture ? DEAD_CAPTURE_ZERO_SECONDS : 0);
  if (typeof zeroSeconds !== 'number' || !Number.isFinite(zeroSeconds) || zeroSeconds <= 0) return 0;
  return Math.round(Math.min(zeroSeconds, 86_400) * sampleRate);
}

function parseWorkletAudioPayload(data: unknown): { samples: Float32Array; captureEndTime: number } | null {
  if (!isPlainObject(data)) return null;
  const samples = ownProp(data, 'samples');
  const captureEndTime = ownProp(data, 'captureEndTime');
  if (!(samples instanceof Float32Array) || samples.length === 0) return null;
  if (typeof captureEndTime !== 'number' || !Number.isFinite(captureEndTime)) return null;
  return { samples, captureEndTime };
}

function hasValidTrackChannelCount(admittedChannelCount: number | undefined, inputChannel: number): boolean {
  if (admittedChannelCount === undefined) return inputChannel === 1;
  return Number.isSafeInteger(admittedChannelCount) && admittedChannelCount >= inputChannel;
}

export class MicrophonePcmStreamer {
  private static readonly retiring = new RetiringContextSlot();
  private static retiredContexts = new WeakSet<AudioContext>();
  private audioContext?: AudioContext;
  private stream?: MediaStream;
  private worklet?: AudioWorkletNode;
  private source?: MediaStreamAudioSourceNode;
  private splitter?: ChannelSplitterNode;
  private analyser?: AnalyserNode;
  private listening = false;
  private startGeneration = 0;
  private readonly retireWaitCancels = new Set<() => void>();
  private stoppedTracks = new WeakSet<MediaStreamTrack>();
  private workletPortCleared = false;
  private workletDisconnected = false;
  private pendingSamples: number[] = [];
  private chunksSent = 0;
  private readonly sendChunkSamples: number;
  private readonly sampleRate: number;
  private readonly deviceId: string;
  private readonly inputChannel: number;
  private readonly rawCapture: boolean;
  private readonly deadCaptureZeroSamples: number;
  private detachTrack?: () => void;
  private onLevelCb?: (level: number) => void;
  private onAudioFrameCb?: (data: MicrophoneAudioFrame) => void;
  private onStatusCb?: (status: string) => void;
  private onCaptureFaultCb?: (fault: MicrophoneCaptureFault) => void;
  private onDiagnosticCb?: (event: string, data?: JsonRecord) => void;

  constructor(options: {
    sampleRate?: number;
    sendChunkSamples?: number;
    deviceId?: string;
    inputChannel?: number;
    rawCapture?: boolean;
    deadCaptureZeroSeconds?: number;
  } = {}) {
    this.sampleRate = normalizeCaptureSampleRate(options.sampleRate);
    this.sendChunkSamples = normalizeCaptureChunkSamples(options.sendChunkSamples);
    this.deviceId = typeof options.deviceId === 'string' ? options.deviceId.trim() : '';
    this.inputChannel = options.inputChannel ?? 1;
    this.rawCapture = options.rawCapture ?? false;
    this.deadCaptureZeroSamples = normalizeDeadCaptureZeroSamples(
      options.deadCaptureZeroSeconds,
      this.rawCapture,
      this.sampleRate,
    );
    if (!Number.isInteger(this.inputChannel) || this.inputChannel < 1 || this.inputChannel > 32) {
      throw new Error('microphone input channel must be an integer from 1 through 32');
    }
  }

  private captureWorkletSource(): string {
    return `
        class AudioProcessor extends AudioWorkletProcessor {
          process(inputs) {
            const input = inputs[0];
            const samples = input[0];
            if (samples) {
              this.port.postMessage({
                samples,
                captureEndTime: (currentFrame + samples.length) / sampleRate,
              });
            }
            return true;
          }
        }
        registerProcessor('vulpine-audio-processor', AudioProcessor);
      `;
  }

  private async waitForRetiringCapture(generation: number): Promise<boolean> {
    if (!MicrophonePcmStreamer.retiring.hasPending) return true;
    const wait = await MicrophonePcmStreamer.retiring.wait((cancel) => registerWaitCancel(this.retireWaitCancels, cancel));
    if (wait.cancelled || generation !== this.startGeneration) return false;
    if (!wait.settled) {
      this.onDiagnosticCb?.('capture_retire_slow', {
        waited_ms: wait.waitedMs,
        bound_ms: AUDIO_CONTEXT_RETIRE_BOUND_MS,
      });
    }
    return generation === this.startGeneration;
  }

  private isAdmittedTrack(audioTrack: MediaStreamTrack | undefined): { ok: true; channelCount: number } | { ok: false } {
    if (!audioTrack) return { ok: false };
    const settings = audioTrack.getSettings();
    const admittedChannelCount = settings?.channelCount;
    if (!hasValidTrackChannelCount(admittedChannelCount, this.inputChannel)) return { ok: false };
    if (this.deviceId !== '' && settings?.deviceId !== this.deviceId) return { ok: false };
    return { ok: true, channelCount: admittedChannelCount ?? 1 };
  }

  private async acquireValidatedStream(generation: number): Promise<{ stream: MediaStream; audioTrack: MediaStreamTrack; channelCount: number } | null> {
    const stream = await navigator.mediaDevices.getUserMedia({
      audio: {
        sampleRate: this.sampleRate,
        echoCancellation: !this.rawCapture,
        noiseSuppression: !this.rawCapture,
        autoGainControl: !this.rawCapture,
        ...(this.deviceId ? { deviceId: { exact: this.deviceId } } : {}),
      },
    });
    if (generation !== this.startGeneration) {
      stream.getTracks().forEach((track) => track.stop());
      return null;
    }
    const audioTracks = stream.getAudioTracks();
    const audioTrack = audioTracks.length === 1 ? audioTracks[0] : undefined;
    const admitted = this.isAdmittedTrack(audioTrack);
    if (!admitted.ok || !audioTrack) {
      stream.getTracks().forEach((track) => track.stop());
      throw new Error(`microphone did not prove physical input channel ${this.inputChannel}`);
    }
    this.rejectEndedCaptureTrack(stream, audioTrack);
    return { stream, audioTrack, channelCount: admitted.channelCount };
  }

  private async loadWorkletModule(audioContext: AudioContext) {
    const workletUrl = URL.createObjectURL(new Blob([this.captureWorkletSource()], { type: 'application/javascript' }));
    try {
      await audioContext.audioWorklet.addModule(workletUrl);
    } finally {
      URL.revokeObjectURL(workletUrl);
    }
  }

  private async setupCaptureAudioContext(
    generation: number,
    stream: MediaStream,
    audioTrack: MediaStreamTrack,
    channelCount: number,
  ): Promise<boolean> {
    const audioContext = new AudioContext({ sampleRate: this.sampleRate });
    try {
      if (audioContext.state === 'suspended') await audioContext.resume();
      if (this.abortSupersededStart(generation, stream, audioContext)) return false;
      MicrophonePcmStreamer.assertLiveTrack(audioTrack);
      const analyser = audioContext.createAnalyser();
      analyser.channelCount = 1;
      analyser.channelCountMode = 'explicit';
      analyser.channelInterpretation = 'discrete';
      analyser.fftSize = 256;
      analyser.smoothingTimeConstant = 0.8;
      await this.loadWorkletModule(audioContext);
      if (this.abortSupersededStart(generation, stream, audioContext)) return false;
      MicrophonePcmStreamer.assertLiveTrack(audioTrack);
      const { source, splitter, worklet } = this.connectCaptureGraph(audioContext, stream, analyser, channelCount);
      this.stream = stream;
      this.audioContext = audioContext;
      this.analyser = analyser;
      this.source = source;
      this.splitter = splitter;
      this.worklet = worklet;
      this.stoppedTracks = new WeakSet();
      this.workletPortCleared = false;
      this.workletDisconnected = false;
      return true;
    } catch (error) {
      stream.getTracks().forEach((track) => track.stop());
      MicrophonePcmStreamer.retire(audioContext);
      throw error;
    }
  }

  private attachCaptureHandlers(
    generation: number,
    worklet: AudioWorkletNode,
    audioTrack: MediaStreamTrack,
    manualMode: boolean,
  ) {
    const state = { faulted: false, zeroRun: 0 };
    const raiseFault = (fault: MicrophoneCaptureFault) => {
      if (state.faulted || !this.isActiveWorklet(generation, worklet)) return;
      state.faulted = true;
      this.onStatusCb?.(`microphone capture fault: ${fault.kind}`);
      if (!this.isActiveWorklet(generation, worklet)) return;
      this.onCaptureFaultCb?.(fault);
    };
    const onTrackEnded = () => raiseFault({ kind: 'track_ended' });
    if (typeof audioTrack.addEventListener === 'function') {
      audioTrack.addEventListener('ended', onTrackEnded);
      this.detachTrack = () => audioTrack.removeEventListener?.('ended', onTrackEnded);
    }
    worklet.port.onmessage = (event) => {
      this.handleWorkletMessage(generation, worklet, event.data, manualMode, state, raiseFault);
    };
  }

  private trackDeadZeroRun(
    samples: Float32Array,
    state: { faulted: boolean; zeroRun: number },
    raiseFault: (fault: MicrophoneCaptureFault) => void,
  ) {
    if (this.deadCaptureZeroSamples <= 0 || state.faulted) return;
    state.zeroRun = isExactZeroChunk(samples) ? state.zeroRun + samples.length : 0;
    if (state.zeroRun >= this.deadCaptureZeroSamples) {
      raiseFault({ kind: 'exact_zero', zeroSeconds: Math.round(state.zeroRun / this.sampleRate * 100) / 100 });
    }
  }

  private handleWorkletMessage(
    generation: number,
    worklet: AudioWorkletNode,
    data: unknown,
    manualMode: boolean,
    state: { faulted: boolean; zeroRun: number },
    raiseFault: (fault: MicrophoneCaptureFault) => void,
  ) {
    if (!this.isActiveWorklet(generation, worklet)) return;
    const payload = parseWorkletAudioPayload(data);
    if (!payload) return;
    this.trackDeadZeroRun(payload.samples, state, raiseFault);
    if (!this.isActiveWorklet(generation, worklet)) return;
    this.onLevelCb?.(finiteRmsLevel(payload.samples));
    if (!this.isActiveWorklet(generation, worklet)) return;
    this.pushPendingSamples(payload.samples);
    this.drainPendingChunks(generation, worklet, payload.captureEndTime, manualMode);
  }

  async start(manualMode = false): Promise<boolean> {
    if (this.listening) return true;
    const generation = ++this.startGeneration;
    if (MicrophonePcmStreamer.retiring.hasPending && !await this.waitForRetiringCapture(generation)) return false;
    const acquired = await this.acquireValidatedStream(generation);
    if (!acquired) return false;
    const mounted = await this.setupCaptureAudioContext(generation, acquired.stream, acquired.audioTrack, acquired.channelCount);
    if (!mounted || !this.worklet) return false;
    this.listening = true;
    const worklet = this.worklet;
    this.attachCaptureHandlers(generation, worklet, acquired.audioTrack, manualMode);
    this.onStatusCb?.(`${manualMode ? 'PTT' : 'live'} mic streaming to Rust Voice Gateway`);
    return this.isActiveWorklet(generation, worklet);
  }

  private abortSupersededStart(generation: number, stream: MediaStream, audioContext: AudioContext): boolean {
    if (generation === this.startGeneration) return false;
    stream.getTracks().forEach((track) => track.stop());
    MicrophonePcmStreamer.retire(audioContext);
    return true;
  }

  private connectCaptureGraph(
    audioContext: AudioContext,
    stream: MediaStream,
    analyser: AnalyserNode,
    channelCount: number,
  ) {
    const source = audioContext.createMediaStreamSource(stream);
    source.channelInterpretation = 'discrete';
    const splitter = audioContext.createChannelSplitter(channelCount);
    const worklet = new AudioWorkletNode(audioContext, 'vulpine-audio-processor', {
      channelCount: 1,
      channelCountMode: 'explicit',
      channelInterpretation: 'discrete',
    });
    source.connect(splitter);
    splitter.connect(analyser, this.inputChannel - 1, 0);
    analyser.connect(worklet);
    const silent = audioContext.createGain();
    silent.gain.value = 0.00001;
    worklet.connect(silent);
    silent.connect(audioContext.destination);
    return { source, splitter, worklet };
  }

  private rejectEndedCaptureTrack(stream: MediaStream, audioTrack: MediaStreamTrack) {
    if (audioTrack.readyState !== 'ended') return;
    stream.getTracks().forEach((track) => track.stop());
    throw new Error('microphone audio track ended before capture started');
  }

  private static assertLiveTrack(audioTrack: MediaStreamTrack) {
    if (audioTrack.readyState === 'ended') {
      throw new Error('microphone audio track ended before capture started');
    }
  }

  private isActiveWorklet(generation: number, worklet: AudioWorkletNode): boolean {
    return this.listening && generation === this.startGeneration && this.worklet === worklet;
  }

  private pushPendingSamples(samples: Float32Array) {
    const maxPending = Math.max(this.sendChunkSamples * 8, 16_384);
    for (let i = 0; i < samples.length; i += 1) {
      const v = samples[i];
      this.pendingSamples.push(Number.isFinite(v) ? v : 0);
    }
    if (this.pendingSamples.length > maxPending) {
      this.pendingSamples.splice(0, this.pendingSamples.length - maxPending);
    }
  }

  private drainPendingChunks(
    generation: number,
    worklet: AudioWorkletNode,
    captureEndTime: number,
    manualMode: boolean,
  ) {
    while (
      this.pendingSamples.length >= this.sendChunkSamples
      && this.isActiveWorklet(generation, worklet)
      && this.audioContext
    ) {
      const out = new Float32Array(this.pendingSamples.splice(0, this.sendChunkSamples));
      const frameCaptureEndTime = captureEndTime - this.pendingSamples.length / this.sampleRate;
      const nowMs = performance.now();
      const rawCapturedAt = nowMs - (this.audioContext.currentTime - frameCaptureEndTime) * 1000;
      const capturedAtPerformanceMs = Number.isFinite(rawCapturedAt) ? rawCapturedAt : nowMs;
      const frameLevel = finiteRmsLevel(out);
      this.chunksSent += 1;
      this.onAudioFrameCb?.({
        chunksSent: this.chunksSent,
        samples: out.length,
        level: frameLevel,
        float32: out,
        pcm16: float32ToPcm16(out),
        capturedAtPerformanceMs,
        mode: manualMode ? 'PTT' : 'live',
      });
    }
  }

  stop() {
    this.startGeneration += 1;
    this.listening = false;
    flushWaitCancels(this.retireWaitCancels);
    this.pendingSamples = [];
    const detachTrack = this.detachTrack;
    this.detachTrack = undefined;
    try {
      detachTrack?.();
    } catch {
      // REASON: a track that cannot unhook is already guarded by the generation check.
    }
    const worklet = this.worklet;
    const analyser = this.analyser;
    const splitter = this.splitter;
    const source = this.source;
    const stream = this.stream;
    const audioContext = this.audioContext;
    const errors: unknown[] = [];

    if (stream) this.teardownStream(stream, errors);
    if (worklet) this.teardownWorklet(worklet, errors);
    this.teardownNode(analyser, () => { if (this.analyser === analyser) this.analyser = undefined; }, errors);
    this.teardownNode(splitter, () => { if (this.splitter === splitter) this.splitter = undefined; }, errors);
    this.teardownNode(source, () => { if (this.source === source) this.source = undefined; }, errors);
    if (audioContext) this.teardownAudioContext(audioContext, errors);

    if (errors.length > 0) throw errors[0];
  }

  private teardownStream(stream: MediaStream, errors: unknown[]) {
    let streamSettled = true;
    try {
      for (const track of stream.getTracks()) {
        if (this.stoppedTracks.has(track)) continue;
        try {
          track.stop();
          this.stoppedTracks.add(track);
        } catch (error) {
          streamSettled = false;
          errors.push(error);
        }
      }
    } catch (error) {
      streamSettled = false;
      errors.push(error);
    }
    if (streamSettled && this.stream === stream) {
      this.stream = undefined;
      this.stoppedTracks = new WeakSet();
    }
  }

  private teardownWorklet(worklet: AudioWorkletNode, errors: unknown[]) {
    if (!this.workletPortCleared) {
      try {
        worklet.port.onmessage = null;
        this.workletPortCleared = true;
      } catch (error) {
        errors.push(error);
      }
    }
    if (!this.workletDisconnected) {
      try {
        worklet.disconnect();
        this.workletDisconnected = true;
      } catch (error) {
        errors.push(error);
      }
    }
    if (this.workletPortCleared && this.workletDisconnected && this.worklet === worklet) {
      this.worklet = undefined;
      this.workletPortCleared = false;
      this.workletDisconnected = false;
    }
  }

  private teardownNode(node: AudioNode | undefined, clear: () => void, errors: unknown[]) {
    if (!node) return;
    try {
      node.disconnect();
      clear();
    } catch (error) {
      errors.push(error);
    }
  }

  private teardownAudioContext(audioContext: AudioContext, errors: unknown[]) {
    try {
      MicrophonePcmStreamer.retire(audioContext, true);
      if (this.audioContext === audioContext) this.audioContext = undefined;
    } catch (error) {
      errors.push(error);
    }
  }

  getInputVolume(): number {
    if (!this.analyser || !this.listening) return 0;
    const binCount = this.analyser.frequencyBinCount;
    if (!Number.isSafeInteger(binCount) || binCount <= 0) return 0;
    const data = new Uint8Array(binCount);
    this.analyser.getByteFrequencyData(data);
    let sum = 0;
    for (let i = 0; i < data.length; i += 1) sum += data[i];
    const volume = clampUnit(sum / data.length / 255);
    return volume < 0.01 ? 0 : volume;
  }

  onLevel(cb: (level: number) => void) {
    this.onLevelCb = cb;
  }

  onAudioFrame(cb: (data: MicrophoneAudioFrame) => void) {
    this.onAudioFrameCb = cb;
  }

  onStatus(cb: (status: string) => void) {
    this.onStatusCb = cb;
  }

  onCaptureFault(cb: (fault: MicrophoneCaptureFault) => void) {
    this.onCaptureFaultCb = cb;
  }

  onDiagnostic(cb: (event: string, data?: JsonRecord) => void) {
    this.onDiagnosticCb = cb;
  }

  private static retire(audioContext: AudioContext, rethrow = false) {
    if (MicrophonePcmStreamer.retiredContexts.has(audioContext)) return;
    let closing: Promise<void>;
    try {
      if (String(audioContext.state) === 'closed') return;
      closing = settledClose(() => audioContext.close());
    } catch (error) {
      if (rethrow) throw error;
      return;
    }
    MicrophonePcmStreamer.retiredContexts.add(audioContext);
    MicrophonePcmStreamer.retiring.add(closing);
  }
}
