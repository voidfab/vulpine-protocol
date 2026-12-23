import { describe, expect, test } from 'bun:test';
import {
  BrowserDictationQueue,
  INITIAL_CLOSE_POLICY_STATE,
  INITIAL_HARDPOINT_TRANSITION_STATE,
  INITIAL_LINK_HEALTH_TRACKER,
  INITIAL_LINK_STATE,
  LinkTracker,
  MicrophonePcmStreamer,
  OWNER_FILE_MALFORMED,
  OwnerFileError,
  PathSelector,
  SpeechSlotError,
  StreamingAudioPlayer,
  VoiceGatewayClient,
  WakeDetector,
  appendVoiceDiagnostic,
  avatarForwardedEvent,
  avatarForwardedLine,
  brainContextEvent,
  canonicalOwnerGatewayUrl,
  clientSttControl,
  createBrowserSttLoader,
  createNegotiationPolicy,
  createSlotAssignment,
  createSpeechCapabilityOffer,
  createWebStorageOwnerStore,
  defaultLinkPolicy,
  defaultPathHysteresisPolicy,
  defaultWakePolicy,
  directVerbRow,
  directVerbsEvent,
  encodeDictationErased,
  encodeDictationHold,
  encodeDictationInsertRefused,
  evaluateGatewayClose,
  fallbackSlotToGateway,
  gatewayErrorEvent,
  gatewayRouteKind,
  helloClientVersion,
  initialBrowserSttOffer,
  insertProofFrom,
  insertRefusalFrom,
  linkFailureLine,
  linkTick,
  liveSessionRow,
  liveSessionsEvent,
  observedCoreEvent,
  ownerFileReceiptFor,
  parseDictationPartial,
  parseDictationReview,
  parseDictationText,
  parseDictationTidy,
  parseHardpointModelOption,
  parseHardpointSlotSnapshot,
  parseOwnerFile,
  parseSttLoadState,
  parseSttRecovered,
  parseUpdateNeeded,
  reduceBrowserSttOffer,
  reduceHardpointTransition,
  reduceLinkState,
  selectHardpointTransitionView,
  serializeVoiceDiagnostics,
  subscribeWebPush,
  summarizeHardpointSlotHealth,
  voiceEventDiagnosticData,
  webPushMissing,
  type PushRegistration,
  type VoiceClientEvent,
} from '../src/index';
import {
  computeReferencePlayoutStamp,
  findReferenceOwner,
  mixPlaybackReferenceWindow,
  type PlaybackHistoryEntry,
} from '../src/audioPipeline';
import { MAX_TIMER_DELAY_MS, brainUiEvent, normalizePersonas } from '../src/observedEvents';
import { observedAnswerControl } from '../src/observedAnswer';
import {
  avatarReceipt,
  avatarReceiptControl,
  avatarRigLine,
  deviceAudioReportControl,
  estimateBands,
  estimateMouth,
  footprintReportControl,
  initialHerdrAttention,
  initialIdleLife,
  initialRigClock,
  initialToolActivity,
  initialTurnLog,
  malformedRenderReceipt,
  mediaRouteReportControl,
  parseRenderFrame,
  readToolActivity,
  reduceHerdrAttention,
  reduceToolActivity,
  reduceTurnLog,
  renderReceiptControl,
  rigReportControl,
  rigReportLine,
  sameAvatarVocabulary,
  screenContextReportControl,
  seededRng,
  sidecarReportControl,
  stepIdleLife,
  stepRigClock,
  toolLabel,
} from '../src/presentation';
import { parseStateSnapshotEvent } from '../src/wireBounds';
import { MicEncoder, OPUS_FRAME_SAMPLES, ReplyDecoder, opusSupport } from '../src/reach/doorOpus';
import { rememberedFirst, usableWay, type DoorWay } from '../src/reach/doorRemember';
import {
  MEDIA_KIND_MIC,
  ReplyFence,
  decodeMediaFrame,
  decodeRtcFrame,
  encodeAnswer,
  encodeAssertion,
  encodeMediaFrame,
  encodeRtcFrame,
  pinsStatement,
  validPins,
} from '../src/reach/doorWire';
import { hasUnsafeControlOrInvisible, isBoundedSingleLineWord, stripUnsafeEscapesAndInvisibles } from '../src/textBoundary';
import { isValidWebPushEndpoint, webPushKeyBytes, webPushKeyEvent } from '../src/webPush';

const VALID_OWNER = {
  owner_id: '7c1e3f0a-5b2d-4c8e-9f10-2a3b4c5d6e7f',
  resume_token: 'ab'.repeat(32),
};

const VALID_PUSH_KEY = Buffer.from([4, ...Array.from({ length: 64 }, (_, at) => at)]).toString('base64url');
const ZERO_WIDTH_AND_BOM = ['\u200b', '\u200c', '\u200d', '\ufeff', '\u2060', '\u00ad'] as const;
const BIDI_OVERRIDES = ['\u200e', '\u200f', '\u202a', '\u202e', '\u2066', '\u2069', '\u061c'] as const;

describe('closePolicy hardening', () => {
  test('strips OSC, DCS/SOS/PM/APC, screen title, nested smuggling, bidi, and zero-width/BOM', () => {
    const cases: Array<[string, string]> = [
      ['\u001b]0;evil-title\u0007peer replaced', 'peer replaced'],
      ['\u001b]2;evil-st\u001b\\peer replaced', 'peer replaced'],
      ['\u009d0;c1-osc\u009cpeer replaced', 'peer replaced'],
      ['peer replaced\u001b]0;unterminated', 'peer replaced'],
      ['\u001bP1$rpayload\u001b\\peer replaced', 'peer replaced'],
      ['\u001bXsos-data\u001b\\peer replaced', 'peer replaced'],
      ['\u001b^pm-data\u001b\\peer replaced', 'peer replaced'],
      ['\u001b_apc-data\u001b\\peer replaced', 'peer replaced'],
      ['\u001bkscreen-title\u001b\\peer replaced', 'peer replaced'],
      ['\u001b[3\u001b]0;smuggled\u00071mpeer replaced', 'peer replaced'],
      ['\u001b]0;outer\u001b]0;inner\u0007tail\u0007peer replaced', 'peer replaced'],
      ['\u001bPhead\u001b[31mred\u001b\\peer replaced', 'peer replaced'],
      ['\u001bPhead\u001b]0;osc\u0007tail\u001b\\peer replaced', 'peer replaced'],
      ['\u001b\u200b[31mpeer replaced', 'peer replaced'],
      ['\u001b(B\u001bcpeer replaced\u001b', 'peer replaced'],
      [`${BIDI_OVERRIDES.join('')}${ZERO_WIDTH_AND_BOM.join('')}peer\u202ereplaced\u200b`, 'peerreplaced'],
    ];

    for (const [reason, expected] of cases) {
      const outcome = evaluateGatewayClose(INITIAL_CLOSE_POLICY_STATE, {
        code: 4409,
        reason,
        heartbeatFastRetryUsed: false,
      });
      expect(outcome.action).toBe('stand_down');
      if (outcome.action === 'stand_down') {
        expect(outcome.refused.detail).toBe(expected);
      }
    }

    const emptyAfterStrip = evaluateGatewayClose(INITIAL_CLOSE_POLICY_STATE, {
      code: 4409,
      reason: '\u001b]0;only-osc\u0007\u001bPonly-dcs\u001b\\\u202e\u200b\ufeff   ',
      heartbeatFastRetryUsed: false,
    });
    expect(emptyAfterStrip.action).toBe('stand_down');
    if (emptyAfterStrip.action === 'stand_down') {
      expect(emptyAfterStrip.refused.detail).toBe('superseded');
    }

    const capped = evaluateGatewayClose(INITIAL_CLOSE_POLICY_STATE, {
      code: 4426,
      reason: `\u001b]0;hdr\u0007${'a'.repeat(200)}`,
      heartbeatFastRetryUsed: false,
    });
    expect(capped.action).toBe('stand_down');
    if (capped.action === 'stand_down') {
      expect(capped.refused.detail).toBe('a'.repeat(123));
    }
  });

  test('sanitizes corrupted consecutiveRefusals so repeated 4401/4403 still stands down', () => {
    for (const bad of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -5, 1.5]) {
      const first = evaluateGatewayClose(
        { consecutiveRefusals: bad, standDown: null },
        { code: 4401, reason: 'denied', heartbeatFastRetryUsed: false },
      );
      expect(first.action).toBe('retry');
      expect(first.state.consecutiveRefusals).toBe(1);

      const second = evaluateGatewayClose(first.state, {
        code: 4403,
        reason: 'forbidden',
        heartbeatFastRetryUsed: false,
      });
      expect(second.action).toBe('stand_down');
      expect(second.state.consecutiveRefusals).toBe(2);
    }

    const clamped = evaluateGatewayClose(
      { consecutiveRefusals: 1_000_000, standDown: null },
      { code: 4401, reason: 'denied', heartbeatFastRetryUsed: false },
    );
    expect(clamped.action).toBe('stand_down');
    expect(clamped.state.consecutiveRefusals).toBeLessThanOrEqual(101);
  });
});

describe('webPush boundary hardening', () => {
  test('webPushKeyBytes rejects non-string inputs', () => {
    for (const bad of [null, undefined, 42, {}, [], { toString: () => VALID_PUSH_KEY }]) {
      expect(() =>
        webPushKeyBytes(/* SAFETY: testing runtime rejection of non-string inputs */ bad as never),
      ).toThrow('web_push_key_invalid');
    }
  });

  test('subscribeWebPush fails closed on invalid held and made endpoints', async () => {
    const keyBytes = webPushKeyBytes(VALID_PUSH_KEY);
    const badEndpoints: unknown[] = [
      '',
      null,
      undefined,
      123,
      'http://push.example/send/1',
      'ws://push.example/send/1',
      'javascript:alert(1)',
      'not-a-url',
      'https://user@push.example/send/1',
      'https://user:pass@push.example/send/1',
      'https://push.example/send/\n1',
      'https://push.example/send/\u202e1',
      'https://push.example/send/\u200b1',
      'https://push.example/send/\ufeff1',
      'https://push.example/send/\u20601',
      'https://push.example/send/\u00ad1',
      ' https://push.example/send/1 ',
      `https://push.example/${'a'.repeat(2030)}`,
    ];

    for (const endpoint of badEndpoints) {
      const heldReg: PushRegistration = {
        pushManager: {
          getSubscription: async () => ({
            endpoint: /* SAFETY: testing runtime rejection of malformed endpoint */ endpoint as never,
            options: { applicationServerKey: keyBytes.buffer },
            unsubscribe: async () => true,
          }),
          subscribe: async () => {
            throw new Error('should not subscribe');
          },
        },
      };
      await expect(subscribeWebPush(heldReg, VALID_PUSH_KEY)).rejects.toThrow('web_push_endpoint_invalid');

      const madeReg: PushRegistration = {
        pushManager: {
          getSubscription: async () => null,
          subscribe: async () => ({
            endpoint: /* SAFETY: testing runtime rejection of malformed endpoint */ endpoint as never,
            options: { applicationServerKey: keyBytes.buffer },
            unsubscribe: async () => true,
          }),
        },
      };
      await expect(subscribeWebPush(madeReg, VALID_PUSH_KEY)).rejects.toThrow('web_push_endpoint_invalid');
    }

    const maxValid = `https://push.example/${'a'.repeat(2048 - 'https://push.example/'.length)}`;
    const validReg: PushRegistration = {
      pushManager: {
        getSubscription: async () => null,
        subscribe: async () => ({
          endpoint: maxValid,
          options: { applicationServerKey: keyBytes.buffer },
          unsubscribe: async () => true,
        }),
      },
    };
    expect(await subscribeWebPush(validReg, VALID_PUSH_KEY)).toBe(maxValid);
  });
});

