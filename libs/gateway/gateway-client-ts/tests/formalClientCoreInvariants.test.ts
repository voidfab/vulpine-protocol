import { describe, expect, test } from 'bun:test';
import {
  BROWSER_DICTATION_QUEUE,
  BrowserDictationQueue,
  INITIAL_CLOSE_POLICY_STATE,
  INITIAL_LINK_STATE,
  OwnerFileError,
  SpeechSlotError,
  StreamingAudioPlayer,
  VoiceGatewayClient,
  announceCueEvent,
  appendVoiceDiagnostic,
  avatarForwardedEvent,
  avatarForwardedLine,
  brainContextEvent,
  canonicalOwnerGatewayUrl,
  clientReach,
  createSpeechCapabilityOffer,
  createWebStorageOwnerStore,
  directVerbRow,
  directVerbsEvent,
  encodeDictationErased,
  encodeDictationInsertRefused,
  evaluateGatewayClose,
  fallbackSlotToGateway,
  float32ToPcm16,
  helloClientVersion,
  insertProofFrom,
  insertRefusalFrom,
  laughterCueEvent,
  linkFailureLine,
  linkWord,
  liveSessionRow,
  observedCoreEvent,
  parseDictationPartial,
  parseDictationReview,
  parseDictationText,
  parseDictationTidy,
  parseEraseLastInsert,
  parseHardpointModelOption,
  parseOwnerFile,
  parseUpdateNeeded,
  reduceBrowserSttOffer,
  reduceLinkState,
  serializeVoiceDiagnostics,
  subscribeWebPush,
  type PushRegistration,
  type VoiceClientEvent,
} from '../src/index';
import { observedAnswerControl } from '../src/observedAnswer';
import { webPushKeyBytes, webPushKeyEvent } from '../src/webPush';
import { isDoorWay } from '../src/reach/doorRemember';
import { validPins, type DoorPins } from '../src/reach/doorWire';
import {
  TURN_LOG_MAX,
  avatarReceipt,
  avatarReceiptControl,
  avatarRigLine,
  basePaletteForMood,
  deviceAudioReportControl,
  estimateBands,
  estimateMouth,
  estimatePitch,
  footprintReportControl,
  initialBackgroundWorkReceipts,
  initialHerdrAttention,
  initialIdleLife,
  initialMouthState,
  initialRigClock,
  initialToolActivity,
  jobStateWord,
  magnitudeSpectrum,
  mediaRouteReportControl,
  mouthShape,
  panelLive,
  readPanelPending,
  readToolActivity,
  readoutWord,
  reduceBackgroundWorkReceipts,
  reduceHerdrAttention,
  reduceToolActivity,
  reduceTurnLog,
  rgbCss,
  rigReportControl,
  rigRoamDueAt,
  rigTravelAt,
  screenContextReportControl,
  sidecarHealthFrom,
  stepIdleLife,
  stepRigClock,
  turnText,
  visemeFor,
  initialTurnLog,
  type TurnLog,
  type TurnLogInput,
} from '../src/presentation/index';
import {
  flushHarnessTick,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
} from './clientHarness';

const PROTO_KEYS = ['__proto__', 'constructor', 'prototype', 'toString', 'valueOf', 'hasOwnProperty'] as const;
const BAD_NUMS = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, -1e9, 1e308, -1e308, 1.5] as const;
const ANSI_AND_BIDI = [
  '\u001b[31mred\u001b[0m',
  '\u001b]52;c;YWJj\u0007term',
  'left\u202eright',
  'nul\u0000byte',
  'c1\u009bcsi',
  'line\r\nbreak',
  'tab\tsmuggle',
  'iso\u2066bidi\u2069',
] as const;
const CONTROL_RE = /[\p{Cc}\u200e\u200f\u202a-\u202e\u2066-\u2069\u061c]/u;
const CONTROL_OR_INVISIBLE_RE = /[\p{Cc}\u00ad\u061c\u200b-\u200f\u2028-\u202e\u2060\u2066-\u2069\ufeff]/u;
const ESCAPE_SMUGGLING_AND_INVISIBLE = [
  '\u001b]0;SMUGGLED\u001b[31mSMUGGLED\u0007',
  '\u001b]2;SMUGGLED\u001b[0m\u001b\\',
  '\u001b]0;outer\u001b]0;SMUGGLED\u0007tail\u0007',
  '\u001b[3\u001b]0;SMUGGLED\u00071m',
  '\u009d0;SMUGGLED\u001b[31m\u009c',
  '\u001bPSMUGGLED\u001b[31m\u001b\\',
  '\u001bPSMUGGLED\u001b]0;SMUGGLED\u0007\u001b\\',
  '\u001bXSMUGGLED\u001b\\',
  '\u001b^SMUGGLED\u001b\\',
  '\u001b_SMUGGLED\u001b\\',
  '\u001bkSMUGGLED\u001b\\',
  '\u001bkSMUGGLED\u001b[31m\u001b\\',
  '\u0090SMUGGLED\u009c',
  '\u0098SMUGGLED\u009c',
  '\u009eSMUGGLED\u009c',
  '\u009fSMUGGLED\u009c',
  '\u009b31m',
  '\u0085',
  '\u001b\u200b]0;SMUGGLED\u0007',
  '\u001b\ufeffkSMUGGLED\u001b\\',
  '\u001b\u200dPSMUGGLED\u001b\\',
  '\u001b\u2060[31m',
  '\u001b\u00ad]0;SMUGGLED\u0007',
  '\u061c',
  '\u200e',
  '\u200f',
  '\u202a',
  '\u202e',
  '\u2066',
  '\u2069',
  '\u200b',
  '\u200c',
  '\u200d',
  '\ufeff',
  '\u2060',
  '\u00ad',
] as const;

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 0x1_0000_0000;
  };
}

