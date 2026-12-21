import { describe, expect, test } from 'bun:test';
import {
  BROWSER_DICTATION_QUEUE,
  BrowserDictationQueue,
  INITIAL_LINK_STATE,
  OWNER_FILE_MAX_BYTES,
  OwnerFileError,
  SpeechSlotError,
  VoiceGatewayClient,
  announceCueEvent,
  appendVoiceDiagnostic,
  brainContextEvent,
  canonicalOwnerGatewayUrl,
  clientReach,
  controlOffered,
  createNegotiationPolicy,
  createSlotAssignment,
  directVerbsEvent,
  encodeDictationErased,
  fieldOffered,
  gatewayErrorEvent,
  gatewayRouteKind,
  insertProofFrom,
  laughterCueEvent,
  linkFailureLine,
  linkWord,
  liveSessionRow,
  negotiateSpeechSlots,
  nextDialInSeconds,
  observedCoreEvent,
  orbStyleEvent,
  ownerFileReceiptFor,
  parseDictationTidy,
  parseOwnerFile,
  parseSpeechCapabilityOffer,
  parseUpdateNeeded,
  reconnectWaitMs,
  reduceLinkState,
  serializeVoiceDiagnostics,
  validateOwnerReceipt,
  type LinkState,
  type VoiceClientEvent,
} from '../src/index';
import { avatarReceipt } from '../src/presentation/avatarReceipt';
import { initialBackgroundWorkReceipts, reduceBackgroundWorkReceipts } from '../src/presentation/backgroundWorkReceipts';
import { initialHerdrAttention, reduceHerdrAttention } from '../src/presentation/herdrAttention';
import { initialPanelPending, nextPanelPendingChange, readPanelPending, reducePanelPending } from '../src/presentation/panelPending';
import { malformedRenderReceipt, parseRenderFrame } from '../src/presentation/renderFrame';
import {
  ReplyFence,
  decodeChallenge,
  decodeMediaFrame,
  decodeRtcFrame,
  decodeVerdict,
  encodeRtcFrame,
  epochAfter,
  parseDoorLink,
  pinsStatement,
  type DoorPins,
} from '../src/reach/doorWire';
import {
  flushHarnessTick,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
} from './clientHarness';

const PROTO_KEYS = ['__proto__', 'constructor', 'prototype', 'toString', 'valueOf', 'hasOwnProperty'] as const;
const BAD_NUMS = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, -1e9, 1e308, -1e308, 0, 1.5] as const;

function makeXorshift32(seed: number): () => number {
  let x = (seed >>> 0) || 1;
  return () => {
    x ^= (x << 13) >>> 0;
    x ^= x >>> 17;
    x ^= (x << 5) >>> 0;
    return (x >>> 0) / 0x1_0000_0000;
  };
}

function choose<T>(rng: () => number, items: readonly T[]): T {
  return items[Math.floor(rng() * items.length)]!;
}

function buildAdversarialFrameJson(rng: () => number, sessionId: string, i: number): string {
  const mode = i % 11;
  if (mode === 0) return choose(rng, ['null', '123', 'true', '"hello"', '[]']);
  if (mode === 1) return `{"__proto__":{"polluted":true,"type":"hello"},"type":"phase","phase":"idle"}`;
  if (mode === 2) return JSON.stringify({ type: 'herdr_semantic_wait_settled', outcome: 'matched', agent_status: null });
  if (mode === 3) return JSON.stringify({ type: 'herdr_pane_focus_confirmation_requested', action: 'herdr.pane.focus', capability: 'herdr.pane.focus', session_id: sessionId });
  if (mode === 4) return JSON.stringify({ type: 'herdr_command_confirmation_requested', action: 'herdr.pane.command', capability: 'herdr.pane.command', session_id: sessionId, recipe: 'working_directory' });
  if (mode === 5) return JSON.stringify({ type: 'voice_profiles_available', personas: null, current_persona: 'a', current_voice: 'b', current_voice_label: 'c', voice_source: 'd', voice_selection_locked: false });
  if (mode === 6) return JSON.stringify({ type: 'models_available', models: 'not-array', current: null });
  if (mode === 7) return `{"type":"render","render_id":"r-${i}","kind":"card.v1","status":"complete","data":{"__proto__":{"polluted":true},"blocks":[]}}`;
  if (mode === 8) return JSON.stringify({ type: 'brain_ui_request', method: 'choose', title: 'pick', options: ['a', 123, null], timeout_ms: Number.NaN });
  if (mode === 9) return JSON.stringify({ type: 'playback_resume_refused', reason: 12345 });
  return JSON.stringify({ type: 'unknown_future_frame', nested: { constructor: { prototype: { polluted: true } } } });
}

