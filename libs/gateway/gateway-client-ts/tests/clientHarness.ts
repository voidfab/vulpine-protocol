import { PROTOCOL_VERSION, type ClientOwnerReceipt } from '@voidfab/vulpine-protocol';
import {
  VoiceGatewayClient,
  type VoiceClientEvent,
  type VoiceGatewayClientOptions,
} from '../src/index';

export const HARNESS_OWNER: ClientOwnerReceipt = {
  owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101',
  resume_token: '01'.repeat(32),
  lease_generation: 1,
};

export const HARNESS_SESSION_STARTED = {
  type: 'session_started',
  session_id: 'sess-harness-1',
  continuity_id: 'cont-harness-1',
  model: null,
  interaction_mode: {
    requested: null,
    effective: 'radio',
    live: 'radio',
    schema_version: 1,
    policy_digest: 'ab'.repeat(32),
    source: 'builtin_default',
    apply_class: 'session_rebind',
    generation: 1,
  },
};

export const flushHarnessTick = () => new Promise<void>((resolve) => setImmediate(resolve));

export type HarnessJsonValue =
  | string
  | number
  | boolean
  | null
  | undefined
  | readonly HarnessJsonValue[]
  | { [key: string]: HarnessJsonValue };
export type HarnessJsonRecord = Record<string, HarnessJsonValue>;

export type HarnessGlobalsOptions = {
  initialReadyState?: number;
  setTimeout?: (fn: () => void, ms?: number) => unknown;
  clearTimeout?: (id?: unknown) => void;
  onWindowAddEventListener?: (name: string, fn: () => void) => void;
  onWindowRemoveEventListener?: (name: string, fn: () => void) => void;
  onDocumentAddEventListener?: (name: string, fn: () => void) => void;
  onDocumentRemoveEventListener?: (name: string, fn: () => void) => void;
  getVisibilityState?: () => 'visible' | 'hidden';
};

export const HARNESS_SOCKET_STATES = {
  CONNECTING: 0,
  OPEN: 1,
  CLOSING: 2,
  CLOSED: 3,
} as const;

class HarnessSocketImpl {
  static readonly CONNECTING = HARNESS_SOCKET_STATES.CONNECTING;
  static readonly OPEN = HARNESS_SOCKET_STATES.OPEN;
  static readonly CLOSING = HARNESS_SOCKET_STATES.CLOSING;
  static readonly CLOSED = HARNESS_SOCKET_STATES.CLOSED;
  readyState: number;
  binaryType = '';
  sentRaw: string[] = [];
  sentFrames: Array<string | ArrayBuffer> = [];
  closes: Array<[number | undefined, string | undefined]> = [];
  onSend?: (raw: string) => void;
  onopen?: (() => void) | null;
  onmessage?: ((event: MessageEvent) => void) | null;
  onerror?: ((event?: Event) => void) | null;
  onclose?: ((event?: CloseEvent) => void) | null;

  constructor(readonly url: string) {
    this.readyState = defaultInitialReadyState;
    activeSockets.push(this);
  }

  get sent(): HarnessJsonRecord[] {
    return this.sentRaw.map((raw) => JSON.parse(raw));
  }

  get closed(): boolean {
    return this.closes.length > 0;
  }

  get lastClose(): { code?: number; reason?: string } | null {
    const last = this.closes.at(-1);
    return last ? { code: last[0], reason: last[1] } : null;
  }

  open() {
    this.readyState = HarnessSocketImpl.OPEN;
    this.onopen?.();
  }

  send(value: string | ArrayBuffer) {
    if (typeof value === 'string') {
      this.onSend?.(value);
      this.sentRaw.push(value);
    }
    this.sentFrames.push(value);
  }

  close(code?: number, reason?: string) {
    this.readyState = HarnessSocketImpl.CLOSED;
    this.closes.push([code, reason]);
  }

  closeWith(code: number, reason = '', wasClean = true) {
    this.readyState = HarnessSocketImpl.CLOSED;
    this.onclose?.(new CloseEvent('close', { code, reason, wasClean }));
  }