describe('observedAnswer, versionFloor, and ownerStore hardening', () => {
  test('observedAnswerControl rejects zero-width/BOM and whitespace-only sessionId', () => {
    for (const ch of ZERO_WIDTH_AND_BOM) {
      expect(observedAnswerControl(`g1${ch}`, 'yes', VALID_OWNER)).toBeNull();
    }
    for (const blank of [' ', '   ', '\u00a0', '\t\n']) {
      expect(observedAnswerControl(blank, 'yes', VALID_OWNER)).toBeNull();
    }
    expect(observedAnswerControl('g1', '🦊'.repeat(1000), VALID_OWNER)).not.toBeNull();
    expect(observedAnswerControl('g1', '🦊'.repeat(1001), VALID_OWNER)).toBeNull();
  });

  test('versionFloor rejects zero-width/BOM in product, version, floor, and min_gateway', () => {
    for (const ch of ZERO_WIDTH_AND_BOM) {
      expect(
        parseUpdateNeeded({
          side: 'client',
          product: `glyph${ch}`,
          version: '0.1.0',
          floor: '0.2.0',
          update_via: 'sparkle',
        }),
      ).toBeNull();
      expect(
        parseUpdateNeeded({
          side: 'client',
          product: 'glyph',
          version: `0.1.0${ch}`,
          floor: '0.2.0',
          update_via: 'sparkle',
        }),
      ).toBeNull();
      expect(
        parseUpdateNeeded({
          side: 'client',
          product: 'glyph',
          version: '0.1.0',
          floor: `0.2.0${ch}`,
          update_via: 'sparkle',
        }),
      ).toBeNull();
      expect(helloClientVersion({ product: `glyph${ch}`, version: '0.1.0', update_via: 'sparkle' })).toBeNull();
      expect(helloClientVersion({ product: 'glyph', version: `0.1.0${ch}`, update_via: 'sparkle' })).toBeNull();
      expect(
        helloClientVersion({
          product: 'glyph',
          version: '0.1.0',
          min_gateway: `0.1.0${ch}`,
          update_via: 'sparkle',
        }),
      ).toEqual({ product: 'glyph', version: '0.1.0', update_via: 'sparkle' });
    }
  });

  test('ownerStore rejects zero-width/BOM in gateway URL and scope, and whitespace-only scope', () => {
    const dummyStorage = () => ({ getItem: () => null, setItem() {} });
    for (const ch of ZERO_WIDTH_AND_BOM) {
      expect(() => canonicalOwnerGatewayUrl(`ws://127.0.0.1:8780/${ch}`)).toThrow('owner_gateway_url_invalid');
      expect(() => createWebStorageOwnerStore(dummyStorage, `scope${ch}`)).toThrow('owner_store_scope_invalid');
    }
    for (const blank of [' ', '   ', '\u00a0']) {
      expect(() => createWebStorageOwnerStore(dummyStorage, blank)).toThrow('owner_store_scope_invalid');
    }
  });
});