describe('gateway-client-ts adversarial formal verification', () => {
  test('prototype-pollution resistance across parsers and offeredControls (512 trials)', () => {
    const rng = makeXorshift32(0x1122_3344);
    const protoKeysBefore = Object.getOwnPropertyNames(Object.prototype);
    const emptyFeatures = new Set<string>();

    for (const key of PROTO_KEYS) {
      expect(controlOffered(key, emptyFeatures)).toBe(true);
      expect(fieldOffered(key, emptyFeatures)).toBe(true);
    }

    for (let trial = 0; trial < 512; trial += 1) {
      const key = choose(rng, PROTO_KEYS);
      const poisonedProto = Object.create(null);
      Object.assign(poisonedProto, {
        type: 'render',
        render_id: 'r1',
        kind: 'card.v1',
        status: 'complete',
        data: {},
        side: 'client',
        product: 'vigil',
        version: '1.0.0',
        floor: '2.0.0',
        style: 'classic',
        code: 'bad_req',
        message: 'spoofed',
        client_kind: 'browser',
      });
      const carrier = Object.create(poisonedProto);
      expect(parseRenderFrame(carrier)).toBeNull();
      expect(malformedRenderReceipt(carrier)).toBeNull();
      expect(parseUpdateNeeded(carrier)).toBeNull();
      expect(orbStyleEvent(carrier)).toBeNull();
      expect(gatewayErrorEvent(carrier)).toBeNull();
      expect(() => parseSpeechCapabilityOffer(carrier)).toThrow(SpeechSlotError);

      const jsonCard = `{"type":"render","render_id":"r1","kind":"card.v1","status":"complete","data":{"${key}":{"polluted":true}}}`;
      const parsedFrame = parseRenderFrame(JSON.parse(jsonCard));
      expect(parsedFrame?.kind).toBe('card.v1');

      const jsonOffer = `{"${key}":{"polluted":true},"client_kind":"browser","stt_engine":"web-speech"}`;
      expect(parseSpeechCapabilityOffer(jsonOffer).client_kind).toBe('browser');

      const fakeOwner = `{"${key}":{"polluted":true},"version":1,"gateway_url":"ws://127.0.0.1:8780","owner":{"owner_id":"11111111-1111-4111-8111-111111111111","resume_token":"${'a'.repeat(64)}","lease_generation":1}}`;
      expect(() => parseOwnerFile(fakeOwner)).toThrow(OwnerFileError);
      expect(() => validateOwnerReceipt(Object.create({ owner_id: '11111111-1111-4111-8111-111111111111', resume_token: 'a'.repeat(64), lease_generation: 1 }))).toThrow();

      expect(observedCoreEvent(carrier)).toBeNull();
      expect(avatarReceipt(carrier, { actions: ['set_expression'] }).outcome).toBe('unsupported');
      expect(announceCueEvent(carrier)).toBeNull();
      expect(laughterCueEvent(carrier)).toBeNull();
      expect(clientReach(carrier)).toBeNull();
      expect(directVerbsEvent(carrier)).toBeNull();
      expect(brainContextEvent(carrier)).toBeNull();
      expect(liveSessionRow(carrier)).toBeNull();
    }

    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoKeysBefore);
    expect(Reflect.get(Object.prototype, 'polluted')).toBeUndefined();
  });

  test('backoff, linkState timestamps, and ReplyFence epoch math stay finite and DoS-free (512 trials)', () => {
    const rng = makeXorshift32(0x5566_7788);
    let linkState: LinkState = INITIAL_LINK_STATE;
    const fence = new ReplyFence();
    fence.advance(10);

    for (let trial = 0; trial < 512; trial += 1) {
      const step = choose(rng, [...BAD_NUMS, 500, 1000, 15000]);
      const jitterVal = choose(rng, [...BAD_NUMS, rng()]);
      const wait = reconnectWaitMs(step, () => jitterVal);
      expect(Number.isFinite(wait)).toBe(true);
      expect(wait).toBeGreaterThanOrEqual(0);
      if (Number.isFinite(step) && step > 0) {
        expect(wait).toBeGreaterThanOrEqual(Math.round(step / 2));
        expect(wait).toBeLessThanOrEqual(Math.round(step));
      }

      const now = choose(rng, [...BAD_NUMS, 1_700_000_000_000 + trial * 1000]);
      const attempt = choose(rng, [...BAD_NUMS, 1, 2, 5]);
      const delay = choose(rng, [...BAD_NUMS, 0, 4000]);
      linkState = reduceLinkState(linkState, { type: 'reconnecting', attempt, delayMs: delay }, now);
      const secs = nextDialInSeconds(linkState, now);
      if (secs !== null) {
        expect(Number.isFinite(secs)).toBe(true);
        expect(secs).toBeGreaterThanOrEqual(0);
      }
      const word = linkWord(linkState, now);
      expect(word.includes('NaN')).toBe(false);
      expect(word.includes('Infinity')).toBe(false);
      const errState = reduceLinkState(linkState, { type: 'error', reason: 'unreachable' }, now);
      const line = linkFailureLine(errState, 'ws://127.0.0.1:8780', now);
      expect(line !== null && !line.includes('NaN') && !line.includes('Infinity')).toBe(true);

      const badEpoch = choose(rng, [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, 65536, 1.25]);
      expect(epochAfter(badEpoch, 10)).toBe(false);
      expect(epochAfter(10, badEpoch)).toBe(false);
      const before = fence.epoch;
      fence.advance(badEpoch);
      expect(fence.epoch).toBe(before);
      expect(fence.admit(badEpoch)).toBe(false);
      expect(fence.epoch).toBe(before);
    }

    expect(fence.admit(11)).toBe(true);
    expect(fence.epoch).toBe(11);
    const wrapFence = new ReplyFence();
    wrapFence.advance(0xfffe);
    wrapFence.advance(0xffff);
    expect(wrapFence.admit(0)).toBe(true);
    expect(wrapFence.epoch).toBe(0);
    expect(wrapFence.admit(0xffff)).toBe(false);
  });

  test('doorWire binary codecs and pinsStatement are total across 512 malformed inputs', () => {
    const rng = makeXorshift32(0xabcd_ef01);
    const validKey = new Uint8Array(32).fill(7);
    for (let trial = 0; trial < 512; trial += 1) {
      const len = Math.floor(rng() * 96);
      const bytes = new Uint8Array(len);
      for (let i = 0; i < len; i += 1) bytes[i] = Math.floor(rng() * 256);
      decodeChallenge(bytes);
      decodeVerdict(bytes);
      decodeRtcFrame(bytes);
      decodeMediaFrame(bytes);
      parseDoorLink(`v=1&p=${Math.floor(rng() * 99999)}&h=bad host`);

      const badPins: DoorPins = {
        gateway: trial % 2 === 0 ? validKey : new Uint8Array(12),
        port: choose(rng, [0, -1, 70000, Number.NaN, 28844]),
        pins: [{ sha256: trial % 3 === 0 ? validKey : new Uint8Array(5), notAfter: choose(rng, [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, 1.5]) }],
      };
      expect(pinsStatement(badPins)).toBeNull();
    }

    const round = encodeRtcFrame({ kind: 'close', code: 7, reason: 'ok' });
    expect(round).not.toBeNull();
    expect(decodeRtcFrame(round!)).toEqual({ kind: 'close', code: 7, reason: 'ok' });
  });

  test('bounded buffers, diagnostics redaction, URL/origin guards, dictation, and speech slots (512 trials)', () => {
    const rng = makeXorshift32(0x3141_5926);
    let diag = appendVoiceDiagnostic([], 'client', 'init', { token: 'secret-val', hex: 'a'.repeat(64) }, 1000, 10);
    const queue = new BrowserDictationQueue();
    let bg = reduceBackgroundWorkReceipts(initialBackgroundWorkReceipts, { type: 'session', interactionMode: null, continuityId: 'c-1' });
    let herdr = reduceHerdrAttention(initialHerdrAttention, { type: 'session', interactionMode: null, continuityId: 'c-1' });
    let pending = initialPanelPending;

    for (let trial = 0; trial < 512; trial += 1) {
      const badLimit = choose(rng, [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -5, 0, 12]);
      diag = appendVoiceDiagnostic(diag, 'client', `ev-${trial}`, { password: 'p', nested: [1, 2, 3] }, choose(rng, [...BAD_NUMS, trial]), badLimit);
      expect(diag.length).toBeLessThanOrEqual(80);
      const serialized = serializeVoiceDiagnostics({ events: diag }, 2048);
      expect(new TextEncoder().encode(serialized).byteLength).toBeLessThanOrEqual(2048);
      expect(serialized.includes('secret-val')).toBe(false);

      const badNow = choose(rng, [...BAD_NUMS, trial * 100]);
      queue.push(`line ${trial}`, badNow);
      expect(queue.size).toBeLessThanOrEqual(BROWSER_DICTATION_QUEUE.maxLines);

      const bgEvent: VoiceClientEvent = {
        type: 'background_work_settled',
        eventId: `fox9-bg-event-${String(trial % 40).padStart(32, '0')}`,
        workId: `fox9-work-${String(trial % 20).padStart(32, '0')}`,
        continuityId: 'c-1',
        state: 'completed',
        generation: 1 + (trial % 5),
        settledAtMs: trial * 10,
        payloadRetained: false,
      };
      bg = reduceBackgroundWorkReceipts(bg, bgEvent);
      expect(bg.entries.length).toBeLessThanOrEqual(8);
      expect(bg.watermarks.length).toBeLessThanOrEqual(64);

      const herdrEvent: VoiceClientEvent = {
        type: 'herdr_agent_lifecycle',
        continuityId: 'c-1',
        target: `t-${trial % 50}`,
        paneId: `p-${trial % 50}`,
        status: trial % 2 === 0 ? 'blocked' : 'done',
        observerGeneration: 1 + Math.floor(trial / 128),
        observedAtMs: trial,
        fresh: true,
        terminal: false,
      };
      herdr = reduceHerdrAttention(herdr, herdrEvent);
      expect(herdr.entries.length).toBeLessThanOrEqual(8);
      expect(herdr.watermarks.length).toBeLessThanOrEqual(32);

      const panelNow = choose(rng, [...BAD_NUMS, trial * 1000]);
      pending = reducePanelPending(
        pending,
        {
          type: 'presence',
          presence: {
            bound: true, phase: 'thinking', radio_mode: 'off', idle_s: 0, anchor: null,
            last_activity_at_ms: 0, turn_id: null, source: 'operator', reason: 'brain_tool_started', seq: trial,
            brain_tool_panel: 'card',
          },
        },
        panelNow,
      );
      readPanelPending(pending, panelNow);
      const nextChange = nextPanelPendingChange(pending, panelNow);
      if (nextChange !== null) expect(Number.isFinite(nextChange)).toBe(true);
    }

    const tidy = parseDictationTidy({ type: 'dictation_tidy', request_id: 'r1', text: 'ok', guard: { kept_word_ratio: Number.NaN } });
    expect(tidy?.guard.keptWordRatio).toBe(0);
    expect(insertProofFrom({ proof: { receipt_id: 'r1', location: Number.NaN, length: 1, chars: 1, text_provable: true, binding: 'range' } })).toBeNull();
    expect(insertProofFrom({ proof: { receipt_id: 'r1', location: -1, length: 1, chars: 1, text_provable: true, binding: 'range' } })).toBeNull();
    expect(Reflect.get(encodeDictationErased('r1', { outcome: 'erased', chars: Number.POSITIVE_INFINITY }), 'chars')).toBeUndefined();

    expect(() => createNegotiationPolicy({ min_battery_pct: Number.NaN })).toThrow(SpeechSlotError);
    expect(() => createSlotAssignment({ stt_owner: 'gateway', tts_owner: 'gateway', sample_rate: Number.NaN })).toThrow(SpeechSlotError);
    const negotiated = negotiateSpeechSlots({ client_kind: 'mobile', stt_engine: 'silero-vad', battery_pct: 5 }, { min_battery_pct: 20 });
    expect(negotiated.assignment.stt_owner).toBe('gateway');
    expect(negotiated.turn_authority).toBe('gateway');

    for (const badUrl of ['http://127.0.0.1:8780', 'javascript:alert(1)', 'ws://user:pass@127.0.0.1:8780', 'ws://127.0.0.1:8780/#frag', 'not a url']) {
      expect(() => canonicalOwnerGatewayUrl(badUrl)).toThrow('owner_gateway_url_invalid');
    }
    expect(gatewayRouteKind('ws://127.0.0.1:8780')).toBe('loopback');
    expect(gatewayRouteKind('not-a-url')).toBe('invalid');
    expect(() => parseOwnerFile('x'.repeat(OWNER_FILE_MAX_BYTES + 1))).toThrow(OwnerFileError);
    const validFile = parseOwnerFile(JSON.stringify({
      version: 1,
      gateway_url: 'ws://127.0.0.1:8780',
      owner: { owner_id: '11111111-1111-4111-8111-111111111111', resume_token: 'b'.repeat(64), lease_generation: 1 },
    }));
    expect(() => ownerFileReceiptFor(validFile, 'ws://127.0.0.1:9999')).toThrow(OwnerFileError);
  });

  test('VoiceGatewayClient handles 256 randomized malformed, prototype-polluting, and queue-flood frames safely', async () => {
    const rng = makeXorshift32(0xdead_beef);
    installHarnessGlobals();
    const protoKeysBefore = Object.getOwnPropertyNames(Object.prototype);
    try {
      for (let batch = 0; batch < 16; batch += 1) {
        const client = registerHarnessClient(new VoiceGatewayClient({
          url: 'ws://127.0.0.1:8780',
          clientId: 'fv22',
          agent: 'operator',
          reconnectInitialDelayMs: Number.NaN,
          reconnectMaxDelayMs: Number.NEGATIVE_INFINITY,
          livenessProbeIdleMs: 0,
          helloTimeoutMs: 0,
        }));
        const events: VoiceClientEvent[] = [];
        client.onEvent((ev) => { events.push(ev); });
        client.connect();
        const socket = harnessSockets().at(-1)!;
        socket.onopen?.();
        Object.assign(client, { handshakeStage: 'accepted', sessionId: 'sess-fv22', resumingTurn: 'turn-1' });

        for (let i = 0; i < 16; i += 1) {
          const data = buildAdversarialFrameJson(rng, 'sess-fv22', batch * 16 + i);
          socket.receiveRaw(data);
        }
        await flushHarnessTick();
        client.dispose();
      }

      const client = registerHarnessClient(new VoiceGatewayClient({ url: 'ws://127.0.0.1:8780', clientId: 'fv22', agent: 'operator', livenessProbeIdleMs: 0, helloTimeoutMs: 0 }));
      const inherited = Object.create({
        requested: null,
        effective: 'radio',
        live: 'radio',
        schema_version: 1,
        policy_digest: 'a'.repeat(64),
        source: 'builtin_default',
        apply_class: 'session_rebind',
        generation: 1,
      });
      for (let i = 0; i < 8; i += 1) Reflect.set(inherited, `extra_${i}`, i);
      const validate: unknown = Reflect.get(client, 'validateInteractionMode');
      expect(typeof validate).toBe('function');
      if (typeof validate === 'function') {
        expect(Reflect.apply(validate, client, [inherited, 'sess-1'])).toBeNull();
      }
      client.dispose();
    } finally {
      restoreHarnessGlobals();
    }
    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoKeysBefore);
    expect(Reflect.get(Object.prototype, 'polluted')).toBeUndefined();
  });
});