  drop() {
    this.readyState = HarnessSocketImpl.CLOSED;
    this.onerror?.();
    this.onclose?.(new CloseEvent('close', { code: 1006, reason: '', wasClean: false }));
  }

  refuse() {
    this.drop();
  }

  hangUp() {
    this.readyState = HarnessSocketImpl.CLOSED;
    this.onclose?.(new CloseEvent('close', { code: 1000, reason: '', wasClean: true }));
  }

  receive(payload: unknown) {
    this.onmessage?.(new MessageEvent('message', { data: JSON.stringify(payload) }));
  }

  receiveRaw(data: unknown) {
    this.onmessage?.(new MessageEvent('message', { data }));
  }

  receiveBinary(bytes: Uint8Array) {
    this.onmessage?.(new MessageEvent('message', { data: bytes.buffer }));
  }

  sentJson(): unknown[] {
    return this.sentRaw.map((raw) => JSON.parse(raw));
  }

  probes(): number {
    return this.sent.filter((frame) => frame.type === 'get_state').length;
  }
}

export type HarnessSocket = HarnessSocketImpl;

export function harnessSocketBase(): typeof HarnessSocketImpl {
  return HarnessSocketImpl;
}

let defaultInitialReadyState: number = HARNESS_SOCKET_STATES.OPEN;
let activeSockets: HarnessSocketImpl[] = [];
let activeClients: VoiceGatewayClient[] = [];
let activeWindowTimers = new Map<number, () => void>();
let nextWindowTimerId = 1;
let savedDescriptors: Record<string, PropertyDescriptor | undefined> = {};

export function harnessSockets(): readonly HarnessSocket[] {
  return activeSockets;
}

export function clearHarnessSockets(): void {
  activeSockets.length = 0;
}

export function registerHarnessClient<T extends VoiceGatewayClient>(client: T): T {
  activeClients.push(client);
  return client;
}

export function harnessWindowTimers(): ReadonlyMap<number, () => void> {
  return activeWindowTimers;
}

function restoreDescriptor(key: string, descriptor: PropertyDescriptor | undefined): void {
  if (descriptor) Object.defineProperty(globalThis, key, descriptor);
  else Reflect.deleteProperty(globalThis, key);
}

export function installHarnessGlobals(options: HarnessGlobalsOptions = {}): void {
  savedDescriptors = Object.fromEntries(
    ['window', 'document', 'WebSocket'].map((k) => [k, Object.getOwnPropertyDescriptor(globalThis, k)]),
  );
  defaultInitialReadyState = options.initialReadyState ?? HARNESS_SOCKET_STATES.OPEN;
  activeSockets = [];
  activeClients = [];
  activeWindowTimers = new Map();
  nextWindowTimerId = 1;
  Object.defineProperty(globalThis, 'window', {
    configurable: true,
    value: {
      addEventListener(name: string, fn: () => void) {
        options.onWindowAddEventListener?.(name, fn);
      },
      removeEventListener(name: string, fn: () => void) {
        options.onWindowRemoveEventListener?.(name, fn);
      },
      setTimeout(fn: () => void, ms?: number) {
        if (options.setTimeout) return options.setTimeout(fn, ms);
        const id = nextWindowTimerId;
        nextWindowTimerId += 1;
        activeWindowTimers.set(id, fn);
        return id;
      },
      clearTimeout(id?: unknown) {
        if (options.clearTimeout) {
          options.clearTimeout(id);
          return;
        }
        if (typeof id === 'number') activeWindowTimers.delete(id);
      },
    },
  });
  Object.defineProperty(globalThis, 'document', {
    configurable: true,
    value: {
      get visibilityState() {
        return options.getVisibilityState ? options.getVisibilityState() : 'visible';
      },
      addEventListener(name: string, fn: () => void) {
        options.onDocumentAddEventListener?.(name, fn);
      },
      removeEventListener(name: string, fn: () => void) {
        options.onDocumentRemoveEventListener?.(name, fn);
      },
    },
  });
  Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: HarnessSocketImpl });
}

export function restoreHarnessGlobals(): void {
  for (const client of activeClients) client.dispose();
  activeClients = [];
  activeSockets = [];
  activeWindowTimers.clear();
  defaultInitialReadyState = HARNESS_SOCKET_STATES.OPEN;
  for (const k of ['window', 'document', 'WebSocket']) {
    restoreDescriptor(k, savedDescriptors[k]);
  }
}