describe('liveSessions, sessionFacts, and presentation boundary hardening', () => {
  const UNSAFE_MARKERS = [...ZERO_WIDTH_AND_BOM, ...BIDI_OVERRIDES, '\u0007', '\u009b'] as const;

  test('liveSessions rejects zero-width/BOM, bidi, and C0/C1 in session rows and forwarded events', () => {
    for (const ch of UNSAFE_MARKERS) {
      expect(liveSessionRow({ session_id: `s1${ch}`, phase: 'listening' })).toBeNull();
      expect(liveSessionRow({ session_id: 's1', phase: `listening${ch}` })).toBeNull();
      const row = liveSessionRow({
        session_id: 's1',
        phase: 'listening',
        role: `full${ch}`,
        kind: `overlay${ch}`,
        observing: `s0${ch}`,
        client: `glyph${ch}`,
        room: `office${ch}`,
      });
      expect(row).toEqual({
        sessionId: 's1',
        role: null,
        kind: null,
        textOnly: false,
        observing: null,
        phase: 'listening',
        observable: false,
        client: null,
      });

      const list = liveSessionsEvent({
        type: 'live_sessions',
        sessions: [{ session_id: 's1', phase: 'listening' }],
        own_session: `s1${ch}`,
        request_id: `req${ch}`,
      });
      expect(list.ownSession).toBeNull();
      expect(list.requestId).toBeNull();

      const forwarded = avatarForwardedEvent({
        type: 'avatar_forwarded',
        session_id: `vigil${ch}`,
        outcome: `routed${ch}`,
        action_id: `a1${ch}`,
        receipt: `drawn${ch}`,
        reason: `no_rig${ch}`,
      });
      expect(forwarded).toEqual({
        type: 'avatar_forwarded',
        sessionId: 'unknown',
        outcome: 'gone',
        actionId: null,
        receipt: null,
        reason: null,
      });

      expect(
        avatarForwardedLine({
          type: 'avatar_forwarded',
          sessionId: `vigil${ch}`,
          outcome: 'refused',
          actionId: null,
          receipt: null,
          reason: `bad${ch}`,
        }),
      ).toEqual({ ok: false, line: "refused: unknown's router refused it (refused)" });
    }
  });

  test('sessionFacts rejects zero-width/BOM, bidi, and C0/C1 in direct_verbs fields', () => {
    const base = {
      id: 'sitrep',
      what: 'Speaks status.',
      phrases: ['sitrep'],
      enabled: 'on',
      when: 'always',
      uses_30d: 1,
    };
    for (const ch of UNSAFE_MARKERS) {
      expect(directVerbRow({ ...base, id: `sitrep${ch}` })).toBeNull();
      expect(directVerbRow({ ...base, what: `Speaks${ch} status.` })).toBeNull();
      expect(directVerbRow({ ...base, when: `always${ch}` })).toBeNull();
      expect(directVerbRow({ ...base, phrases: [`sitrep${ch}`] })).toBeNull();
      expect(directVerbRow({ ...base, phrases: [`bad${ch}`, 'clean'] })?.phrases).toEqual(['clean']);
      expect(directVerbsEvent({ type: 'direct_verbs', verbs: [{ ...base, id: `bad${ch}` }] })).toBeNull();
    }
  });

  test('avatarReceipt and avatarReceiptControl reject zero-width/BOM, bidi, and C0/C1', () => {
    const declared = { actions: ['set_expression', 'play_animation', 'set_state', 'focus'] as const };
    for (const ch of UNSAFE_MARKERS) {
      expect(avatarReceipt({ type: 'set_expression', expression: `happy${ch}` }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'set_expression',
        argument: null,
      });
      expect(avatarReceipt({ type: 'play_animation', animation: `idle${ch}` }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'play_animation',
        argument: null,
      });
      expect(avatarReceipt({ type: 'set_state', state: `thinking${ch}` }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'set_state',
        argument: null,
      });
      expect(avatarReceipt({ type: 'focus', target: `user${ch}` }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'focus',
        argument: null,
      });
      expect(
        avatarReceiptControl(`act-${ch}1`, { outcome: 'applied', verb: 'set_state', argument: 'thinking' }, declared),
      ).toBeNull();
    }
  });

  test('rigLine and rigReport reject zero-width/BOM, bidi, and C0/C1 in rig words', () => {
    for (const ch of UNSAFE_MARKERS) {
      expect(
        avatarRigLine({
          kind: 'face',
          manifest_id: `${ch}stackchan`,
          state: `sleepy${ch}`,
          drawn_as: `sad${ch}`,
        }),
      ).toBe('rig: face');
      expect(
        avatarRigLine({
          kind: 'face',
          manifest_id: 'stackchan',
          state: 'sleepy',
          drawn_as: `sad${ch}`,
        }),
      ).toBe('rig: stackchan · face · sleepy');

      expect(rigReportControl({ kind: 'clip', manifestId: `vulpi${ch}` })).toBeNull();
      expect(rigReportControl({ kind: 'clip', state: `idle${ch}` })).toBeNull();
      expect(rigReportControl({ kind: 'face', drawnAs: `sad${ch}` })).toBeNull();
      expect(
        rigReportControl({ kind: 'face', state: 'sleepy', mood: { name: `calm${ch}`, foldsTo: 'idle' } }),
      ).toEqual({ type: 'rig_report', kind: 'face', state: 'sleepy' });
      expect(
        rigReportControl({ kind: 'face', state: 'sleepy', mood: { name: 'calm', foldsTo: `idle${ch}` } }),
      ).toEqual({ type: 'rig_report', kind: 'face', state: 'sleepy' });
    }
  });

  test('linkFailureLine and turnLog strip nested CSI-in-OSC, screen title, and zero-width-split escapes', () => {
    const unreachable = reduceLinkState(INITIAL_LINK_STATE, { type: 'error', reason: 'unreachable' }, 1_000);
    const smuggledCases: Array<[string, string]> = [
      ['\u001b[3\u001b]0;smuggled\u00071mclean', 'clean'],
      ['\u001b]0;outer\u001b[31minner\u0007clean', 'clean'],
      ['\u001bkscreen-title\u001b\\clean', 'clean'],
      ['\u001b\u200b[31mclean', 'clean'],
      ['\u001b\ufeff]0;bom-osc\u0007clean', 'clean'],
      ['\u001bPhead\u001b]0;osc\u0007tail\u001b\\clean', 'clean'],
      ['a\u2028b\u2029c\u200b\ufeff', 'abc'],
    ];

    for (const [payload, expected] of smuggledCases) {
      expect(linkFailureLine(unreachable, `ws://127.0.0.1:8780/${payload}`, 1_000)).toBe(
        `No gateway answered at ws://127.0.0.1:8780/${expected}.`,
      );
      expect(linkFailureLine(unreachable, payload, 1_000)).toBe(`No gateway answered at ${expected}.`);

      const log = reduceTurnLog(
        initialTurnLog,
        {
          type: 'reading_progress',
          entryId: 'e1',
          state: 'reading',
          title: payload,
          cursor: 0,
          segments: 1,
          wordsTotal: 10,
          wordsRemaining: 10,
          position: payload,
        },
        1_000,
      );
      expect(log.jobs[0]?.label).toBe(`Reading · ${expected}`);
      expect(log.jobs[0]?.detail).toBe(expected);
    }

    const withNewlines = reduceTurnLog(
      initialTurnLog,
      {
        type: 'reading_progress',
        entryId: 'e2',
        state: 'reading',
        title: '\u001b[3\u001b]0;hdr\u00071mline1\nline2\tline3',
        cursor: 0,
        segments: 1,
        wordsTotal: 10,
        wordsRemaining: 10,
        position: 'p1\r\np2',
      },
      1_000,
    );
    expect(withNewlines.jobs[0]?.label).toBe('Reading · line1 line2 line3');
    expect(withNewlines.jobs[0]?.detail).toBe('p1 p2');
  });

  test('rigReportControl and avatarRigLine share leading/trailing whitespace and separator parity', () => {
    for (const bad of [' vulpi', '\u00a0vulpi', 'vulpi ', 'vulpi\u2028v4', 'vulpi\u2029v4']) {
      expect(rigReportControl({ kind: 'clip', manifestId: bad })).toBeNull();
      expect(rigReportControl({ kind: 'clip', state: bad })).toBeNull();
      expect(rigReportControl({ kind: 'face', drawnAs: bad })).toBeNull();
      expect(rigReportControl({ kind: 'face', state: 'sleepy', mood: { name: bad, foldsTo: 'idle' } })).toEqual({
        type: 'rig_report',
        kind: 'face',
        state: 'sleepy',
      });
      expect(rigReportControl({ kind: 'face', state: 'sleepy', mood: { name: 'calm', foldsTo: bad } })).toEqual({
        type: 'rig_report',
        kind: 'face',
        state: 'sleepy',
      });
      expect(avatarRigLine({ kind: 'face', manifest_id: bad, state: bad, drawn_as: bad })).toBe('rig: face');
    }

    const valid = { kind: 'face' as const, manifestId: 'vulpi v4', state: 'sleepy', drawnAs: 'sad', decode: 'text' as const };
    const control = rigReportControl(valid);
    expect(control).toEqual({
      type: 'rig_report',
      kind: 'face',
      manifest_id: 'vulpi v4',
      state: 'sleepy',
      decode: 'text',
      drawn_as: 'sad',
    });
    expect(rigReportLine(valid)).toBe('rig: vulpi v4 · face · sleepy drawn as sad · text');
    expect(control?.type === 'rig_report' ? avatarRigLine(control) : null).toBe(
      'rig: vulpi v4 · face · sleepy drawn as sad · text',
    );
  });

  test('liveSessions, sessionFacts, and avatarReceipt reject padded whitespace and line separators while keeping code-point bounds', () => {
    const PADDED_OR_SEP = [' padded', '\u00a0padded', 'padded ', 'padded\u00a0', 'a\u2028b', 'a\u2029b'] as const;
    const baseVerb = {
      id: 'sitrep',
      what: 'Speaks status.',
      phrases: ['sit rep'],
      enabled: 'on',
      when: 'while a reading is open',
      uses_30d: 1,
    };
    const declared = { actions: ['set_expression', 'play_animation', 'set_state', 'focus'] as const };

    for (const bad of PADDED_OR_SEP) {
      expect(liveSessionRow({ session_id: bad, phase: 'listening' })).toBeNull();
      expect(liveSessionRow({ session_id: 's1', phase: bad })).toBeNull();
      expect(
        liveSessionRow({
          session_id: 's1',
          phase: 'listening',
          role: bad,
          kind: bad,
          observing: bad,
          client: bad,
          room: bad,
        }),
      ).toEqual({
        sessionId: 's1',
        role: null,
        kind: null,
        textOnly: false,
        observing: null,
        phase: 'listening',
        observable: false,
        client: null,
      });
      const list = liveSessionsEvent({
        type: 'live_sessions',
        sessions: [{ session_id: 's1', phase: 'listening' }],
        own_session: bad,
        request_id: bad,
      });
      expect(list.ownSession).toBeNull();
      expect(list.requestId).toBeNull();
      expect(
        avatarForwardedEvent({
          type: 'avatar_forwarded',
          session_id: bad,
          outcome: bad,
          action_id: bad,
          receipt: bad,
          reason: bad,
        }),
      ).toEqual({
        type: 'avatar_forwarded',
        sessionId: 'unknown',
        outcome: 'gone',
        actionId: null,
        receipt: null,
        reason: null,
      });
      expect(
        avatarForwardedLine({
          type: 'avatar_forwarded',
          sessionId: bad,
          outcome: 'refused',
          actionId: null,
          receipt: null,
          reason: bad,
        }),
      ).toEqual({ ok: false, line: "refused: unknown's router refused it (refused)" });

      expect(directVerbRow({ ...baseVerb, id: bad })).toBeNull();
      expect(directVerbRow({ ...baseVerb, what: bad })).toBeNull();
      expect(directVerbRow({ ...baseVerb, when: bad })).toBeNull();
      expect(directVerbRow({ ...baseVerb, phrases: [bad] })).toBeNull();
      expect(directVerbRow({ ...baseVerb, phrases: [bad, 'sit rep'] })?.phrases).toEqual(['sit rep']);

      expect(avatarReceipt({ type: 'set_expression', expression: bad }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'set_expression',
        argument: null,
      });
      expect(avatarReceipt({ type: 'play_animation', animation: bad }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'play_animation',
        argument: null,
      });
      expect(avatarReceipt({ type: 'set_state', state: bad }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'set_state',
        argument: null,
      });
      expect(avatarReceipt({ type: 'focus', target: bad }, declared)).toEqual({
        outcome: 'unsupported',
        verb: 'focus',
        argument: null,
      });
      expect(
        avatarReceiptControl(bad, { outcome: 'applied', verb: 'set_state', argument: 'thinking' }, declared),
      ).toBeNull();
    }

    const emoji32 = '🦊'.repeat(32);
    const emoji33 = '🦊'.repeat(33);
    const emoji64 = '🦊'.repeat(64);
    const emoji65 = '🦊'.repeat(65);

    expect(
      liveSessionRow({ session_id: emoji64, phase: 'listening', client: emoji32, room: emoji32 }),
    ).toEqual({
      sessionId: emoji64,
      role: null,
      kind: null,
      textOnly: false,
      observing: null,
      phase: 'listening',
      observable: false,
      client: emoji32,
      room: emoji32,
    });
    expect(liveSessionRow({ session_id: emoji65, phase: 'listening' })).toBeNull();
    expect(liveSessionRow({ session_id: 's1', phase: 'listening', client: emoji33, room: emoji33 })).toEqual({
      sessionId: 's1',
      role: null,
      kind: null,
      textOnly: false,
      observing: null,
      phase: 'listening',
      observable: false,
      client: null,
    });

    expect(directVerbRow({ ...baseVerb, id: emoji32, phrases: [emoji64] })).toEqual({
      id: emoji32,
      what: 'Speaks status.',
      phrases: [emoji64],
      enabled: 'on',
      when: 'while a reading is open',
      uses30d: 1,
    });
    expect(directVerbRow({ ...baseVerb, id: emoji33 })).toBeNull();
    expect(directVerbRow({ ...baseVerb, phrases: [emoji65] })).toBeNull();

    expect(avatarReceipt({ type: 'set_state', state: emoji64 }, declared)).toEqual({
      outcome: 'applied',
      verb: 'set_state',
      argument: emoji64,
    });
    expect(avatarReceipt({ type: 'set_state', state: emoji65 }, declared)).toEqual({
      outcome: 'unsupported',
      verb: 'set_state',
      argument: null,
    });
    expect(
      avatarReceiptControl(emoji64, { outcome: 'applied', verb: 'set_state', argument: 'thinking' }, declared),
    ).toEqual({
      type: 'avatar_receipt',
      action_id: emoji64,
      verb: 'set_state',
      outcome: 'drawn',
    });
    expect(
      avatarReceiptControl(emoji65, { outcome: 'applied', verb: 'set_state', argument: 'thinking' }, declared),
    ).toBeNull();
  });

  test('textBoundary and aligned diagnostic/background/hardpoint boundaries reject and strip all zero-width/invisible formatters', () => {
    for (const ch of ZERO_WIDTH_AND_BOM) {
      expect(hasUnsafeControlOrInvisible(`ok${ch}id`)).toBe(true);
      expect(isBoundedSingleLineWord(`ok${ch}id`, 64)).toBe(false);
      expect(stripUnsafeEscapesAndInvisibles(`a${ch}b`)).toBe('ab');
      expect(stripUnsafeEscapesAndInvisibles(`\u001b${ch}[31mclean`)).toBe('clean');
      expect(stripUnsafeEscapesAndInvisibles(`\u001b${ch}]0;smuggled\u0007clean`)).toBe('clean');

      const diag = appendVoiceDiagnostic([], `src${ch}1`, `\u001b${ch}[31mev`, { [`k${ch}`]: `\u001b${ch}]0;hdr\u0007ok${ch}` }, 1_000, 10);
      expect(diag[0]?.source).toBe('src1');
      expect(diag[0]?.event).toBe('ev');
      expect(diag[0]?.data).toEqual({ k: 'ok' });

      expect(
        observedCoreEvent({
          type: 'background_work_settled',
          event_id: `fox9-bg-event-${'a'.repeat(32)}`,
          work_id: `fox9-work-${'b'.repeat(32)}`,
          continuity_id: `cont${ch}1`,
          state: 'completed',
          generation: 1,
          settled_at_ms: 100,
          payload_retained: false,
        }),
      ).toBeNull();

      expect(() =>
        parseHardpointModelOption({
          model_id: `model${ch}1`,
          provider: 'p',
          runtime: 'r',
          pin_status: 'pinned',
          compatible: true,
          is_attached: false,
        }),
      ).toThrow();
    }
  });

  test('prototype-inherited fields are ignored by STT parsers, linkState, and toolActivity', () => {
    const inheritedRecovered = Object.create({ type: 'stt_recovered', session_id: 'sess-1' });
    expect(parseSttRecovered(inheritedRecovered)).toBeNull();
    expect(parseSttRecovered([])).toBeNull();
    const ownTypeInheritedSession = Object.assign(Object.create({ session_id: 'spoofed' }), { type: 'stt_recovered' });
    expect(parseSttRecovered(ownTypeInheritedSession)).toEqual({});

    const inheritedLoading = Object.create({ type: 'stt_loading', session_id: 'sess-2' });
    expect(parseSttLoadState(inheritedLoading, 'stt_loading')).toBeNull();
    expect(parseSttLoadState([], 'stt_ready')).toBeNull();
    const ownReadyInheritedSession = Object.assign(Object.create({ session_id: 'spoofed' }), { type: 'stt_ready' });
    expect(parseSttLoadState(ownReadyInheritedSession, 'stt_ready')).toEqual({});

    const inheritedReconnect = Object.create({ type: 'reconnecting', attempt: 9, delayMs: 5000 });
    expect(reduceLinkState(INITIAL_LINK_STATE, inheritedReconnect, 1000)).toBe(INITIAL_LINK_STATE);
    const inheritedRefused = Object.assign(Object.create({ reason: 'superseded' }), { type: 'refused' });
    expect(reduceLinkState(INITIAL_LINK_STATE, inheritedRefused, 1000)).toBe(INITIAL_LINK_STATE);
    const hugeAttempt = reduceLinkState(INITIAL_LINK_STATE, { type: 'reconnecting', attempt: 1e30, delayMs: 2000 }, 1000);
    expect(hugeAttempt.attempt).toBe(Number.MAX_SAFE_INTEGER);

    const inheritedPresence = Object.create({ reason: 'brain_tool_started', brain_tool: 'pi_home_act' });
    const presenceEvt = Object.assign(JSON.parse('{"type":"presence"}'), { presence: inheritedPresence });
    expect(reduceToolActivity(initialToolActivity, presenceEvt, 1000)).toBe(initialToolActivity);

    const malformedReceipt = JSON.parse(
      JSON.stringify({ type: 'tool_receipt', requestId: 'r1', tool: 'pi_home_act', ok: false, code: 123, ms: 5 }),
    );
    const failed = reduceToolActivity(initialToolActivity, malformedReceipt, 1000);
    expect(failed.code).toBeNull();
    expect(readToolActivity(failed, 1000)).toEqual({ activity: 'home', word: 'home', tone: 'error' });
  });

  test('stepIdleLife recovers cleanly from backwards clock jumps without freezing blink, gaze, or done beat', () => {
    const rng = seededRng(11);
    const input = { phase: 'listening', mood: 'neutral', outputLevel: 0, inputLevel: 0, reducedMotion: false, playing: false };
    let state = initialIdleLife(100_000);
    // Speak then finish at t=100_000 to arm doneUntil (103_000), nextBlinkAt (>100_000), and gazeUntil (>100_000).
    state = stepIdleLife(state, { ...input, phase: 'speaking', playing: true }, 100_000, rng).state;
    state = stepIdleLife(state, input, 100_033, rng).state;
    expect(state.doneUntil).toBeGreaterThan(100_000);
    expect(state.nextBlinkAt).toBeGreaterThan(100_000);

    // Jump clock backwards by 60 seconds: doneUntil must clear and blink/gaze schedules must re-anchor near t=40_000.
    const jumped = stepIdleLife(state, input, 40_000, rng);
    expect(jumped.life.beat).toBeNull();
    expect(jumped.state.doneUntil).toBe(-1);
    expect(jumped.state.nextBlinkAt).toBeGreaterThanOrEqual(40_000);
    expect(jumped.state.nextBlinkAt).toBeLessThanOrEqual(46_000);
    expect(jumped.state.gazeUntil).toBeLessThanOrEqual(54_000);
  });

  test('clientSpeechSlots rejects prototype leaks, non-array iterables, sparse arrays, and invalid option types', () => {
    const protoOffer = Object.create({ client_kind: 'browser', codecs: ['pcm16'] });
    expect(() => createSpeechCapabilityOffer(protoOffer)).toThrow(SpeechSlotError);
    const protoEngineOffer = Object.assign(Object.create({ stt_engine: 'spoof', healthy: false }), { client_kind: 'browser' });
    const cleanOffer = createSpeechCapabilityOffer(protoEngineOffer);
    expect(cleanOffer.stt_engine).toBeNull();
    expect(cleanOffer.healthy).toBe(true);

    expect(() => createSpeechCapabilityOffer(JSON.parse('{"client_kind":"browser","codecs":"pcm16"}'))).toThrow(SpeechSlotError);
    expect(() => createSpeechCapabilityOffer(JSON.parse('{"client_kind":"browser","sample_rates":"16000"}'))).toThrow(SpeechSlotError);
    expect(() => createSpeechCapabilityOffer(JSON.parse('{"client_kind":"browser","stt_engine":123}'))).toThrow(SpeechSlotError);
    expect(() => createSpeechCapabilityOffer(JSON.parse('{"client_kind":"browser","healthy":"yes"}'))).toThrow(SpeechSlotError);

    const sparseCodecs: string[] = ['pcm16'];
    sparseCodecs[2] = 'opus';
    expect(() => createSpeechCapabilityOffer({ client_kind: 'browser', codecs: sparseCodecs })).toThrow(SpeechSlotError);
    const sparseRates: number[] = [16000];
    sparseRates[2] = 24000;
    expect(() => createSpeechCapabilityOffer({ client_kind: 'browser', sample_rates: sparseRates })).toThrow(SpeechSlotError);

    expect(() => createNegotiationPolicy(JSON.parse('{"allowed_stt_engines":"silero-vad"}'))).toThrow(SpeechSlotError);
    expect(() => createNegotiationPolicy(JSON.parse('[]'))).toThrow(SpeechSlotError);
    const protoPolicy = createNegotiationPolicy(Object.create({ allow_client_stt: false, min_battery_pct: 99 }));
    expect(protoPolicy.allow_client_stt).toBe(true);
    expect(protoPolicy.min_battery_pct).toBe(20);

    expect(() => createSlotAssignment(Object.create({ stt_owner: 'client', tts_owner: 'client' }))).toThrow(SpeechSlotError);
    expect(() => createSlotAssignment({ stt_owner: 'client', tts_owner: 'client', codec: '' })).toThrow(SpeechSlotError);
    expect(() => fallbackSlotToGateway(JSON.parse('null'), 'stt', 'crash')).toThrow(SpeechSlotError);

    expect(clientSttControl('hello', JSON.parse('null'))).toBeNull();
    expect(clientSttControl('hello', JSON.parse('{"isFinal":"yes"}'))).toBeNull();
    const protoOpts = Object.create({ isFinal: false, confidence: 0.5, cohortId: 9 });
    expect(clientSttControl('hello', protoOpts)).toEqual({ type: 'client_stt', is_final: true, text: 'hello' });
  });

  test('stepRigClock recovers from backwards clock jumps, overflowing oneShotUntil, malformed travel, and prototype oneShotMs', () => {
    const rest = { phase: 'idle', activity: null, outcome: null } as const;
    const opts = { oneShotMs: { waking: 2000, error: 3000 }, sleepAfterMs: 300_000, roam: { afterMs: 45_000, unitMs: 2_000 } };
    const bound = stepRigClock(initialRigClock, rest, 100_000, opts);
    expect(bound.state).toBe('waking');
    const jumpedShot = stepRigClock(bound, rest, 40_000, opts);
    expect(jumpedShot.oneShot).toBeNull();
    expect(jumpedShot.state).toBe('idle');
    expect(jumpedShot.lastChangeAt).toBe(40_000);

    const roaming = stepRigClock(jumpedShot, rest, 85_000, opts);
    expect(roaming.state).toBe('roam');
    const jumpedRoam = stepRigClock(roaming, rest, 50_000, opts);
    expect(jumpedRoam.state).toBe('idle');
    expect(jumpedRoam.travel).toBeNull();
    expect(jumpedRoam.travelEndedAt).toBe(50_000);

    const brokenTravel = { ...jumpedRoam, state: 'roam' as const, travel: { from: 0, to: 1, startedAt: 50_000, until: Number.NaN } };
    const recoveredTravel = stepRigClock(brokenTravel, rest, 51_000, opts);
    expect(recoveredTravel.travel).toBeNull();
    expect(recoveredTravel.state).toBe('idle');

    const overflowed = stepRigClock(initialRigClock, rest, Number.MAX_VALUE, { oneShotMs: { waking: Number.MAX_VALUE } });
    expect(overflowed.oneShot).toBeNull();
    expect(overflowed.state).toBe('idle');

    const protoShotOpts = { oneShotMs: Object.create({ waking: 5000 }) };
    expect(stepRigClock(initialRigClock, rest, 1000, protoShotOpts).oneShot).toBeNull();
  });

  test('footprintReportControl, avatarReceipt, sameAvatarVocabulary, and reduceHerdrAttention ignore prototype leaks and malformed inputs', () => {
    const protoFootprint = Object.create({ mainMb: 50, totalMb: 100, gpu: 'fallback', gpuReason: 'no-adapter', processes: 2 });
    expect(footprintReportControl(protoFootprint)).toBeNull();
    const ownSizesProtoGpu = Object.assign(Object.create({ gpu: 'fallback', gpuReason: 'no-adapter', processes: 3 }), { mainMb: 50, totalMb: 100 });
    expect(footprintReportControl(ownSizesProtoGpu)).toEqual({ type: 'footprint_report', main_mb_tenths: 500, total_mb_tenths: 1000 });

    const protoDeclared = Object.create({ actions: ['play_animation'], vocabulary: { play_animation: ['idle'] } });
    expect(avatarReceipt({ type: 'play_animation', animation: 'idle' }, protoDeclared).outcome).toBe('unsupported');
    const ownActionsProtoVocab = Object.assign(Object.create({ vocabulary: { play_animation: ['only'] } }), { actions: ['play_animation'] });
    expect(avatarReceipt({ type: 'play_animation', animation: 'idle' }, ownActionsProtoVocab).outcome).toBe('applied');
    expect(avatarReceiptControl('act-1', { outcome: 'unsupported', verb: 'clear', argument: null }, protoDeclared)).toMatchObject({ reason: 'undeclared' });

    const protoVocab = Object.create({ play_animation: ['idle'], presence_draws_tools: true });
    expect(sameAvatarVocabulary(protoVocab, null)).toBe(true);
    const sparseA: string[] = [];
    sparseA[1] = 'idle';
    expect(sameAvatarVocabulary({ play_animation: sparseA }, { play_animation: ['x', 'idle'] })).toBe(false);
    const denseUndef = [undefined, 'idle'];
    expect(sameAvatarVocabulary({ play_animation: sparseA }, Object.assign({}, { play_animation: denseUndef }))).toBe(false);

    const sessionState = reduceHerdrAttention(initialHerdrAttention, { type: 'session', interactionMode: null, continuityId: 'c1' });
    expect(reduceHerdrAttention(sessionState, JSON.parse('null'))).toBe(sessionState);
    expect(reduceHerdrAttention(sessionState, Object.create({ type: 'disconnected' }))).toBe(sessionState);
    expect(reduceHerdrAttention(sessionState, JSON.parse('{"type":"session","continuityId":42}')).continuityId).toBe('');
    expect(
      reduceHerdrAttention(
        sessionState,
        JSON.parse('{"type":"herdr_agent_lifecycle","continuityId":"c1","target":123,"paneId":"p1","status":"blocked","observerGeneration":1,"observedAtMs":10,"fresh":true}'),
      ),
    ).toBe(sessionState);
    expect(
      reduceHerdrAttention(
        sessionState,
        JSON.parse('{"type":"herdr_agent_lifecycle","continuityId":"c1","target":"","paneId":"p1","status":"blocked","observerGeneration":1,"observedAtMs":10,"fresh":true}'),
      ),
    ).toBe(sessionState);
    const truthyFresh = reduceHerdrAttention(
      sessionState,
      JSON.parse('{"type":"herdr_agent_lifecycle","continuityId":"c1","target":"agent","paneId":"p1","status":"blocked","observerGeneration":1,"observedAtMs":10,"fresh":"yes"}'),
    );
    expect(truthyFresh.entries).toEqual([]);
  });

  test('renderFrame rejects non-string id coercion, non-plain data/receipt, and prototype-inherited fields', () => {
    const undef: unknown = undefined;
    expect(renderReceiptControl(JSON.parse('null'), 'bar.v1', { outcome: 'drawn' })).toBeNull();
    expect(renderReceiptControl(Object.create({ toString: () => 'r1' }), 'bar.v1', { outcome: 'drawn' })).toBeNull();
    expect(renderReceiptControl(Object.assign(Object.create(null), { toString: () => 'r1' }), 'bar.v1', { outcome: 'drawn' })).toBeNull();
    expect(renderReceiptControl('r1', JSON.parse('null'), { outcome: 'drawn' })).toBeNull();
    expect(renderReceiptControl('r1', 'bar.v1', JSON.parse('null'))).toBeNull();
    expect(renderReceiptControl('r1', 'bar.v1', Object.create({ outcome: 'drawn' }))).toBeNull();
    expect(renderReceiptControl('r1', 'bar.v1', Object.assign(Object.create({ reason: 'bad_body' }), { outcome: 'refused' }))).toBeNull();
    expect(parseRenderFrame(Object.create({ type: 'render', render_id: 'r1', kind: 'bar.v1', status: 'complete', data: {} }))).toBeNull();
    expect(parseRenderFrame({ type: 'render', render_id: 'r1', kind: 'bar.v1', status: 'complete', data: [] })).toBeNull();
    expect(malformedRenderReceipt(Object.create({ render_id: 'r1', kind: 'bar.v1' }))).toBeNull();
    expect(undef).toBeUndefined();
  });

  test('hardpointHealth ignores prototype-inherited options and handles sparse receipts/options safely', () => {
    const snapshot = parseHardpointSlotSnapshot({
      slot: 'tts',
      attached_model_id: 'tts-v1',
      prior_working_model_id: 'tts-v0',
      options: [
        { model_id: 'tts-v0', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: false },
        { model_id: 'tts-v1', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: true },
      ],
    });
    const state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, { type: 'OPEN_SLOT', snapshot });
    const protoOpts = Object.create({ slotUnhealthy: true, slotDegraded: true, rollbackInProgress: true, recentWindow: 1 });
    const sparseReceipts: Array<{ outcome: 'failed'; slot: 'tts'; reason: string }> = [];
    sparseReceipts[2] = { outcome: 'failed', slot: 'tts', reason: 'timeout' };
    const summary = summarizeHardpointSlotHealth(state, sparseReceipts, protoOpts);
    expect(summary.status).toBe('degraded');
    expect(summary.rollbackInProgress).toBe(false);
    expect(summary.recentReceiptCount).toBe(1);
    expect(summary.recommendedAction).toBe('retry');
  });

  test('dictation encoders/parsers ignore prototype leaks and reject malformed focus/delivery/non-plain objects', () => {
    const protoHoldOpts = Object.create({
      literal: false,
      source: 'remote',
      delivery: 'clean_paste',
      alwaysLlmTidy: true,
      focus: { pid: 10, bundle_id: 'a.b', captured_at_ms: 1 },
    });
    expect(encodeDictationHold('pressed', protoHoldOpts)).toEqual({ type: 'dictation_hold', state: 'pressed', literal: true });
    expect(
      encodeDictationHold(
        'pressed',
        JSON.parse('{"delivery":"bogus","focus":{"pid":-1,"bundle_id":"a.b","captured_at_ms":1}}'),
      ),
    ).toEqual({ type: 'dictation_hold', state: 'pressed', literal: true });
    expect(parseDictationPartial(Object.create({ type: 'dictation_partial', text: 'hi' }))).toBeNull();
    expect(parseDictationText(Object.create({ type: 'dictation_text', request_id: 'd1', text: 'hi', source: 'hold' }))).toBeNull();
    expect(parseDictationTidy({ type: 'dictation_tidy', request_id: 'd1', text: 'hi', guard: [] })).toBeNull();
    expect(parseDictationTidy({ type: 'dictation_tidy', request_id: 'd1', text: 'hi', guard: Object.create({ passed: true, deletions_only: true, kept_word_ratio: 1 }) })?.guard).toEqual({
      keptWordRatio: 0,
      deletionsOnly: false,
      passed: false,
      reason: null,
      source: null,
    });
    expect(parseDictationReview(Object.create({ type: 'dictation_review', request_id: 'd1', choice: 'send' }))).toBeNull();
    expect(insertProofFrom(Object.create({ proof: { receipt_id: 'r', location: 0, length: 1, chars: 1, text_provable: true, binding: 'range' } }))).toBeNull();
    expect(insertRefusalFrom(Object.create({ ok: true }))).toEqual({ reason: 'insert_failed' });
    expect(encodeDictationInsertRefused('d1', Object.create({ reason: 'secure_field', expected: 'a.b', actual: 'c.d' }))).toEqual({
      type: 'dictation_inserted',
      request_id: 'd1',
      refused: { reason: 'insert_failed' },
    });
    expect(encodeDictationErased('d1', Object.create({ outcome: 'erased', chars: 5 }))).toEqual({
      type: 'dictation_erased',
      request_id: 'd1',
      outcome: 'failed',
    });
  });

  test('linkHealth recovers from backwards clock jumps in WakeDetector/PathSelector and ignores prototype/sparse inputs', () => {
    const det = new WakeDetector(100_000, 100_000, { cooldownMs: 60_000 });
    expect(det.observe(200_000, 105_000)?.cause).toBe('clock_drift');
    // Monotonic clock jumps backwards to 1_000: cooldown anchor resets instead of wedging until 165_000.
    expect(det.observe(201_000, 1_000)).toBeNull();
    expect(det.observe(260_000, 6_000)?.cause).toBe('clock_drift');

    const sel = new PathSelector({ betterTicksRequired: 1, minStayMs: 10_000, flakyHoldInitialMs: 30_000, flakyHoldMaxMs: 60_000, flakyWindowMs: 60_000 });
    const lan = { index: 0, tier: 'lan' as const, reachable: true, rttMs: 5 };
    const lanDown = { index: 0, tier: 'lan' as const, reachable: false, rttMs: null };
    const relay = { index: 1, tier: 'relay' as const, reachable: true, rttMs: 50 };
    expect(sel.tick([lan, relay], 1_000_000)).toEqual({ kind: 'selected', to: 0 });
    expect(sel.tick([lanDown, relay], 1_005_000)).toMatchObject({ kind: 'failover', from: 0, to: 1, flakyHoldMs: 30_000 });
    // Clock jumps backwards to 50_000: holdRemainingMs stays bounded <= flakyHoldMaxMs and promotion still works.
    expect(sel.holdRemainingMs(0, 50_000)).toBeLessThanOrEqual(60_000);
    expect(sel.tick([lan, relay], 50_000)).toEqual({ kind: 'stay', active: 1 });
    expect(sel.tick([lan, relay], 120_000)).toEqual({ kind: 'promoted', from: 1, to: 0 });

    const sparseSamples: Array<{ index: number; tier: 'lan'; reachable: boolean; rttMs: number }> = [];
    sparseSamples[1] = { index: 2, tier: 'lan', reachable: true, rttMs: 4 };
    const selSparse = new PathSelector();
    expect(selSparse.tick(sparseSamples, 1_000)).toEqual({ kind: 'selected', to: 2 });
    expect(selSparse.tick([Object.create({ index: 0, tier: 'lan', reachable: true, rttMs: 1 })], 2_000)).toEqual({ kind: 'none_available' });
    expect(defaultWakePolicy(Object.create({ driftThresholdMs: 1 })).driftThresholdMs).toBe(20_000);
    expect(defaultPathHysteresisPolicy(Object.create({ minStayMs: 1 })).minStayMs).toBe(180_000);
    expect(defaultLinkPolicy(Object.create({ oneWaySweeps: 1 })).oneWaySweeps).toBe(3);
    expect(linkTick(INITIAL_LINK_HEALTH_TRACKER, Object.create({ nowMs: 10, tier: 'lan', reachable: true, txCount: 1, rxCount: 1 })).verdict.state).toBe('degraded');
    const lt = new LinkTracker(Object.create({ initialTier: 'relay' }));
    expect(lt.snapshot().tier).toBe('lan');
  });

  test('doorRemember rejects prototype leaks and invalid ports, and isolates throwing late drop callbacks', async () => {
    const rtcWay: DoorWay = { relayed: false, via: 'webrtc', host: '192.0.2.20' };
    const relayRtc: DoorWay = { relayed: true, via: 'webrtc', host: 'door.example' };
    const places = { hosts: ['192.0.2.20'], rtcPort: 28845, relayHost: 'door.example', relayRtcPort: 28846 };

    expect(usableWay(rtcWay, places, Object.create({ via: 'webtransport', relay: true }))).toEqual(rtcWay);
    expect(usableWay(rtcWay, Object.create(places), {})).toBeNull();
    expect(usableWay(rtcWay, { ...places, rtcPort: Number.NaN }, {})).toBeNull();
    expect(usableWay(rtcWay, { ...places, rtcPort: 0 }, {})).toBeNull();
    expect(usableWay(relayRtc, { ...places, relayRtcPort: 70_000 }, {})).toBeNull();

    let answerLate!: (v: string) => void;
    let markDropped!: () => void;
    const droppedDone = new Promise<void>((resolve) => {
      markDropped = resolve;
    });
    let dropped = 0;
    const ended = await rememberedFirst(
      rtcWay,
      () => new Promise<string>((resolve) => { answerLate = resolve; }),
      async () => 'race-won',
      () => {
        dropped += 1;
        markDropped();
        throw new Error('drop boom');
      },
      0,
    );
    expect(ended).toEqual({ won: 'race-won', alone: false });
    answerLate('late-answer');
    await droppedDone;
    expect(dropped).toBe(1);
  });

  test('doorWire rejects prototype leaks, sparse pin arrays, non-u32 frames, and invalid media headers', () => {
    const key32 = new Uint8Array(32).fill(1);
    const point65 = new Uint8Array(65).fill(2);
    point65[0] = 4;
    expect(encodeAnswer(Object.create({ peer: key32, alpn: 'voice', service: '', proof: new Uint8Array(64) }))).toBeNull();
    expect(
      encodeAssertion(
        Object.create({ point: point65, authData: new Uint8Array(37), clientData: new Uint8Array(2), signature: new Uint8Array(8) }),
      ),
    ).toBeNull();

    const sparsePins: Array<{ sha256: Uint8Array<ArrayBuffer>; notAfter: number }> = [];
    sparsePins[1] = { sha256: key32, notAfter: 2_000 };
    expect(pinsStatement({ gateway: key32, port: 443, pins: sparsePins })).toBeNull();
    expect(pinsStatement({ gateway: key32, port: 443, pins: [Object.create({ sha256: key32, notAfter: 2_000 })] })).toBeNull();
    expect(validPins({ gateway: key32, port: 443, pins: sparsePins }, 1_000)).toEqual([key32]);
    expect(validPins({ gateway: key32, port: 443, pins: [Object.create({ sha256: key32, notAfter: 2_000 })] }, 1_000)).toEqual([]);
    expect(validPins({ gateway: key32, port: 443, pins: [{ sha256: key32, notAfter: 2_000 }] }, Number.NaN)).toEqual([]);

    expect(encodeRtcFrame(Object.create({ kind: 'fin', stream: 1 }))).toBeNull();
    expect(encodeRtcFrame({ kind: 'fin', stream: -1 })).toBeNull();
    expect(encodeRtcFrame({ kind: 'fin', stream: Number.NaN })).toBeNull();
    expect(encodeRtcFrame({ kind: 'reset', stream: 1, code: 1.5 })).toBeNull();
    expect(decodeRtcFrame(JSON.parse('null'))).toBeNull();

    expect(encodeMediaFrame(Object.create({ kind: MEDIA_KIND_MIC, flags: 0, epoch: 1, seq: 1, mediaTs: 0 }), Uint8Array.of(1))).toBeNull();
    expect(encodeMediaFrame({ kind: 9, flags: 0, epoch: 1, seq: 1, mediaTs: 0 }, Uint8Array.of(1))).toBeNull();
    expect(encodeMediaFrame({ kind: MEDIA_KIND_MIC, flags: 8, epoch: 1, seq: 1, mediaTs: 0 }, Uint8Array.of(1))).toBeNull();
    expect(encodeMediaFrame({ kind: MEDIA_KIND_MIC, flags: 0, epoch: Number.NaN, seq: 1, mediaTs: 0 }, Uint8Array.of(1))).toBeNull();
    expect(decodeMediaFrame(JSON.parse('null'))).toBeNull();

    const fence = new ReplyFence();
    expect(fence.admit(Number.NaN)).toBe(false);
    expect(fence.admit(-1)).toBe(false);
    expect(fence.stale).toBe(2);
  });

  test('browserStt handles backwards clock jumps, prototype leaks, non-finite reasons, and sparse ASR outputs', async () => {
    const queue = new BrowserDictationQueue();
    queue.push('hello', 500_000);
    // Clock steps backwards to 10_000: line is re-anchored to 10_000, not immortal until 800_000.
    expect(queue.peek(10_000)).toBe('hello');
    expect(queue.peek(310_001)).toBeNull();

    const protoErrEvt = Object.create({ type: 'stt_error', sttError: { recoverable: true, reason: 'spoof', session_id: 's1' } });
    expect(reduceBrowserSttOffer(initialBrowserSttOffer, protoErrEvt)).toBe(initialBrowserSttOffer);
    const protoSttErr = Object.create({ recoverable: true, reason: 'spoof', session_id: 's1' });
    expect(reduceBrowserSttOffer(initialBrowserSttOffer, { type: 'stt_error', sttError: protoSttErr }).offered).toBe(false);
    const nanReason = reduceBrowserSttOffer(
      initialBrowserSttOffer,
      JSON.parse('{"type":"stt_error","sttError":{"recoverable":true,"reason":null,"session_id":"s1"}}'),
    );
    expect(nanReason).toEqual({ offered: true, reason: '', sessionId: 's1' });
    const offeredNaN = reduceBrowserSttOffer(
      initialBrowserSttOffer,
      Object.assign(Object.create(null), { type: 'stt_error', sttError: { recoverable: true, reason: Number.NaN, session_id: 's1' } }),
    );
    expect(offeredNaN.reason).toBe('');

    const sparseOut: Array<{ text?: unknown }> = [];
    sparseOut[1] = { text: 'should not read index 1' };
    const loader = createBrowserSttLoader({
      hasWebGpu: () => false,
      fetch: async () => new Response(null, { status: 200 }),
      importModule: async () => ({
        pipeline: async () => async () => sparseOut,
      }),
    });
    const engine = await loader.load();
    expect(await engine.transcribe(new Float32Array([0.1, Number.NaN, Number.POSITIVE_INFINITY]))).toBe('');
    expect(await engine.transcribe(JSON.parse('null'))).toBe('');
  });

  test('turnLog ignores prototype leaks, prevents panel expiry overflow, and sanitizes sparse ask options / non-finite receipt ms', () => {
    const withTurn = reduceTurnLog(initialTurnLog, { type: 'turn_started', turnId: 't1', character: 'fox' }, 1_000);
    expect(reduceTurnLog(withTurn, Object.create({ type: 'disconnected' }), 2_000)).toBe(withTurn);
    expect(reduceTurnLog(withTurn, JSON.parse('[]'), 2_000)).toBe(withTurn);

    const protoPresence = Object.create({ reason: 'brain_tool_started', turn_id: 't1', brain_tool: 'pi_home_act' });
    const afterProtoPresence = reduceTurnLog(withTurn, { type: 'presence', presence: protoPresence }, 2_000);
    expect(afterProtoPresence.turns[0]?.actions).toEqual([]);

    const overflowRender = reduceTurnLog(
      withTurn,
      {
        type: 'render',
        render: { renderId: 'r1', kind: 'text.v1', status: 'complete', data: {}, turnId: 't1', ttlMs: Number.MAX_VALUE },
      },
      Number.MAX_VALUE,
    );
    expect(overflowRender.turns[0]?.panels[0]?.expiresAtMs).toBeNull();

    const sparseOptions: string[] = [];
    sparseOptions[1] = 'yes';
    sparseOptions[3] = 'no';
    const asked = reduceTurnLog(
      withTurn,
      { type: 'brain_ui_request', method: 'select', title: 'Pick', options: sparseOptions },
      3_000,
    );
    expect(asked.turns[0]?.ask?.options).toEqual(['yes', 'no']);

    const badMsReceipt = reduceTurnLog(
      initialTurnLog,
      { type: 'tool_receipt', requestId: 'req-1', tool: 'pi_home_act', ok: true, ms: Number.NaN },
      4_000,
    );
    expect(badMsReceipt.turns[0]?.actions[0]?.ms).toBeNull();
    expect(toolLabel(JSON.parse('123'))).toBe('a tool');
  });

  test('sessionFacts ignores prototype leaks, sparse arrays, and non-finite counts/limits', () => {
    const validRow = { id: 'sitrep', what: 'Status', phrases: ['sitrep'], enabled: 'on', when: 'always', uses_30d: 3 };
    expect(directVerbRow(Object.create(validRow))).toBeNull();
    expect(directVerbsEvent(Object.create({ verbs: [validRow] }))).toBeNull();

    const sparsePhrases: string[] = [];
    sparsePhrases[2] = 'status';
    const sparseRow = directVerbRow({ ...validRow, phrases: sparsePhrases, uses_30d: Number.NaN });
    expect(sparseRow).toEqual({
      id: 'sitrep',
      what: 'Status',
      phrases: ['status'],
      enabled: 'on',
      when: 'always',
      uses30d: 0,
    });

    const sparseVerbs: unknown[] = [];
    sparseVerbs[1] = validRow;
    expect(directVerbsEvent({ verbs: sparseVerbs })?.verbs).toHaveLength(1);

    expect(brainContextEvent(Object.create({ context_used: 10, input: 1, output: 1, cached: 0 }))).toBeNull();
    expect(brainContextEvent({ context_used: 10, context_limit: 0, input: 1, output: 2, cached: 3 })).toBeNull();
    expect(brainContextEvent({ context_used: 10, context_limit: null, input: 1, output: 2, cached: 3 }))
      .toEqual({ type: 'brain_context', contextUsed: 10, contextLimit: null, input: 1, output: 2, cached: 3 });
    expect(brainContextEvent({ context_used: Number.POSITIVE_INFINITY, input: 1, output: 2, cached: 3 })).toBeNull();
  });

  test('doorOpus fails closed on probe rejections, invalid callbacks, empty packets, and zero-frame outputs', async () => {
    expect(await opusSupport(JSON.parse('null'))).toBe(false);
    expect(await opusSupport(JSON.parse('{}'))).toBe(false);
    const missingMethodScope = Object.assign(Object.create(null), {
      AudioEncoder() {},
      AudioDecoder() {},
    });
    expect(await opusSupport(missingMethodScope)).toBe(false);
    const rejectingScope = Object.assign(Object.create(null), {
      AudioEncoder: Object.assign(() => {}, { isConfigSupported: async () => { throw new Error('denied'); } }),
      AudioDecoder: Object.assign(() => {}, { isConfigSupported: async () => ({ supported: true }) }),
    });
    expect(await opusSupport(rejectingScope)).toBe(false);
    const malformedResultScope = Object.assign(Object.create(null), {
      AudioEncoder: Object.assign(() => {}, { isConfigSupported: async () => null }),
      AudioDecoder: Object.assign(() => {}, { isConfigSupported: async () => ({ supported: true }) }),
    });
    expect(await opusSupport(malformedResultScope)).toBe(false);

    const orig = Object.fromEntries(
      ['AudioEncoder', 'AudioDecoder', 'AudioData', 'EncodedAudioChunk'].map((k) => [k, Object.getOwnPropertyDescriptor(globalThis, k)]),
    );
    let encCreated = 0;
    let decCreated = 0;
    let decodeCalls = 0;
    let closedAudioData = 0;
    let encCb: { output: (chunk: { byteLength: number; copyTo: (d: Uint8Array) => void }) => void } | null = null;
    let decCb: { output: (data: { numberOfFrames: number; copyTo: () => void; close: () => void }) => void } | null = null;
    try {
      Object.defineProperty(globalThis, 'AudioEncoder', {
        configurable: true,
        value: class {
          state = 'unconfigured';
          constructor(cb: { output: (chunk: { byteLength: number; copyTo: (d: Uint8Array) => void }) => void }) {
            encCreated += 1;
            encCb = cb;
          }
          configure() { this.state = 'configured'; }
          encode() {}
          async flush() {}
          close() { this.state = 'closed'; }
        },
      });
      Object.defineProperty(globalThis, 'AudioDecoder', {
        configurable: true,
        value: class {
          state = 'unconfigured';
          constructor(cb: { output: (data: { numberOfFrames: number; copyTo: () => void; close: () => void }) => void }) {
            decCreated += 1;
            decCb = cb;
          }
          configure() { this.state = 'configured'; }
          decode() { decodeCalls += 1; }
          async flush() {}
          close() { this.state = 'closed'; }
        },
      });
      Object.defineProperty(globalThis, 'EncodedAudioChunk', {
        configurable: true,
        value: class { constructor(readonly init: unknown) {} },
      });

      expect(() => new MicEncoder(24, JSON.parse('null'))).toThrow(TypeError);
      expect(encCreated).toBe(0);
      expect(() => new ReplyDecoder(JSON.parse('null'))).toThrow(TypeError);
      expect(decCreated).toBe(0);

      const packets: Uint8Array[] = [];
      const mic = new MicEncoder(24, (p) => packets.push(p));
      expect(() => mic.encode(JSON.parse('null'))).toThrow(RangeError);
      encCb!.output({ byteLength: 0, copyTo() {} });
      expect(packets).toEqual([]);
      mic.close();

      const pcms: Float32Array[] = [];
      const dec = new ReplyDecoder((p) => pcms.push(p));
      dec.decode(new Uint8Array(0));
      dec.decode(JSON.parse('null'));
      expect(decodeCalls).toBe(0);
      decCb!.output({ numberOfFrames: 0, copyTo() {}, close() { closedAudioData += 1; } });
      expect(closedAudioData).toBe(1);
      expect(pcms).toEqual([]);
      dec.close();
      expect(OPUS_FRAME_SAMPLES).toBe(480);
    } finally {
      for (const [k, d] of Object.entries(orig)) {
        if (d) Object.defineProperty(globalThis, k, d);
        else Reflect.deleteProperty(globalThis, k);
      }
    }
  });

  test('ownerFile rejects invalid gateway_url at parse time and guards ownerFileReceiptFor against prototype leaks', () => {
    const receipt = { ...VALID_OWNER, lease_generation: 2 };
    for (const badUrl of ['http://127.0.0.1:8780/', 'ws://user:pass@127.0.0.1:8780/', 'ws://127.0.0.1:8780/#frag', 'ws://127.0.0.1:8780/\u200b']) {
      expect(() => parseOwnerFile(JSON.stringify({ version: 1, gateway_url: badUrl, owner: receipt }))).toThrow(OWNER_FILE_MALFORMED);
    }
    const valid = parseOwnerFile(JSON.stringify({ version: 1, gateway_url: 'ws://127.0.0.1:8780/', owner: receipt }));
    expect(() => ownerFileReceiptFor(JSON.parse('null'), 'ws://127.0.0.1:8780/')).toThrow(OWNER_FILE_MALFORMED);
    expect(() => ownerFileReceiptFor(Object.create(valid), 'ws://127.0.0.1:8780/')).toThrow(OWNER_FILE_MALFORMED);
    expect(() => ownerFileReceiptFor({ ...valid, owner: { ...receipt, lease_generation: 0 } }, 'ws://127.0.0.1:8780/')).toThrow(OWNER_FILE_MALFORMED);
    expect(() => ownerFileReceiptFor(valid, JSON.parse('123'))).toThrow(OwnerFileError);
  });

  test('closePolicy ignores prototype leaks, clamps refusal count, and handles malformed state/input safely', () => {
    const protoInput = Object.create({ code: 4409, reason: 'spoof', refusalThreshold: 1, heartbeatFastRetryUsed: true });
    expect(evaluateGatewayClose(INITIAL_CLOSE_POLICY_STATE, protoInput)).toEqual({
      action: 'retry',
      kind: null,
      immediate: false,
      state: INITIAL_CLOSE_POLICY_STATE,
    });
    const protoState = Object.create({ consecutiveRefusals: 99 });
    const firstAuth = evaluateGatewayClose(protoState, { code: 4401, reason: 'bad', heartbeatFastRetryUsed: false });
    expect(firstAuth.action).toBe('retry');
    expect(firstAuth.state.consecutiveRefusals).toBe(1);

    const maxed = evaluateGatewayClose(
      { consecutiveRefusals: 100, standDown: null },
      { code: 4403, reason: 'denied', heartbeatFastRetryUsed: false, refusalThreshold: 100 },
    );
    expect(maxed.action).toBe('stand_down');
    expect(maxed.state.consecutiveRefusals).toBe(100);

    const hb = evaluateGatewayClose(
      INITIAL_CLOSE_POLICY_STATE,
      JSON.parse('{"code":4408,"heartbeatFastRetryUsed":"false"}'),
    );
    expect(hb.action).toBe('retry');
    if (hb.action === 'retry') expect(hb.immediate).toBe(true);
  });

  test('webPush rejects prototype leaks, fragments, null serviceWorker, and detached/view applicationServerKey safely', async () => {
    expect(webPushKeyEvent(Object.create({ key: VALID_PUSH_KEY }))).toBeNull();
    expect(webPushMissing(JSON.parse('null'))).toBe('insecure');
    expect(webPushMissing({ isSecureContext: true, navigator: { serviceWorker: null }, PushManager() {}, Notification() {} })).toBe('no_service_worker');
    expect(isValidWebPushEndpoint('https://push.example/sub#frag')).toBe(false);

    const wanted = webPushKeyBytes(VALID_PUSH_KEY);
    let unsubCalls = 0;
    let subCalls = 0;
    const heldView = {
      endpoint: 'https://push.example/reused',
      options: Object.assign(Object.create(null), { applicationServerKey: wanted }),
      unsubscribe: async () => { unsubCalls += 1; return true; },
    };
    const regView: PushRegistration = {
      pushManager: {
        getSubscription: async () => heldView,
        subscribe: async () => { subCalls += 1; return heldView; },
      },
    };
    expect(await subscribeWebPush(regView, VALID_PUSH_KEY)).toBe('https://push.example/reused');
    expect(subCalls).toBe(0);

    const heldBadKey = {
      endpoint: 'https://push.example/old',
      options: { applicationServerKey: JSON.parse('"not-a-buffer"') },
      unsubscribe: async () => { unsubCalls += 1; return true; },
    };
    const regReplace: PushRegistration = {
      pushManager: {
        getSubscription: async () => heldBadKey,
        subscribe: async () => { subCalls += 1; return { endpoint: 'https://push.example/fresh', unsubscribe: async () => true }; },
      },
    };
    expect(await subscribeWebPush(regReplace, VALID_PUSH_KEY)).toBe('https://push.example/fresh');
    expect(unsubCalls).toBe(1);
    expect(subCalls).toBe(1);
  });

  test('hardpointTransition ignores unknown/prototype actions and handles malformed snapshots, non-string IDs, and non-string confirmInput', () => {
    const snap = parseHardpointSlotSnapshot({
      slot: 'stt',
      attached_model_id: 'stt-v1',
      options: [
        { model_id: 'stt-v1', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: true },
        { model_id: 'stt-v2', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: false },
      ],
    });
    const opened = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, { type: 'OPEN_SLOT', snapshot: snap });
    const selected = reduceHardpointTransition(opened, { type: 'SELECT_CANDIDATE', modelId: 'stt-v2' });
    const previewed = reduceHardpointTransition(selected, { type: 'PREVIEW' });

    // Unknown, null, and prototype-inherited actions must NOT cancel the open transition.
    expect(reduceHardpointTransition(previewed, JSON.parse('null'))).toBe(previewed);
    expect(reduceHardpointTransition(previewed, JSON.parse('{"type":"UNKNOWN"}'))).toBe(previewed);
    expect(reduceHardpointTransition(previewed, Object.create({ type: 'CANCEL' }))).toBe(previewed);

    // Sparse options in direct OPEN_SLOT return invalid_model_id instead of throwing.
    const sparseOpts: Array<typeof snap.options[number]> = [];
    sparseOpts[1] = snap.options[0]!;
    const badOpen = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
      type: 'OPEN_SLOT',
      snapshot: { ...snap, options: sparseOpts },
    });
    expect(badOpen.lastError?.code).toBe('invalid_model_id');

    // Non-string modelId and non-string confirmInput fail safely without throwing.
    const badSelect = reduceHardpointTransition(opened, JSON.parse('{"type":"SELECT_CANDIDATE","modelId":123}'));
    expect(badSelect.lastError?.code).toBe('invalid_model_id');
    const view = selectHardpointTransitionView(previewed, JSON.parse('null'));
    expect(view.confirmInputMatches).toBe(false);

    const transitioning = reduceHardpointTransition(previewed, { type: 'CONFIRM', confirmPhrase: previewed.preview!.confirm_phrase });
    const badCommit = reduceHardpointTransition(transitioning, JSON.parse('{"type":"APPLY_COMMITTED","appliedModelId":null}'));
    expect(badCommit.lastError?.code).toBe('invalid_model_id');
    const badFail = reduceHardpointTransition(transitioning, JSON.parse('{"type":"APPLY_FAILED","reason":null}'));
    expect(badFail.phase).toBe('failed');
    expect(badFail.lastError?.message).toBe('transition failed');
  });

  test('diagnostics, observedEvents, and audioPipeline guard prototype leaks, exotic coercion, and non-finite inputs', async () => {
    const throwingObj = { toString() { throw new Error('boom'); } };
    const exoticRecord = Object.assign({ note: 'ok', token: 'secret-value' }, { weird: throwingObj, sym: Symbol('x') });
    expect(serializeVoiceDiagnostics(exoticRecord, 0)).toBe('');
    expect(serializeVoiceDiagnostics(Object.create({ events: [{ a: 1 }] }), 2048)).toBe('{}');
    const serialized = serializeVoiceDiagnostics(exoticRecord, 4096);
    expect(serialized).toContain('[redacted]');
    expect(serialized).not.toContain('secret-value');
    expect(serialized).toContain('Symbol(x)');

    const logged = appendVoiceDiagnostic(
      JSON.parse('null'),
      JSON.parse('123'),
      JSON.parse('null'),
      Object.create({ leaked: 'no' }),
      Number.NaN,
      Number.POSITIVE_INFINITY,
    );
    expect(logged).toHaveLength(1);
    expect(logged[0]!.data).toEqual({});
    expect(voiceEventDiagnosticData({ type: 'laughter', after_reply: true, since_reply_ms: 120 })).toEqual({
      afterReply: true,
      sinceReplyMs: 120,
    });
    expect(voiceEventDiagnosticData({ type: 'panel_control', panel: 'convo', op: 'hide' })).toEqual({
      panel: 'convo',
      op: 'hide',
    });

    expect(observedCoreEvent(Object.create({ type: 'turn_completed', turn_id: 't1' }))).toBeNull();
    expect(observedCoreEvent({
      type: 'user_transcript',
      session_id: 's1',
      text: 'hi',
      final: true,
      replaces: Object.create({ from_line: 0, to_line: 1 }),
    })).toEqual({ type: 'user_transcript', sessionId: 's1', text: 'hi', final: true, confidence: undefined });
    expect(observedCoreEvent({
      type: 'user_transcript',
      session_id: 's1',
      text: 'hi',
      final: true,
      replaces: { from_line: 3, to_line: 1 },
    })).toEqual({ type: 'user_transcript', sessionId: 's1', text: 'hi', final: true, confidence: undefined });
    expect(gatewayErrorEvent(Object.create({ type: 'error', code: 'bad', message: 'nope' }))).toBeNull();
    expect(gatewayRouteKind(JSON.parse('123'))).toBe('invalid');
    expect(gatewayRouteKind('ws://[::1]:8780')).toBe('loopback');
    expect(gatewayRouteKind('ws://box-a.local:8780')).toBe('lan');
    expect(gatewayRouteKind('wss://gateway.example.com')).toBe('remote');

    const player = new StreamingAudioPlayer({
      pcmLookaheadSeconds: Number.NaN,
      maxBufferedPlaybackSeconds: Number.POSITIVE_INFINITY,
      maxPendingEnqueues: Number.NaN,
    });
    expect(await player.enqueueBase64Wav(JSON.parse('null'), 't1', '0')).toBeUndefined();
    expect(await player.enqueuePcm16('AAAA', Number.NaN, 't1', '0')).toBeUndefined();
    player.close();

    const streamer = new MicrophonePcmStreamer({
      sampleRate: Number.POSITIVE_INFINITY,
      sendChunkSamples: 99_000_000,
      deadCaptureZeroSeconds: Number.POSITIVE_INFINITY,
      rawCapture: true,
    });
    streamer.stop();
  });

  test('VoiceGatewayClient rejects oversized single frames early, isolates prototype keys and handler mutation, and guards non-finite stamps', async () => {
    const origWs = globalThis.WebSocket;
    const sockets: FakeSocket[] = [];
    class FakeSocket {
      static readonly CONNECTING = 0;
      static readonly OPEN = 1;
      static readonly CLOSING = 2;
      static readonly CLOSED = 3;
      readyState = FakeSocket.OPEN;
      binaryType = 'blob';
      sent: string[] = [];
      closes: Array<[number | undefined, string | undefined]> = [];
      onopen: ((e: Event) => void) | null = null;
      onmessage: ((e: MessageEvent) => void) | null = null;
      onerror: ((e: Event) => void) | null = null;
      onclose: ((e: CloseEvent) => void) | null = null;
      constructor(readonly url: string) { sockets.push(this); }
      send(data: string | ArrayBuffer) { if (typeof data === 'string') this.sent.push(data); }
      close(code?: number, reason?: string) {
        this.readyState = FakeSocket.CLOSED;
        this.closes.push([code, reason]);
      }
    }
    Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: FakeSocket });
    try {
      const store = {
        load: () => null,
        save: () => {},
        clear: () => {},
      };
      const client = new VoiceGatewayClient({
        url: 'ws://127.0.0.1:28780',
        clientId: 'test-client',
        agent: 'vulpine',
        ownerStore: store,
        livenessProbeIdleMs: 0,
        helloTimeoutMs: 0,
      });
      const events: VoiceClientEvent[] = [];
      let lateSubscriberCalls = 0;
      client.onEvent((ev) => {
        events.push(ev);
        if (ev.type === 'disconnected') {
          client.onEvent(() => { lateSubscriberCalls += 1; });
          throw new Error('subscriber-boom');
        }
      });
      const flushMicrotasks = async () => {
        for (let i = 0; i < 8; i += 1) await Promise.resolve();
      };
      client.connect();
      const ws = sockets[0]!;
      ws.onopen?.(new Event('open'));
      ws.onmessage?.(new MessageEvent('message', {
        data: JSON.stringify({ type: 'hello', protocol_version: 5, binary_audio: true, features: [] }),
      }));
      await flushMicrotasks();
      ws.onmessage?.(new MessageEvent('message', {
        data: JSON.stringify({
          type: 'capabilities_accepted',
          input_channels: 1,
          binary_audio: true,
          input_sample_rate_hz: 24000,
          owner: { ...VALID_OWNER, lease_generation: 1 },
          features: [],
        }),
      }));
      await flushMicrotasks();

      // Non-string optional fields on reading_progress fail closed (nk-s3 TLA-ts inbound bounds);
      // absent/null optional fields emit with null values and ignore prototype active.
      ws.onmessage?.(new MessageEvent('message', {
        data: JSON.stringify({
          type: 'reading_progress',
          entry_id: 'e1',
          state: 'reading',
          title: 123,
          site: { bad: true },
          url: ['nope'],
          cursor: 0,
          segments: 2,
          words_total: 20,
          words_remaining: 20,
          position: '1/2',
          segment: 999,
        }),
      }));
      await flushMicrotasks();
      expect(events.find((e) => e.type === 'reading_progress')).toBeUndefined();

      ws.onmessage?.(new MessageEvent('message', {
        data: JSON.stringify({
          type: 'reading_progress',
          entry_id: 'e1',
          state: 'reading',
          title: null,
          cursor: 0,
          segments: 2,
          words_total: 20,
          words_remaining: 20,
          position: '1/2',
        }),
      }));
      await flushMicrotasks();
      const rp = events.find((e) => e.type === 'reading_progress');
      expect(rp).toBeDefined();
      if (rp?.type === 'reading_progress') {
        expect(rp.title).toBeNull();
        expect(rp.site).toBeNull();
        expect(rp.url).toBeNull();
        expect(rp.segment).toBeNull();
      }

      // Single oversized frame (> 16 MiB) retires with 4013 immediately without parsing JSON.
      const huge = 'x'.repeat(9 * 1024 * 1024);
      ws.onmessage?.(new MessageEvent('message', { data: huge }));
      await flushMicrotasks();
      expect(ws.closes.at(-1)).toEqual([4013, 'gateway message queue full']);
      expect(lateSubscriberCalls).toBe(0);

      client.dispose();
    } finally {
      Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: origWs });
    }
  });
});

