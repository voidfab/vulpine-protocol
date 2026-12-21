// (community clients): the Glyph's page was the only importer of these Client Core
// exports. They stay as public SDK surface for a client someone else writes, so each is held here, in its own
// package: the parsers by their behaviour, the types by a value of their shape run through the code that reads them.
import { describe, expect, test } from 'bun:test';

import {
  announceCueEvent,
  createWebStorageOwnerStore,
  encodeDictationHold,
  gatewayErrorEvent,
  helloClientVersion,
  insertProofFrom,
  insertRefusalFrom,
  laughterCueEvent,
  parseDictationReview,
  parseSttLoadState,
  parseSttRecovered,
  parseUpdateNeeded,
  type AnnounceCueEvent,
  type CaptureSend,
  type ClientVersion,
  type DictationFocusIdentity,
  type DictationHoldOptions,
  type DictationHoldSource,
  type DictationHoldState,
  type DictationInsertProof,
  type DictationInsertRefusal,
  type DictationReviewChoice,
  type DictationTidyVerdict,
  type LaughterCueEvent,
  type OwnerReceiptStore,
  type PlaybackHistoryRead,
  type UpdateNeeded,
  type VoiceProfileInfo,
} from '../src/index';
import {
  SCREEN_CATEGORIES,
  renderReceiptControl,
  screenContextReportControl,
  sidecarHealthFrom,
  visemeFor,
  mediaRouteReportControl,
  type MediaRouteSelection,
  type MediaRouteState,
  type RenderReceipt,
  type ScreenCategory,
  type SidecarHealth,
  type Viseme,
} from '../src/presentation/index';

describe('the gateway error and STT state parsers', () => {
  test('gatewayErrorEvent reads an error frame, keeps a wire code and leaves the owner codes to the Core', () => {
    expect(gatewayErrorEvent({ type: 'error', code: 'brain_timeout', message: 'the brain did not answer' })).toEqual({
      type: 'error',
      message: 'brain_timeout: the brain did not answer',
      code: 'brain_timeout',
    });
    expect(gatewayErrorEvent({ type: 'error', code: 'owner_conflict', message: 'x' })).toBeNull();
    expect(gatewayErrorEvent({ type: 'error', message: 'no code' })).toBeNull();
    expect(gatewayErrorEvent({ type: 'chip', code: 'a', message: 'b' })).toBeNull();
    expect(gatewayErrorEvent(null)).toBeNull();
  });

  test('parseSttLoadState and parseSttRecovered keep a session id and drop an empty one', () => {
    expect(parseSttLoadState({ type: 'stt_loading', session_id: 's1' }, 'stt_loading')).toEqual({ session_id: 's1' });
    expect(parseSttLoadState({ type: 'stt_ready', session_id: '' }, 'stt_ready')).toEqual({});
    expect(parseSttLoadState({ type: 'stt_ready' }, 'stt_loading')).toBeNull();
    expect(parseSttRecovered({ type: 'stt_recovered', session_id: 's2' })).toEqual({ session_id: 's2' });
    expect(parseSttRecovered({ type: 'stt_recovered', session_id: 4 })).toEqual({});
    expect(parseSttRecovered({ type: 'stt_error' })).toBeNull();
  });
});

describe('the cue events, the version floor and the owner store keep their shapes', () => {
  test('announce and laughter cues', () => {
    const announce: AnnounceCueEvent = { type: 'announce_cue', id: 'a1', source: 'alarm', critical: true, here: false };
    expect(announceCueEvent(announce)).toEqual(announce);
    const laugh: LaughterCueEvent = { type: 'laughter', after_reply: true, since_reply_ms: 800 };
    expect(laughterCueEvent(laugh)).toEqual(laugh);
  });

  test('a client version and the update it is told it needs', () => {
    const own: ClientVersion = { product: 'my-client', version: '1.2.0', update_via: 'other' };
    expect(helloClientVersion(own)).toEqual(own);
    const update: UpdateNeeded = { side: 'client', product: 'my-client', version: '1.2.0', floor: '1.3.0', update_via: 'other' };
    expect(parseUpdateNeeded(update)).toEqual(update);
  });

  test('an owner receipt store a client supplies', () => {
    const items = new Map<string, string>();
    const store: OwnerReceiptStore = createWebStorageOwnerStore(
      () => ({ getItem: (key) => items.get(key) ?? null, setItem: (key, value) => void items.set(key, value) }),
      'my-client',
    );
    expect(store.load('ws://127.0.0.1:28780')).toBeNull();
  });
});

describe('the dictation words a client sends and reads', () => {
  test('a hold names its focus and source; a review choice and an insert proof parse', () => {
    const focus: DictationFocusIdentity = { pid: 42, bundle_id: 'com.example.editor', captured_at_ms: 1 };
    const source: DictationHoldSource = 'remote';
    const state: DictationHoldState = 'pressed';
    const options: DictationHoldOptions = { literal: false, focus, source };
    expect(encodeDictationHold(state, options)).toEqual({ type: 'dictation_hold', state, literal: false, focus, source });
    const choice: DictationReviewChoice = 'send';
    expect(parseDictationReview({ type: 'dictation_review', request_id: 'r1', choice })).toEqual({ requestId: 'r1', choice });
    const proof: DictationInsertProof = { receipt_id: 'rc1', location: 0, length: 5, chars: 5, text_provable: true, binding: 'range' };
    expect(insertProofFrom({ proof })).toEqual(proof);
    const refusal: DictationInsertRefusal = { reason: 'target_changed_app', expected: 'com.example.editor' };
    const verdict: DictationTidyVerdict = { keptWordRatio: 1, deletionsOnly: true, passed: true, reason: null, source: null };
    expect(insertRefusalFrom({ ok: false, reason: refusal.reason, expected: refusal.expected })).toEqual(refusal);
    expect(verdict.passed).toBe(true);
  });

  test('the capture, playback and profile shapes a skin reads back', () => {
    const sent: CaptureSend[] = ['sent', 'not_offered', 'not_connected'];
    const history: PlaybackHistoryRead = { live_generation: null, segments: [] };
    const voice: VoiceProfileInfo = { id: 'default', label: 'Default', description: null };
    expect([sent.length, history.segments.length, voice.id]).toEqual([3, 0, 'default']);
  });
});

describe('the presentation reports a skin sends', () => {
  test('screen categories, media routes, sidecars, render receipts and visemes', () => {
    const category: ScreenCategory = 'editor';
    expect(SCREEN_CATEGORIES).toContain(category);
    expect(screenContextReportControl({ bundleId: null, category, idleS: 3 })).not.toBeNull();
    const state: MediaRouteState = 'active';
    const selection: MediaRouteSelection = 'default';
    expect(mediaRouteReportControl({ route: 'microphone', generation: 1, state, selection })).not.toBeNull();
    const sidecar: SidecarHealth = { name: 'convo-gpui', state: 'running', restarts: 0, restartLimit: 3 };
    expect(sidecarHealthFrom({ name: 'convo-gpui', state: 'running', restarts: 0, restart_limit: 3 })).toEqual(sidecar);
    const drawn: RenderReceipt = { outcome: 'drawn' };
    expect(renderReceiptControl('r-1', 'card.v1', drawn)).toEqual({ type: 'render_receipt', render_id: 'r-1', kind: 'card.v1', outcome: 'drawn' });
    const shut: Viseme | null = visemeFor(0, 0.5);
    expect(shut).toBeNull();
  });
});