export function createOpenedClient(options: {
  clientId?: string;
  clientOptions?: Partial<VoiceGatewayClientOptions>;
} = {}) {
  const events: VoiceClientEvent[] = [];
  const client = new VoiceGatewayClient({
    url: 'ws://127.0.0.1:28780',
    clientId: options.clientId ?? 'harness-client',
    agent: 'operator',
    ownerStore: { load: () => null, save: () => {} },
    helloTimeoutMs: 0,
    livenessProbeIdleMs: 0,
    ...options.clientOptions,
  });
  activeClients.push(client);
  client.onEvent((event) => {
    events.push(event);
  });
  client.connect();
  const socket = activeSockets.at(-1)!;
  socket.onopen?.();
  return { client, socket, events };
}

export async function completeHarnessHandshake(
  socket: HarnessSocket,
  options: {
    serverHello?: { type: string; protocol_version: number; binary_audio: boolean; features?: string[] };
    features?: string[];
    binaryAudio?: boolean;
    owner?: ClientOwnerReceipt;
    bindSession?: boolean;
    sessionStarted?: typeof HARNESS_SESSION_STARTED;
  } = {},
): Promise<void> {
  const helloFrame = options.serverHello ?? {
    type: 'hello',
    protocol_version: PROTOCOL_VERSION,
    binary_audio: true,
    ...(options.features ? { features: options.features } : {}),
  };
  socket.receive(helloFrame);
  await flushHarnessTick();
  socket.receive({
    type: 'capabilities_accepted',
    input_sample_rate_hz: 24_000,
    input_channels: 1,
    binary_audio: options.binaryAudio ?? true,
    owner: options.owner ?? HARNESS_OWNER,
  });
  await flushHarnessTick();
  if (options.bindSession || options.sessionStarted) {
    socket.receive(options.sessionStarted ?? HARNESS_SESSION_STARTED);
    await flushHarnessTick();
  }
}

export async function createBoundClient(options: {
  clientId?: string;
  clientOptions?: Partial<VoiceGatewayClientOptions>;
  serverHello?: { type: string; protocol_version: number; binary_audio: boolean; features?: string[] };
  features?: string[];
  binaryAudio?: boolean;
  owner?: ClientOwnerReceipt;
  bindSession?: boolean;
  sessionStarted?: typeof HARNESS_SESSION_STARTED;
} = {}) {
  const { client, socket, events } = createOpenedClient({
    clientId: options.clientId,
    clientOptions: options.clientOptions,
  });
  await completeHarnessHandshake(socket, options);
  socket.sentRaw.length = 0;
  socket.sentFrames.length = 0;
  events.length = 0;
  return { client, socket, events };
}

export function encodePcm16Base64(samples: number | readonly number[] | Float32Array): string {
  const count = typeof samples === 'number' ? samples : samples.length;
  const bytes = new Uint8Array(count * 2);
  if (typeof samples !== 'number') {
    const view = new DataView(bytes.buffer);
    for (let i = 0; i < count; i += 1) {
      const clamped = Math.max(-32768, Math.min(32767, Math.round(samples[i] * 32768)));
      view.setInt16(i * 2, clamped, true);
    }
  }
  let binary = '';
  for (let i = 0; i < bytes.length; i += 1) binary += String.fromCharCode(bytes[i]);
  return btoa(binary);
}

export function createFakeAudioBuffer(init: {
  duration: number;
  sampleRate: number;
  length?: number;
  getChannelData: (channel: number) => Float32Array;
}): AudioBuffer {
  const length = init.length ?? Math.max(1, Math.round(init.duration * init.sampleRate));
  return {
    duration: init.duration,
    length,
    numberOfChannels: 1,
    sampleRate: init.sampleRate,
    getChannelData: init.getChannelData,
    copyFromChannel: () => {},
    copyToChannel: () => {},
  };
}

export type FakeCaptureTrack = {
  readyState?: string;
  stop: () => void;
  getSettings?: () => MediaTrackSettings;
  addEventListener?: () => void;
  removeEventListener?: () => void;
};