describe('websocket teardown, audio bounds, malformed frames, and sparse/prototype safety', () => {
  test('VoiceGatewayClient detaches WebSocket handlers on disconnect, restartSession, and retirement', async () => {
    class MockWs {
      static CONNECTING = 0;
      static OPEN = 1;
      static CLOSING = 2;
      static CLOSED = 3;
      readyState = MockWs.OPEN;
      binaryType = 'arraybuffer';
      onopen: ((ev: Event) => void) | null = null;
      onmessage: ((ev: MessageEvent) => void) | null = null;
      onerror: ((ev: Event) => void) | null = null;
      onclose: ((ev?: CloseEvent) => void) | null = null;
      sent: string[] = [];
      closes: Array<[number | undefined, string | undefined]> = [];
      constructor(public readonly url: string) { sockets.push(this); }
      send(data: string) { this.sent.push(data); }
      close(code?: number, reason?: string) {
        this.closes.push([code, reason]);
        this.readyState = MockWs.CLOSED;
      }
    }
    const sockets: MockWs[] = [];
    const origWs = globalThis.WebSocket;
    Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: MockWs });
    try {
      const client = new VoiceGatewayClient({
        url: 'ws://127.0.0.1:28780',
        clientId: 'test-client',
        agent: 'vulpine',
        ownerStore: { load: () => null, save: () => {}, clear: () => {} },
        livenessProbeIdleMs: 0,
        helloTimeoutMs: 0,
      });
      client.connect();
      const first = sockets[0]!;
      expect(first.onmessage).not.toBeNull();
      client.disconnect();
      expect(first.onopen).toBeNull();
      expect(first.onmessage).toBeNull();
      expect(first.onerror).toBeNull();
      expect(first.onclose).toBeNull();

      client.connect();
      const second = sockets[1]!;
      second.onopen?.(new Event('open'));
      second.onmessage?.(new MessageEvent('message', {
        data: JSON.stringify({ type: 'hello', protocol_version: 999, binary_audio: true, features: [] }),
      }));
      for (let i = 0; i < 8; i += 1) await Promise.resolve();
      expect(second.onopen).toBeNull();
      expect(second.onmessage).toBeNull();
      expect(second.onerror).toBeNull();
      expect(second.onclose).toBeNull();

      client.dispose();
    } finally {
      Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: origWs });
    }
  });

  test('audioPipeline helpers, estimateBands, and estimateMouth fail closed on non-finite and malformed inputs', () => {
    const validEntry: PlaybackHistoryEntry = {
      startAt: 0,
      endAt: 1,
      sampleRate: 8,
      samples: new Float32Array([0.5, Number.NaN, Number.POSITIVE_INFINITY, -0.5, 0.25, 0, 0, 0]),
      turnId: 't1',
      playbackId: '0',
      mediaStartSeconds: Number.NaN,
      chunkIndex: -3,
    };
    const badEntry: PlaybackHistoryEntry = {
      startAt: Number.NaN,
      endAt: 1,
      sampleRate: 0,
      samples: new Float32Array([1, 1]),
      turnId: 't2',
      playbackId: '1',
    };
    expect(mixPlaybackReferenceWindow([validEntry], 0, 1, 8, -4).length).toBe(0);
    expect(mixPlaybackReferenceWindow([validEntry], 0, 1, 8, Number.NaN).length).toBe(0);
    expect(Array.from(mixPlaybackReferenceWindow([validEntry], 0, 1, Number.NaN, 4))).toEqual([0, 0, 0, 0]);
    const mixed = mixPlaybackReferenceWindow([badEntry, validEntry], 0, 1, 8, 8);
    expect(Array.from(mixed).every((s) => Number.isFinite(s))).toBe(true);
    expect(mixed[0]).toBeCloseTo(0.5);
    expect(mixed[1]).toBe(0);
    expect(mixed[2]).toBe(0);

    expect(findReferenceOwner([badEntry, validEntry], Number.NaN, true, 0.5)).toBeUndefined();
    expect(findReferenceOwner([badEntry, validEntry], 0.5, true, -1)).toBeUndefined();
    expect(findReferenceOwner([badEntry, validEntry], 0.5, true, 0.5)?.turnId).toBe('t1');

    expect(computeReferencePlayoutStamp([validEntry], validEntry, Number.NaN)).toEqual({});
    expect(computeReferencePlayoutStamp([validEntry], validEntry, 0.5)).toEqual({ playedMs: 500, mediaChunks: 1 });

    expect(estimateBands(new Float32Array(2048), Number.MIN_VALUE)).toBeNull();
    const mouth = estimateMouth(
      new Float32Array(128),
      new Float32Array(64),
      24_000,
      /* SAFETY: testing runtime rejection of malformed prior state */ null as never,
    );
    expect(mouth.reading.open).toBe(0);
    expect(Number.isFinite(mouth.state.peak)).toBe(true);
  });

  test('StreamingAudioPlayer clamps resumeTimeoutMs, clears resume timer on stop, and rejects non-finite buffers', async () => {
    const timers = new Map<number, number>();
    let nextId = 1;
    const origSetTimeout = globalThis.setTimeout;
    const origClearTimeout = globalThis.clearTimeout;
    const origAudioContext = globalThis.AudioContext;
    let resumeCount = 0;

    class MockAudioContext {
      state: AudioContextState = 'suspended';
      currentTime = 0;
      sampleRate = 48_000;
      destination = {};
      resume() {
        resumeCount += 1;
        return new Promise<void>(() => {});
      }
      close() {
        this.state = 'closed';
        return Promise.resolve();
      }
      createAnalyser() {
        return {
          fftSize: 256,
          frequencyBinCount: 128,
          smoothingTimeConstant: 0,
          connect() {},
          getByteTimeDomainData() {},
          getFloatTimeDomainData() {},
          getFloatFrequencyData(buf: Float32Array) { buf.fill(10_000); },
        };
      }
      createBuffer(_ch: number, len: number, sr: number) {
        const data = new Float32Array(len);
        return { length: len, sampleRate: sr, duration: len / sr, getChannelData: () => data };
      }
      decodeAudioData() {
        return Promise.resolve({
          length: 4,
          sampleRate: 48_000,
          duration: Number.NaN,
          getChannelData: () => new Float32Array([Number.NaN, 0.25, Number.POSITIVE_INFINITY, -0.25]),
        });
      }
      createBufferSource() {
        return { buffer: null, onended: null, connect() {}, start() {}, stop() {} };
      }
    }

    Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: MockAudioContext });
    Object.defineProperty(globalThis, 'setTimeout', {
      configurable: true,
      value: (_fn: () => void, ms?: number) => {
        const id = nextId;
        nextId += 1;
        timers.set(id, ms ?? 0);
        return id;
      },
    });
    Object.defineProperty(globalThis, 'clearTimeout', {
      configurable: true,
      value: (id: number) => { timers.delete(id); },
    });

    try {
      const player = new StreamingAudioPlayer({ resumeTimeoutMs: Number.MAX_SAFE_INTEGER });
      const pending = player.enqueueBase64Wav('AAAA', 't1', '0');
      for (let i = 0; i < 6; i += 1) await Promise.resolve();
      expect(resumeCount).toBe(1);
      expect([...timers.values()]).toEqual([MAX_TIMER_DELAY_MS]);
      player.stop();
      await pending;
      expect(timers.size).toBe(0);

      // Running context: NaN-duration decoded WAV is ignored without poisoning nextPlaybackStartAt; huge dB spectrum stays finite.
      class RunningMockAudioContext extends MockAudioContext {
        override state: AudioContextState = 'running';
      }
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: RunningMockAudioContext });
      const player2 = new StreamingAudioPlayer();
      const scheduled = await player2.enqueueBase64Wav('AAAA', 't2', '0');
      expect(scheduled).toBeUndefined();
      const reading = player2.getMouth();
      expect(Number.isFinite(reading.open)).toBe(true);
      expect(Number.isFinite(reading.form)).toBe(true);
      player2.close();
      player.close();
    } finally {
      Object.defineProperty(globalThis, 'AudioContext', { configurable: true, value: origAudioContext });
      Object.defineProperty(globalThis, 'setTimeout', { configurable: true, value: origSetTimeout });
      Object.defineProperty(globalThis, 'clearTimeout', { configurable: true, value: origClearTimeout });
    }
  });

  test('brainUiEvent, state snapshot, liveSessions, personas, and report builders block prototype and sparse-array pollution', () => {
    const cleanReq = brainUiEvent({
      type: 'brain_ui_request',
      method: 'confirm',
      title: '\u001b]0;evil\u0007Send \u202ereply?',
      options: ['\u001b[31myes\u001b[0m', '\u200b', ...Array.from({ length: 40 }, (_, i) => `opt-${i}`)],
      timeout_ms: Number.MAX_SAFE_INTEGER,
    });
    expect(cleanReq).not.toBeNull();
    if (cleanReq?.type === 'brain_ui_request') {
      expect(cleanReq.title).toBe('Send reply?');
      expect(cleanReq.options.length).toBeLessThanOrEqual(32);
      expect(cleanReq.options[0]).toBe('yes');
      expect(cleanReq.timeoutMs).toBe(MAX_TIMER_DELAY_MS);
    }
    expect(brainUiEvent({ type: 'brain_ui_request', method: 'confirm', title: '\u001b]0;only\u0007\u200b' })).toBeNull();

    // Sparse-array hole must not inherit from Array.prototype[0]
    Object.defineProperty(Array.prototype, 0, {
      configurable: true,
      writable: true,
      value: {
        session_id: 'polluted',
        phase: 'idle',
        id: 'polluted',
        display_name: 'Polluted',
        voices: [],
        kind: 'radio',
        text_key: 'polluted',
        tone: 'info',
        turn_id: null,
        ttl_ms: 1000,
        seq: 1,
      },
    });
    try {
      const sparse: unknown[] = [];
      sparse.length = 2;
      const snap = parseStateSnapshotEvent(
        { presence: null, chips: sparse, mood_current: null, features: sparse, seq: 1, at_ms: 1 },
        () => {},
      );
      expect(snap?.chips).toEqual([]);
      expect(snap?.features).toEqual([]);
      expect(liveSessionsEvent({
        type: 'live_sessions',
        sessions: /* SAFETY: testing runtime sparse-array resilience */ sparse as never,
      }).sessions).toEqual([]);
      expect(normalizePersonas(sparse)).toEqual([]);
    } finally {
      Reflect.deleteProperty(Array.prototype, 0);
    }

    // Prototype-inherited report payloads are rejected fail-closed.
    expect(deviceAudioReportControl(Object.create({ class: 'laptop', path: 'builtin' }))).toBeNull();
    expect(mediaRouteReportControl(Object.create({ route: 'microphone', generation: 1, state: 'active', selection: 'default' }))).toBeNull();
    expect(sidecarReportControl(Object.create({ name: 'convo', state: 'running', restarts: 0, restartLimit: 2 }))).toBeNull();
    expect(screenContextReportControl(Object.create({ bundleId: 'com.apple.Safari', category: 'browser', idleS: 5 }))).toBeNull();
    expect(rigReportControl(Object.create({ kind: 'portrait', state: 'idle' }))).toBeNull();
  });
});