function pick<T>(rng: () => number, items: readonly T[]): T {
  return items[Math.floor(rng() * items.length)]!;
}

describe('formal verification of browser-clean Client Core', () => {
  test('prototype-pollution and own-property isolation across parsers and lookup tables (384 trials)', () => {
    const rng = mulberry32(0x6201_a11c);
    const protoSnapshot = Object.getOwnPropertyNames(Object.prototype);
    const validKey = Buffer.from([4, ...Array.from({ length: 64 }, (_, i) => i)]).toString('base64url');
    const compressedKey = Buffer.from([2, ...Array.from({ length: 64 }, (_, i) => i)]).toString('base64url');
    expect(webPushKeyEvent({ type: 'web_push_key', key: validKey })).not.toBeNull();
    expect(webPushKeyEvent({ type: 'web_push_key', key: compressedKey })).toBeNull();

    for (let trial = 0; trial < 384; trial += 1) {
      const pKey = pick(rng, PROTO_KEYS);
      const pal = basePaletteForMood(pKey);
      expect(typeof pal).toBe('object');
      expect(pal.ink.length).toBe(3);
      for (const ch of [...pal.ink, ...pal.ember, ...pal.field]) {
        expect(Number.isInteger(ch) && ch >= 0 && ch <= 255).toBe(true);
      }
      const css = rgbCss([pick(rng, BAD_NUMS), 120, 300], pick(rng, BAD_NUMS));
      expect(css.includes('NaN') || css.includes('Infinity')).toBe(false);

      // SAFETY: adversarial runtime decode string targeting Object.prototype keys.
      const rigLine = avatarRigLine({ kind: 'clip', decode: pKey as never });
      expect(rigLine).toBe('rig: clip');

      const badInput: TurnLogInput = JSON.parse(JSON.stringify({ type: pKey }));
      expect(reduceTurnLog(initialTurnLog, badInput, 1000)).toBe(initialTurnLog);
      // SAFETY: adversarial runtime state/readout keys targeting Object.prototype.
      expect(typeof jobStateWord({ state: pKey as never, inferred: false })).toBe('string');
      expect(readoutWord(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ pKey as never)).toBeNull();

      const proto = Object.create(null);
      Object.assign(proto, {
        id: 'cue-1', source: 'alarm', critical: true, here: true,
        after_reply: true, since_reply_ms: 500, key: validKey,
        route: 'lan', via: 'lan', rtt_ms: 10, from: 'laptop',
        session_id: 's-1', phase: 'idle',
        what: 'do thing', when: 'always', enabled: 'on', phrases: ['go'], uses_30d: 1,
        verbs: [{ id: 'v1', what: 'w', when: 'always', enabled: 'on', phrases: ['hi'] }],
        context_used: 10, input: 1, output: 1, cached: 0,
        type: 'dictation_partial', text: 'hi', request_id: 'r-1', choice: 'send', receipt_id: 'rc-1',
        guard: { kept_word_ratio: 1, deletions_only: true, passed: true },
        proof: { receipt_id: 'rc-1', location: 0, length: 2, chars: 2, text_provable: true, binding: 'range' },
        outcome: 'erased', reason: 'ok',
        name: 'convo-gpui', state: 'running', restarts: 0, restart_limit: 2,
        relayed: false, host: '127.0.0.1',
      });
      const carrier = Object.create(proto);
      expect(announceCueEvent(carrier)).toBeNull();
      expect(laughterCueEvent(carrier)).toBeNull();
      expect(webPushKeyEvent(carrier)).toBeNull();
      expect(clientReach(carrier)).toBeNull();
      expect(directVerbRow(carrier)).toBeNull();
      expect(directVerbsEvent(carrier)).toBeNull();
      expect(brainContextEvent(carrier)).toBeNull();
      expect(liveSessionRow(carrier)).toBeNull();
      expect(sidecarHealthFrom(carrier)).toBeNull();
      expect(isDoorWay(carrier)).toBe(false);
      expect(parseDictationPartial(carrier)).toBeNull();
      expect(parseDictationText(carrier)).toBeNull();
      expect(parseDictationTidy(carrier)).toBeNull();
      expect(parseDictationReview(carrier)).toBeNull();
      expect(parseEraseLastInsert(carrier)).toBeNull();
      expect(insertProofFrom(carrier)).toBeNull();
      expect(insertRefusalFrom(carrier)?.reason).toBe('insert_failed');
      expect(encodeDictationErased('r-1', carrier).outcome).toBe('failed');
      expect(avatarReceipt(carrier, { actions: ['set_expression'] }).outcome).toBe('unsupported');

      const arr: unknown[] = [];
      expect(announceCueEvent(arr)).toBeNull();
      expect(laughterCueEvent(arr)).toBeNull();
      expect(webPushKeyEvent(arr)).toBeNull();
      expect(clientReach(arr)).toBeNull();
      expect(deviceAudioReportControl(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ arr as never)).toBeNull();
      expect(footprintReportControl(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ arr as never)).toBeNull();
      expect(mediaRouteReportControl(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ arr as never)).toBeNull();
      expect(screenContextReportControl(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ arr as never)).toBeNull();
      expect(rigReportControl(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ arr as never)).toBeNull();
      expect(parseDictationTidy({ type: 'dictation_tidy', request_id: 'r-1', text: 'x', guard: [] })).toBeNull();
    }

    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoSnapshot);
  });

  test('ANSI, C0/C1, bidi, and credential redaction across wire and presentation surfaces (384 trials)', () => {
    const rng = mulberry32(0x6202_b22d);
    const validOwner = { owner_id: '11111111-1111-4111-8111-111111111111', resume_token: 'ab'.repeat(32) };

    for (let trial = 0; trial < 384; trial += 1) {
      const poison = pick(rng, ANSI_AND_BIDI);
      const linkState = reduceLinkState(INITIAL_LINK_STATE, { type: 'error', reason: 'unreachable' }, 1000);
      const credUrl = `ws://alice:supersecret@127.0.0.1:8780/ws?token=${encodeURIComponent('tok_' + trial)}#frag`;
      const failLine = linkFailureLine(linkState, credUrl, 1000);
      expect(failLine).not.toBeNull();
      expect(failLine!.includes('alice') || failLine!.includes('supersecret') || failLine!.includes('tok_') || failLine!.includes('#frag')).toBe(false);
      const poisonedFail = linkFailureLine(linkState, `ws://127.0.0.1:8780/${poison}`, 1000);
      expect(poisonedFail !== null && !CONTROL_RE.test(poisonedFail)).toBe(true);

      expect(liveSessionRow({ session_id: `s-${poison}`, phase: 'idle' })).toBeNull();
      const fwd = avatarForwardedEvent({
        type: 'avatar_forwarded',
        session_id: `s-${poison}`,
        outcome: `routed${poison}`,
        reason: `bad${poison}`,
        receipt: 'refused',
      });
      expect(CONTROL_RE.test(fwd.sessionId)).toBe(false);
      expect(fwd.reason).toBeNull();
      const fwdLine = avatarForwardedLine({
        type: 'avatar_forwarded',
        sessionId: `s-${poison}`,
        outcome: 'refused',
        actionId: null,
        receipt: null,
        reason: `err-${poison}`,
      });
      expect(CONTROL_RE.test(fwdLine.line)).toBe(false);

      expect(directVerbRow({ id: `v-${poison}`, what: 'ok', when: 'always', enabled: 'on', phrases: ['go'] })).toBeNull();
      expect(parseUpdateNeeded({ side: 'client', product: `p${poison}`, version: '1.0', floor: '2.0', update_via: 'other' })).toBeNull();
      expect(helloClientVersion({ product: 'app', version: `1.0${poison}`, update_via: 'other' })).toBeNull();
      expect(observedAnswerControl(`s-${poison}`, 'yes', validOwner)).toBeNull();
      expect(observedAnswerControl('s-1', 'yes', /* SAFETY: test double supplies minimal fixture shape exercised by this test */ null as never)).toBeNull();

      expect(avatarRigLine({ kind: 'clip', manifest_id: `m-${poison}`, state: `st-${poison}`, decode: 'snapshots' })).toBe('rig: clip · snapshots');
      expect(rigReportControl({ kind: 'clip', state: `st-${poison}` })).toBeNull();
      expect(avatarReceipt({ type: 'set_expression', expression: `happy${poison}` }, { actions: ['set_expression'] }).outcome).toBe('unsupported');
      expect(avatarReceiptControl(`act-${poison}`, { outcome: 'applied', verb: 'clear', argument: null }, { actions: ['clear'] })).toBeNull();

      expect(() => canonicalOwnerGatewayUrl(`ws://127.0.0.1:8780/\n${trial}`)).toThrow('owner_gateway_url_invalid');
      expect(() => canonicalOwnerGatewayUrl(`ws://127.0.0.1:8780/\t${trial}`)).toThrow('owner_gateway_url_invalid');
      expect(() => createWebStorageOwnerStore(() => ({ getItem: () => null, setItem() {} }), `scope${poison}`)).toThrow('owner_store_scope_invalid');
      expect(() => parseOwnerFile(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ null as never)).toThrow(OwnerFileError);

      const diagEntries = appendVoiceDiagnostic([], `src-${poison}`, `ev-${poison}`, { [`k_${'\\u005c'.repeat(20)}`]: `val-${poison}` }, 1000, 10);
      expect(CONTROL_RE.test(diagEntries[0]!.source)).toBe(false);
      expect(CONTROL_RE.test(diagEntries[0]!.event)).toBe(false);
      const serialized = serializeVoiceDiagnostics({ events: diagEntries }, 2048);
      expect(serialized.includes('\u001b') || serialized.includes('\u202e')).toBe(false);
      expect(serializeVoiceDiagnostics(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ null as never, pick(rng, [Number.NaN, -1, 0]))).toBe('');
    }
  });

  test('nested escape-smuggling, C1, bidi, and zero-width/BOM fail closed across hardened boundaries (384 trials)', async () => {
    const rng = mulberry32(0x6202_c33e);
    const validOwner = { owner_id: '11111111-1111-4111-8111-111111111111', resume_token: 'ab'.repeat(32) };
    const validKey = Buffer.from([4, ...Array.from({ length: 64 }, (_, i) => i)]).toString('base64url');
    const keyBytes = webPushKeyBytes(validKey);
    const dummyStorage = () => ({ getItem: () => null, setItem() {} });
    const fatalCodes = [4401, 4403, 4409, 4426] as const;

    for (let trial = 0; trial < 384; trial += 1) {
      const poisonA = trial < ESCAPE_SMUGGLING_AND_INVISIBLE.length
        ? ESCAPE_SMUGGLING_AND_INVISIBLE[trial]!
        : pick(rng, ESCAPE_SMUGGLING_AND_INVISIBLE);
      const poisonB = pick(rng, ESCAPE_SMUGGLING_AND_INVISIBLE);
      const code = pick(rng, fatalCodes);
      const closeOut = evaluateGatewayClose(INITIAL_CLOSE_POLICY_STATE, {
        code,
        reason: `${poisonA}peer${poisonB}`,
        heartbeatFastRetryUsed: false,
        refusalThreshold: 1,
      });
      expect(closeOut.action).toBe('stand_down');
      if (closeOut.action === 'stand_down') {
        expect(CONTROL_OR_INVISIBLE_RE.test(closeOut.refused.detail)).toBe(false);
        expect(closeOut.refused.detail.includes('SMUGGLED')).toBe(false);
        expect(closeOut.refused.detail.length).toBeGreaterThan(0);
        expect(closeOut.refused.detail.length).toBeLessThanOrEqual(123);
      }

      expect(observedAnswerControl(`s-${poisonA}`, 'yes', validOwner)).toBeNull();
      expect(parseUpdateNeeded({ side: 'client', product: `p${poisonA}`, version: '1.0', floor: '2.0', update_via: 'other' })).toBeNull();
      expect(parseUpdateNeeded({ side: 'gateway', product: 'app', version: `1${poisonB}`, floor: '2.0', update_via: 'other' })).toBeNull();
      expect(parseUpdateNeeded({ side: 'client', product: 'app', version: '1.0', floor: `2${poisonA}`, update_via: 'other' })).toBeNull();
      expect(helloClientVersion({ product: `p${poisonA}`, version: '1.0', update_via: 'other' })).toBeNull();
      expect(() => canonicalOwnerGatewayUrl(`wss://127.0.0.1:8780/ws?k=${poisonA}`)).toThrow('owner_gateway_url_invalid');
      expect(() => createWebStorageOwnerStore(dummyStorage, `scope-${poisonA}`)).toThrow('owner_store_scope_invalid');
      expect(rigReportControl({ kind: 'clip', manifestId: `vulpi${poisonA}` })).toBeNull();
      expect(rigReportControl({ kind: 'face', state: `idle${poisonB}` })).toBeNull();
      expect(avatarRigLine({ kind: 'face', manifest_id: `m${poisonA}`, state: `s${poisonB}`, drawn_as: `d${poisonA}` })).toBe('rig: face');
      const diag = appendVoiceDiagnostic([], `src${poisonA}`, `ev${poisonB}`, { detail: `${poisonA}ok${poisonB}` }, 1000, 10);
      expect(CONTROL_OR_INVISIBLE_RE.test(diag[0]!.source)).toBe(false);
      expect(CONTROL_OR_INVISIBLE_RE.test(diag[0]!.event)).toBe(false);
      expect(diag[0]!.source.includes('SMUGGLED') || diag[0]!.event.includes('SMUGGLED')).toBe(false);
      expect(
        observedCoreEvent({
          type: 'background_work_settled',
          event_id: `fox9-bg-event-${'a'.repeat(32)}`,
          work_id: `fox9-work-${'b'.repeat(32)}`,
          continuity_id: `c-${poisonA}`,
          state: 'completed',
          generation: 1,
          settled_at_ms: 100,
          payload_retained: false,
        }),
      ).toBeNull();
      expect(() =>
        parseHardpointModelOption({
          model_id: `m-${poisonA}`,
          provider: 'p',
          runtime: 'r',
          pin_status: 'pinned',
          compatible: true,
          is_attached: false,
        }),
      ).toThrow();

      const badEndpoint = `https://push.example/sub/${poisonA}`;
      const reg: PushRegistration = trial % 2 === 0
        ? {
            pushManager: {
              getSubscription: async () => ({
                endpoint: badEndpoint,
                options: { applicationServerKey: keyBytes.buffer },
                unsubscribe: async () => true,
              }),
              subscribe: async () => {
                throw new Error('should not subscribe');
              },
            },
          }
        : {
            pushManager: {
              getSubscription: async () => null,
              subscribe: async () => ({
                endpoint: badEndpoint,
                options: { applicationServerKey: keyBytes.buffer },
                unsubscribe: async () => true,
              }),
            },
          };
      await expect(subscribeWebPush(reg, validKey)).rejects.toThrow('web_push_endpoint_invalid');
    }
  });

function buildPoisonedFloatArray(rng: () => number, length: number, stride: number): Float32Array {
  const arr = new Float32Array(length);
  for (let i = 0; i < length; i += 1) {
    arr[i] = i % stride === 0 ? pick(rng, BAD_NUMS) : (rng() * 2 - 1) * 0.4;
  }
  return arr;
}

function assertUnitFinite(value: number): void {
  expect(Number.isFinite(value) && value >= 0 && value <= 1).toBe(true);
}

function stepMouthTrial(rng: () => number, trial: number, frame: Float32Array, badRate: number, prior: ReturnType<typeof initialMouthState>) {
  const spec = buildPoisonedFloatArray(rng, 1024, 19);
  const next = estimateMouth(frame, spec, trial % 2 === 0 ? badRate : 48000, {
    open: trial % 7 === 0 ? Number.NaN : prior.open,
    form: trial % 11 === 0 ? Number.POSITIVE_INFINITY : prior.form,
    peak: trial % 13 === 0 ? Number.NaN : prior.peak,
    floor: trial % 17 === 0 ? Number.NEGATIVE_INFINITY : prior.floor,
  });
  assertUnitFinite(next.reading.open);
  assertUnitFinite(next.reading.form);
  expect(Number.isFinite(next.state.peak) && Number.isFinite(next.state.floor)).toBe(true);
  return next.state;
}

function stepAnimationTrial(
  rng: () => number,
  trial: number,
  now: number,
  idleState: ReturnType<typeof initialIdleLife>,
  rigClock: typeof initialRigClock,
) {
  const stepped = stepIdleLife(
    idleState,
    { phase: trial % 2 === 0 ? 'thinking' : 'speaking', mood: 'cheerful', outputLevel: pick(rng, [...BAD_NUMS, 0.3]), inputLevel: 0, reducedMotion: false, playing: trial % 2 === 1 },
    now,
    () => (trial % 5 === 0 ? pick(rng, BAD_NUMS) : rng()),
  );
  assertUnitFinite(stepped.life.blink);
  expect(Number.isFinite(stepped.life.gaze.x) && Math.abs(stepped.life.gaze.x) <= 1).toBe(true);
  expect(Number.isFinite(stepped.life.gaze.y) && Math.abs(stepped.life.gaze.y) <= 1).toBe(true);
  expect(Number.isFinite(stepped.life.breath) && Number.isFinite(stepped.life.sway) && Number.isFinite(stepped.life.moodWeight)).toBe(true);

  const nextClock = stepRigClock(
    rigClock,
    { phase: trial % 4 === 0 ? 'idle' : 'thinking', activity: null, outcome: trial % 7 === 0 ? 'error' : null },
    now,
    {
      oneShotMs: { waking: pick(rng, [...BAD_NUMS, 500]), error: Number.POSITIVE_INFINITY },
      sleepAfterMs: pick(rng, [...BAD_NUMS, 60_000]),
      roam: { afterMs: pick(rng, [...BAD_NUMS, 5000]), unitMs: pick(rng, [...BAD_NUMS, 1000]) },
    },
  );
  expect(nextClock.oneShotUntil).not.toBe(Number.POSITIVE_INFINITY);
  const pos = rigTravelAt(nextClock, now);
  expect(Number.isFinite(pos.x) && pos.x >= -1 && pos.x <= 1).toBe(true);
  expect(Number.isFinite(rigRoamDueAt(nextClock, { roam: { afterMs: Number.POSITIVE_INFINITY, unitMs: 100 } }))).toBe(true);
  return { idleState: stepped.state, rigClock: nextClock };
}

  test('audio DSP and animation reducers stay finite and bounded under NaN/Inf poisoning (384 trials)', async () => {
    const rng = mulberry32(0x6203_c33e);
    let mouthState = initialMouthState();
    let idleState = initialIdleLife(Number.NaN);
    let rigClock = initialRigClock;

    for (let trial = 0; trial < 384; trial += 1) {
      const badRate = pick(rng, [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 0, -48000]);
      const frame = buildPoisonedFloatArray(rng, 2048, 37);
      expect(estimateBands(frame, badRate)).toBeNull();
      const bands = estimateBands(frame, 48000);
      expect(bands).not.toBeNull();
      for (const b of bands!) assertUnitFinite(b);

      expect(estimatePitch(frame, badRate)).toBeNull();
      const pitch = estimatePitch(frame, 48000);
      expect(pitch === null || Number.isFinite(pitch)).toBe(true);

      mouthState = stepMouthTrial(rng, trial, frame, badRate, mouthState);
      const shape = mouthShape(pick(rng, BAD_NUMS), 1);
      expect(shape === 0 || shape === 1 || shape === 2).toBe(true);
      expect(visemeFor(Number.NaN, Number.NaN)).toBeNull();
      for (const m of magnitudeSpectrum(frame.subarray(0, 256))) expect(Number.isFinite(m)).toBe(true);

      const now = trial % 3 === 0 ? pick(rng, BAD_NUMS) : trial * 33;
      ({ idleState, rigClock } = stepAnimationTrial(rng, trial, now, idleState, rigClock));
    }

    const pcm = new Int16Array(float32ToPcm16(new Float32Array([Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 0.5])));
    expect([pcm[0], pcm[1], pcm[2]]).toEqual([0, 0, 0]);
    const player = new StreamingAudioPlayer();
    expect(await player.enqueuePcm16('YWJjZGU=', 24000, 't-1', '0')).toBeUndefined();
    expect(await player.enqueuePcm16('AAAA', Number.NaN, 't-1', '0')).toBeUndefined();
    player.close();
  });

  test('bounded queues, turnLog caps, and reducer monotonicity under adversarial floods (384 trials)', () => {
    const rng = mulberry32(0x6204_d44f);
    const queue = new BrowserDictationQueue();
    queue.push('keep me', 1000);
    expect(queue.take(Number.NaN)).toBeNull();
    expect(queue.take(Number.NEGATIVE_INFINITY)).toBeNull();
    expect(queue.size).toBe(1);
    expect(queue.take(2000)).toBe('keep me');
    expect(queue.size).toBe(0);

    let bg = reduceBackgroundWorkReceipts(initialBackgroundWorkReceipts, { type: 'session', interactionMode: null, continuityId: 'c1' });
    let herdr = reduceHerdrAttention(initialHerdrAttention, { type: 'session', interactionMode: null, continuityId: 'c1' });
    let toolState = initialToolActivity;
    let log: TurnLog = initialTurnLog;

    for (let trial = 0; trial < 384; trial += 1) {
      const badGen = pick(rng, [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, 0, 1.5]);
      const bgBefore = bg;
      bg = reduceBackgroundWorkReceipts(bg, {
        type: 'background_work_settled',
        eventId: `fox9-bg-event-${String(trial).padStart(32, '0')}`,
        workId: `fox9-work-${String(trial % 4).padStart(32, '0')}`,
        continuityId: 'c1',
        state: 'completed',
        generation: badGen,
        settledAtMs: trial,
        payloadRetained: false,
      });
      expect(bg).toBe(bgBefore);

      const herdrBefore = herdr;
      const badHerdrGen = pick(rng, [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, 1.5]);
      herdr = reduceHerdrAttention(herdr, {
        type: 'herdr_agent_lifecycle',
        continuityId: 'c1',
        target: `t-${trial}`,
        paneId: `p-${trial}`,
        status: 'blocked',
        observerGeneration: badHerdrGen,
        observedAtMs: trial,
        fresh: true,
        terminal: false,
      });
      expect(herdr).toBe(herdrBefore);

      toolState = reduceToolActivity(toolState, { type: 'tool_receipt', requestId: 'r1', tool: 'pi_code_search', ok: false, ms: 5 }, pick(rng, BAD_NUMS));
      expect(Number.isFinite(toolState.errorUntil)).toBe(true);
      readToolActivity(toolState, pick(rng, BAD_NUMS));
      // SAFETY: adversarial runtime shape outside PanelShape union.
      expect(readPanelPending({ phase: 'failed', shape: 'constructor' as never, until: 9999 }, 100).show).toBe('none');
      expect(panelLive({ expiresAtMs: Number.NaN }, 100)).toBe(false);

      const poison = pick(rng, ANSI_AND_BIDI);
      log = reduceTurnLog(log, {
        type: 'render',
        render: { renderId: `park-${trial}`, kind: 'card.v1', data: {}, status: 'complete', ttlMs: 1000, turnId: null },
      }, trial * 10);
      expect(log.parkedPanels.length).toBeLessThanOrEqual(64);

      log = reduceTurnLog(log, {
        type: 'herdr_agent_lifecycle',
        continuityId: 'c1',
        target: `agent-${trial}-${poison}`,
        paneId: `pane-${trial}-${poison}`,
        status: 'working',
        observerGeneration: 1,
        observedAtMs: trial * 10,
        fresh: true,
        terminal: false,
      }, trial * 10);
      expect(log.jobs.length).toBeLessThanOrEqual(256);

      const beforeBadTime = log;
      log = reduceTurnLog(log, { type: 'typed_line', text: 'hello' }, Number.NaN);
      expect(log).toBe(beforeBadTime);

      if (trial % 2 === 0) {
        log = reduceTurnLog(log, {
          type: 'user_transcript',
          sessionId: 's1',
          text: `msg ${trial}`,
          final: true,
          replaces: { fromLine: Number.NaN, toLine: Number.NaN },
        }, trial * 10);
      }
      log = reduceTurnLog(log, {
        type: 'presence',
        presence: {
          bound: true, phase: 'thinking', radio_mode: 'off', idle_s: 0, anchor: null,
          last_activity_at_ms: 0, turn_id: 'turn-flood', source: 'operator', reason: 'brain_tool_started',
          seq: trial + 1, brain_tool: 'pi_code_search',
        },
      }, trial * 10);
      expect(log.turns.length).toBeLessThanOrEqual(TURN_LOG_MAX);
      for (const turn of log.turns) {
        expect(turn.actions.length).toBeLessThanOrEqual(128);
        expect(turn.panels.length).toBeLessThanOrEqual(64);
      }
    }

    for (const job of log.jobs) {
      expect(CONTROL_RE.test(job.label)).toBe(false);
      if (job.detail) expect(CONTROL_RE.test(job.detail)).toBe(false);
    }
    const lastTurn = log.turns.at(-1);
    if (lastTurn) expect(typeof turnText(lastTurn)).toBe('string');
    expect(BROWSER_DICTATION_QUEUE.maxLines).toBe(5);
  });

  test('speech slots, dictation, and reach door fail closed across 384 adversarial trials', () => {
    const rng = mulberry32(0x6205_e550);
    const basePins: DoorPins = {
      gateway: new Uint8Array(32).fill(1),
      port: 28844,
      pins: [{ sha256: new Uint8Array(32).fill(2), notAfter: 1_700_000_000 }],
    };

    for (let trial = 0; trial < 384; trial += 1) {
      const badRate = pick(rng, [-999, 0, Number.NaN, 44100, 1.5]);
      expect(() => createSpeechCapabilityOffer({ client_kind: 'browser', sample_rate: badRate, sample_rates: [16000] })).toThrow(SpeechSlotError);
      expect(() => createSpeechCapabilityOffer(/* SAFETY: test double supplies minimal fixture shape exercised by this test */ null as never)).toThrow(SpeechSlotError);
      expect(() => fallbackSlotToGateway(
        { stt_owner: 'client', tts_owner: 'gateway', turn_authority: 'gateway', stt_engine: 'web-speech', tts_engine: null, sample_rate: 16000, codec: 'pcm16', fallback_reasons: [], suppress_binary_pcm: false },
        'stt',
        /* SAFETY: test double supplies minimal fixture shape exercised by this test */ null as never,
      )).toThrow(SpeechSlotError);

      const partial = parseDictationPartial({
        type: 'dictation_partial',
        text: 'hello',
        stable_chars: pick(rng, [1.5, -1, 6, 1000, Number.NaN, Number.POSITIVE_INFINITY]),
      });
      expect(partial?.stableChars).toBeUndefined();

      const tidy = parseDictationTidy({
        type: 'dictation_tidy',
        request_id: 'r1',
        text: 'ok',
        guard: { kept_word_ratio: pick(rng, [-0.5, -100, Number.NaN, Number.NEGATIVE_INFINITY]) },
      });
      expect(tidy?.guard.keptWordRatio).toBe(0);

      const refused = encodeDictationInsertRefused('r1', { reason: 'bad reason\n', expected: 'bad/bundle', actual: 'also bad' });
      expect(refused.refused).toEqual({ reason: 'insert_failed' });

      expect(validPins(basePins, pick(rng, [Number.NaN, Number.NEGATIVE_INFINITY, Number.POSITIVE_INFINITY, -1]))).toEqual([]);
      expect(isDoorWay({ relayed: false, via: 'webtransport', host: pick(rng, ['evil.test/path', 'u@evil.test', 'a b', 'host\n', '']) })).toBe(false);
    }

    const offer = reduceBrowserSttOffer({ offered: false, reason: null, sessionId: null }, {
      type: 'stt_error',
      sttError: /* SAFETY: test double supplies minimal fixture shape exercised by this test */ null as never,
    });
    expect(offer.offered).toBe(false);
    const attemptState = reduceLinkState({ ...INITIAL_LINK_STATE, attempt: Number.NaN }, { type: 'reconnecting', attempt: Number.NaN, delayMs: 2000 }, 5000);
    expect(attemptState.attempt).toBe(1);
    expect(linkWord({ ...attemptState, attempt: 2.9 }, 5000)).toBe('reconnecting · attempt 2, next in 2 s');
  });

  test('VoiceGatewayClient survives 320 randomized malformed frames and lifecycle restarts', async () => {
    const rng = mulberry32(0x6206_f661);
    installHarnessGlobals();
    try {
      const client = registerHarnessClient(new VoiceGatewayClient({
        url: 'ws://127.0.0.1:8780',
        routes: ['ws://127.0.0.1:8780', 'ws://127.0.0.1:8781'],
        clientId: 'fv62',
        agent: 'operator',
        chipTap: true,
        livenessProbeIdleMs: Number.POSITIVE_INFINITY,
        livenessTimeoutMs: Number.NaN,
        helloTimeoutMs: Number.POSITIVE_INFINITY,
      }));
      const events: VoiceClientEvent[] = [];
      client.onEvent((ev) => { events.push(ev); });
      client.connect();
      expect(harnessSockets().length).toBe(2);
      client.newSession();
      expect(harnessSockets()[0]!.closes.length).toBeGreaterThanOrEqual(1);
      expect(harnessSockets()[1]!.closes.length).toBeGreaterThanOrEqual(1);
      client.dispose();

      for (let batch = 0; batch < 16; batch += 1) {
        const c = registerHarnessClient(new VoiceGatewayClient({
          url: 'ws://127.0.0.1:8780',
          clientId: 'fv62',
          agent: 'operator',
          chipTap: true,
          livenessProbeIdleMs: 0,
          helloTimeoutMs: 0,
        }));
        c.onEvent((ev) => { events.push(ev); });
        c.connect();
        const socket = harnessSockets().at(-1)!;
        socket.onopen?.();
        Object.assign(c, { handshakeStage: 'accepted', sessionId: 's-fv62', gatewayFeatures: new Set(['chip_tap']) });
        expect(c.tapChip(-1, 'run_as_turn')).toBe(false);
        expect(c.tapChip(1.5, 'run_as_turn')).toBe(false);
        expect(c.sendMoodFeedback('', 'fits')).toBe(false);
        expect(c.sendVadHint(true, Number.NaN)).toBe(true);
        expect(JSON.parse(socket.sentRaw.at(-1)!).confidence).toBeNull();

        for (let i = 0; i < 20; i += 1) {
          const kind = (batch * 20 + i) % 10;
          let payload: unknown;
          if (kind === 0) payload = JSON.stringify({ type: 'audio_chunk', turn_id: 't1', index: '0', byte_len: -4, sample_rate_hz: 0, channels: 0 });
          else if (kind === 1) payload = JSON.stringify({ type: 'voice_profiles_available', personas: [null, 42, { id: 'p1', display_name: 'P', voices: [null] }], current_persona: 9, current_voice: null });
          else if (kind === 2) payload = JSON.stringify({ type: 'herdr_agent_lifecycle', continuity_id: 'c1', target: 'a', pane_id: 'p', status: 'working', observer_generation: Number.NaN, observed_at_ms: -5, fresh: true, terminal: false });
          else if (kind === 3) payload = JSON.stringify({ type: 'brain_ui_request', method: 123, title: null, timeout_ms: -10 });
          else if (kind === 4) payload = JSON.stringify({ type: 'user_transcript', session_id: 's-fv62', text: null, final: 'yes', replaces: { from_line: -1, to_line: -2 } });
          else if (kind === 5) payload = JSON.stringify({ type: 'assistant_delta', turn_id: 't1', delta: 42 });
          else if (kind === 6) payload = JSON.stringify({ type: 'reading_progress', entry_id: 'e1', state: 'reading', cursor: -1, segments: 5, words_total: -1, words_remaining: 0, position: '0/5' });
          else if (kind === 7) payload = JSON.stringify({ type: 'tool_receipt', request_id: 'r1', tool: 'x', ok: 'yes', ms: -1 });
          else if (kind === 8) payload = JSON.stringify({ type: 'playback_resumed', replayed: 'bad' });
          else payload = { invalidBinary: pick(rng, BAD_NUMS) };
          socket.receiveRaw(payload);
        }
        await flushHarnessTick();
        c.dispose();
      }
    } finally {
      restoreHarnessGlobals();
    }
  });
});