export function createFakeMediaStream(tracks: FakeCaptureTrack[]): MediaStream {
  const stream = {
    getAudioTracks: () => tracks,
    getTracks: () => tracks,
  };
  // SAFETY: test MediaStream stub provides the track accessors exercised by MicrophonePcmStreamer.
  return stream as MediaStream;
}

export type FakePlaybackSource = {
  buffer: AudioBuffer | null;
  started: boolean;
  onended: (() => void) | null;
  connect: () => void;
  start: (at?: number) => void;
  stop: () => void;
  disconnect: () => void;
};

export type FakePlaybackContextOptions = {
  sampleRate?: number;
  currentTime?: number;
  state?: 'running' | 'suspended' | 'closed';
  hasOutputTimestamp?: boolean;
  outputTimestamp?: () => { contextTime: number; performanceTime: number };
  decodeAudioData?: (data: ArrayBuffer) => Promise<AudioBuffer>;
  resume?: (ctx: FakePlaybackAudioContext) => Promise<void>;
  suspend?: (ctx: FakePlaybackAudioContext) => Promise<void>;
  close?: (ctx: FakePlaybackAudioContext) => Promise<void>;
  onStart?: (at: number, source: FakePlaybackSource) => void;
};

export type FakePlaybackAudioContext = {
  state: 'running' | 'suspended' | 'closed';
  currentTime: number;
  sampleRate: number;
  destination: object;
  readonly sources: FakePlaybackSource[];
  getOutputTimestamp?: () => { contextTime: number; performanceTime: number };
  createGain(): { gain: { value: number }; connect: () => void };
  createAnalyser(): {
    fftSize: number;
    smoothingTimeConstant: number;
    frequencyBinCount: number;
    connect: () => void;
    getByteFrequencyData: () => void;
    getByteTimeDomainData: () => void;
    getFloatTimeDomainData: () => void;
    getFloatFrequencyData: () => void;
  };
  createBuffer(channels: number, length: number, sampleRate: number): AudioBuffer;
  createBufferSource(): FakePlaybackSource;
  decodeAudioData(data: ArrayBuffer): Promise<AudioBuffer>;
  resume(): Promise<void>;
  suspend(): Promise<void>;
  close(): Promise<void>;
};

class FakePlaybackAudioContextImpl implements FakePlaybackAudioContext {
  state: 'running' | 'suspended' | 'closed';
  currentTime: number;
  sampleRate: number;
  destination = {};
  readonly sources: FakePlaybackSource[] = [];
  getOutputTimestamp?: () => { contextTime: number; performanceTime: number };
  private readonly opts: FakePlaybackContextOptions;
  private readonly allSources: FakePlaybackSource[];
  private readonly starts: number[];

  constructor(
    opts: FakePlaybackContextOptions,
    allSources: FakePlaybackSource[],
    starts: number[],
    contexts: FakePlaybackAudioContext[],
  ) {
    this.opts = opts;
    this.allSources = allSources;
    this.starts = starts;
    this.state = opts.state ?? 'running';
    this.currentTime = opts.currentTime ?? 0;
    this.sampleRate = opts.sampleRate ?? 24_000;
    if (opts.hasOutputTimestamp !== false) {
      this.getOutputTimestamp = opts.outputTimestamp
        ?? (() => ({ contextTime: this.currentTime, performanceTime: this.currentTime * 1000 }));
    }
    contexts.push(this);
  }

  createGain() {
    return { gain: { value: 0 }, connect: () => {} };
  }

  createAnalyser() {
    return {
      fftSize: 0,
      smoothingTimeConstant: 0,
      frequencyBinCount: 1,
      connect: () => {},
      getByteFrequencyData: () => {},
      getByteTimeDomainData: () => {},
      getFloatTimeDomainData: () => {},
      getFloatFrequencyData: () => {},
    };
  }

  createBuffer(_channels: number, length: number, sampleRate: number) {
    const data = new Float32Array(length);
    return createFakeAudioBuffer({
      duration: length / sampleRate,
      length,
      sampleRate,
      getChannelData: () => data,
    });
  }

  createBufferSource(): FakePlaybackSource {
    const source: FakePlaybackSource = {
      buffer: null,
      started: false,
      onended: null,
      connect: () => {},
      start: (at = 0) => {
        source.started = true;
        this.starts.push(at);
        this.opts.onStart?.(at, source);
      },
      stop() {
        this.onended?.();
      },
      disconnect: () => {},
    };
    this.sources.push(source);
    this.allSources.push(source);
    return source;
  }

  decodeAudioData(data: ArrayBuffer) {
    if (this.opts.decodeAudioData) return this.opts.decodeAudioData(data);
    return Promise.resolve(this.createBuffer(1, 1, this.sampleRate));
  }

  async resume() {
    if (this.opts.resume) return this.opts.resume(this);
    if (this.state !== 'closed') this.state = 'running';
  }

  async suspend() {
    if (this.opts.suspend) return this.opts.suspend(this);
    if (this.state === 'running') this.state = 'suspended';
  }

  async close() {
    if (this.opts.close) return this.opts.close(this);
    this.state = 'closed';
  }
}

export function installFakePlaybackAudioContext(options: FakePlaybackContextOptions = {}) {
  const origAudioContext = Object.getOwnPropertyDescriptor(globalThis, 'AudioContext');
  const sources: FakePlaybackSource[] = [];
  const starts: number[] = [];
  const contexts: FakePlaybackAudioContext[] = [];
  let restored = false;

  class BoundPlaybackAudioContext extends FakePlaybackAudioContextImpl {
    constructor() {
      super(options, sources, starts, contexts);
    }
  }

  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: BoundPlaybackAudioContext });
  return {
    get ctx(): FakePlaybackAudioContext {
      if (!contexts[0]) throw new Error('AudioContext not created yet');
      return contexts[0];
    },
    get latest(): FakePlaybackAudioContext | undefined {
      return contexts.at(-1);
    },
    contexts,
    sources,
    starts,
    restore() {
      if (restored) return;
      restored = true;
      restoreDescriptor('AudioContext', origAudioContext);
    },
  };
}

export type FakeCaptureCloseMode = 'instant' | 'slow' | 'never';

export type FakeCaptureContextOptions = {
  closeMode?: FakeCaptureCloseMode;
  slowCloseMs?: number;
  tracks?: FakeCaptureTrack[];
  getUserMedia?: (constraints: MediaStreamConstraints) => Promise<MediaStream>;
  analyser?: {
    channelCount?: number;
    channelCountMode?: string;
    channelInterpretation?: string;
    fftSize?: number;
    smoothingTimeConstant?: number;
  };
  onSplitterCreate?: (outputs: number) => void;
  onSplitterConnect?: (output?: number, input?: number) => void;
  onWorkletCreate?: (node: FakeCaptureWorkletNode, options?: AudioWorkletNodeOptions) => void;
  onWorkletDisconnect?: () => void;
  createObjectURL?: (blob: Blob | MediaSource) => string;
  revokeObjectURL?: (url: string) => void;
};

class FakeCaptureWorkletNode {
  port: { onmessage: ((event: MessageEvent) => void) | null } = { onmessage: null };
  private readonly onDisconnect?: () => void;

  constructor(
    _ctx: unknown,
    _name: string,
    options?: AudioWorkletNodeOptions,
    hooks?: {
      worklets: FakeCaptureWorkletNode[];
      onWorkletCreate?: (node: FakeCaptureWorkletNode, options?: AudioWorkletNodeOptions) => void;
      onWorkletDisconnect?: () => void;
    },
  ) {
    this.onDisconnect = hooks?.onWorkletDisconnect;
    hooks?.worklets.push(this);
    hooks?.onWorkletCreate?.(this, options);
  }

  connect() {}

  disconnect() {
    this.onDisconnect?.();
  }
}

export type FakeCaptureAudioContext = {
  readonly id: number;
  state: 'running' | 'suspended' | 'closed';
  destination: object;
  currentTime: number;
  audioWorklet: { addModule: () => Promise<void> };
  createAnalyser(): {
    channelCount: number;
    channelCountMode: string;
    channelInterpretation: string;
    fftSize: number;
    frequencyBinCount: number;
    smoothingTimeConstant: number;
    connect: () => void;
    disconnect: () => void;
    getByteFrequencyData: () => void;
  };
  createMediaStreamSource(): { channelInterpretation: string; connect: () => void; disconnect: () => void };
  createChannelSplitter(outputs?: number): {
    connect: (dest: unknown, output?: number, input?: number) => void;
    disconnect: () => void;
  };
  createGain(): { gain: { value: number }; connect: () => void; disconnect: () => void };
  close(): Promise<void>;
};

class FakeCaptureAudioContextImpl implements FakeCaptureAudioContext {
  readonly id: number;
  state: 'running' | 'suspended' | 'closed' = 'running';
  destination = {};
  currentTime = 0;
  audioWorklet = { addModule: async () => {} };
  private readonly controller: {
    events: string[];
    releases: Array<() => void>;
    getCloseMode: () => { mode: FakeCaptureCloseMode; slowCloseMs: number };
    options: FakeCaptureContextOptions;
  };

  constructor(
    id: number,
    contexts: FakeCaptureAudioContext[],
    controller: {
      events: string[];
      releases: Array<() => void>;
      getCloseMode: () => { mode: FakeCaptureCloseMode; slowCloseMs: number };
      options: FakeCaptureContextOptions;
    },
  ) {
    this.id = id;
    this.controller = controller;
    contexts.push(this);
    controller.events.push(`build ${this.id}`);
  }

  createAnalyser() {
    const a = this.controller.options.analyser;
    return {
      channelCount: a?.channelCount ?? 1,
      channelCountMode: a?.channelCountMode ?? 'explicit',
      channelInterpretation: a?.channelInterpretation ?? 'discrete',
      fftSize: a?.fftSize ?? 0,
      frequencyBinCount: 0,
      smoothingTimeConstant: a?.smoothingTimeConstant ?? 0,
      connect: () => {},
      disconnect: () => {},
      getByteFrequencyData: () => {},
    };
  }

  createMediaStreamSource() {
    return { channelInterpretation: 'speakers', connect: () => {}, disconnect: () => {} };
  }

  createChannelSplitter(outputs = 1) {
    this.controller.options.onSplitterCreate?.(outputs);
    return {
      connect: (_dest: unknown, output?: number, input?: number) => {
        this.controller.options.onSplitterConnect?.(output, input);
      },
      disconnect: () => {},
    };
  }

  createGain() {
    return { gain: { value: 0 }, connect: () => {}, disconnect: () => {} };
  }

  close() {
    this.controller.events.push(`close ${this.id}`);
    const done = () => {
      this.state = 'closed';
      this.controller.events.push(`closed ${this.id}`);
    };
    const { mode, slowCloseMs } = this.controller.getCloseMode();
    if (mode === 'instant') {
      done();
      return Promise.resolve();
    }
    if (mode === 'slow') {
      return new Promise<void>((resolve) => {
        setTimeout(() => {
          done();
          resolve();
        }, slowCloseMs);
      });
    }
    return new Promise<void>((resolve) => {
      this.controller.releases.push(() => {
        done();
        resolve();
      });
    });
  }
}

export function installFakeCaptureAudioContext(options: FakeCaptureContextOptions = {}) {
  const origNavigator = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
  const origAudioContext = Object.getOwnPropertyDescriptor(globalThis, 'AudioContext');
  const origWorkletNode = Object.getOwnPropertyDescriptor(globalThis, 'AudioWorkletNode');
  const origCreateObjectURL = URL.createObjectURL;
  const origRevokeObjectURL = URL.revokeObjectURL;
  const overrideUrls = options.createObjectURL !== undefined || options.revokeObjectURL !== undefined;

  const events: string[] = [];
  const contexts: FakeCaptureAudioContext[] = [];
  const worklets: FakeCaptureWorkletNode[] = [];
  const releases: Array<() => void> = [];
  let nextContextId = 0;
  let closeMode: FakeCaptureCloseMode = options.closeMode ?? 'instant';
  let slowCloseMs = options.slowCloseMs ?? 150;
  let restored = false;

  const controller = {
    events,
    releases,
    getCloseMode: () => ({ mode: closeMode, slowCloseMs }),
    options,
  };

  class BoundCaptureAudioContext extends FakeCaptureAudioContextImpl {
    constructor() {
      nextContextId += 1;
      super(nextContextId, contexts, controller);
    }
  }

  class BoundCaptureWorkletNode extends FakeCaptureWorkletNode {
    constructor(ctx: unknown, name: string, workletOptions?: AudioWorkletNodeOptions) {
      super(ctx, name, workletOptions, {
        worklets,
        onWorkletCreate: options.onWorkletCreate,
        onWorkletDisconnect: options.onWorkletDisconnect,
      });
    }
  }

  const getUserMedia = options.getUserMedia ?? (async () => {
    events.push('open device');
    const tracks: FakeCaptureTrack[] = options.tracks ?? [{
      readyState: 'live',
      getSettings: () => ({ channelCount: 1 }),
      stop() {
        this.readyState = 'ended';
      },
      addEventListener() {},
      removeEventListener() {},
    }];
    return createFakeMediaStream(tracks);
  });

  Object.defineProperty(globalThis, 'navigator', {
    configurable: true,
    value: { mediaDevices: { getUserMedia } },
  });
  Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: BoundCaptureAudioContext });
  Object.defineProperty(globalThis, 'AudioWorkletNode', { configurable: true, value: BoundCaptureWorkletNode });
  if (options.createObjectURL) URL.createObjectURL = options.createObjectURL;
  if (options.revokeObjectURL) URL.revokeObjectURL = options.revokeObjectURL;

  return {
    events,
    contexts,
    worklets,
    releases,
    setCloseMode(mode: FakeCaptureCloseMode, slowMs?: number) {
      closeMode = mode;
      if (slowMs !== undefined) slowCloseMs = slowMs;
    },
    resetEvents() {
      events.length = 0;
    },
    restore() {
      if (restored) return;
      restored = true;
      for (const release of releases.splice(0)) release();
      if (overrideUrls) {
        URL.createObjectURL = origCreateObjectURL;
        URL.revokeObjectURL = origRevokeObjectURL;
      }
      restoreDescriptor('navigator', origNavigator);
      restoreDescriptor('AudioContext', origAudioContext);
      restoreDescriptor('AudioWorkletNode', origWorkletNode);
    },
  };
}

export function installFakeDateNow(initialMs: number) {
  const origDateNow = Date.now;
  let currentMs = initialMs;
  let restored = false;
  Date.now = () => currentMs;
  return {
    now: () => currentMs,
    set(ms: number) {
      currentMs = ms;
    },
    advance(ms: number) {
      currentMs += ms;
    },
    restore() {
      if (restored) return;
      restored = true;
      Date.now = origDateNow;
    },
  };
}

type FakeTimerEntry = { id: number; delayMs: number; fn: () => void };

export function installFakeTimers() {
  const origSet = Object.getOwnPropertyDescriptor(globalThis, 'setTimeout');
  const origClear = Object.getOwnPropertyDescriptor(globalThis, 'clearTimeout');
  const active = new Map<number, FakeTimerEntry>();
  let nextId = 1;
  let totalScheduled = 0;
  let restored = false;

  const fakeSet = (fn: (...args: unknown[]) => void, delayMs = 0): number => {
    const id = nextId;
    nextId += 1;
    totalScheduled += 1;
    active.set(id, { id, delayMs, fn: () => fn() });
    return id;
  };
  const fakeClear = (handle?: ReturnType<typeof globalThis.setTimeout>) => {
    if (handle === undefined) return;
    active.delete(Number(handle));
  };
  Object.defineProperty(globalThis, 'setTimeout', { configurable: true, value: fakeSet });
  Object.defineProperty(globalThis, 'clearTimeout', { configurable: true, value: fakeClear });
  return {
    active,
    totalScheduled: () => totalScheduled,
    fireOldest: () => {
      const first = active.values().next().value;
      if (!first) return false;
      active.delete(first.id);
      first.fn();
      return true;
    },
    restore() {
      if (restored) return;
      restored = true;
      restoreDescriptor('setTimeout', origSet);
      restoreDescriptor('clearTimeout', origClear);
    },
  };
}
