import { describe, expect, test } from 'bun:test';
import {
  HARDPOINT_PIN_STATUSES,
  HARDPOINT_SLOTS,
  HardpointTransitionParseError,
  INITIAL_HARDPOINT_TRANSITION_STATE,
  MAX_HARDPOINT_MODEL_ID_LEN,
  actionFromTransitionReceipt,
  canRollbackHardpoint,
  formatHardpointFootprint,
  parseHardpointModelOption,
  parseHardpointSlotSnapshot,
  parseHardpointTransitionReceipt,
  reduceHardpointTransition,
  selectHardpointTransitionView,
  type HardpointModelOption,
  type HardpointPinStatus,
  type HardpointSlotKind,
  type HardpointSlotSnapshot,
  type HardpointTransitionAction,
  type HardpointTransitionState,
} from '../src/hardpointTransition';

const PROTO_KEYS = ['__proto__', 'constructor', 'prototype', 'toString', 'valueOf'] as const;

function makeMulberry32(seed: number): () => number {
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

function buildRandomSnapshot(rng: () => number, slot: HardpointSlotKind): HardpointSlotSnapshot {
  const attachedIdx = Math.floor(rng() * 5);
  const options: HardpointModelOption[] = [];
  for (let i = 0; i < 5; i += 1) {
    const pinStatus: HardpointPinStatus = i === 3 ? 'digest_mismatch' : pick(rng, HARDPOINT_PIN_STATUSES);
    const compatible = i === 4 ? false : rng() > 0.2;
    options.push(
      parseHardpointModelOption({
        model_id: `${slot}-m${i}`,
        provider: 'pack',
        runtime: 'mlx_local',
        pinned_digest: pinStatus === 'unpinned' ? null : `sha256:d${i}`,
        pin_status: pinStatus,
        compatible,
        incompatibility_reason: compatible ? null : 'unsupported',
        latency_p90_ms: Math.floor(rng() * 120),
        memory_peak_mb: Math.floor(rng() * 1024),
        is_attached: i === attachedIdx,
      }),
    );
  }
  return parseHardpointSlotSnapshot({ slot, options });
}

function buildRandomAction(rng: () => number, state: HardpointTransitionState): HardpointTransitionAction {
  const roll = Math.floor(rng() * 12);
  if (roll === 0) return { type: 'OPEN_SLOT', snapshot: buildRandomSnapshot(rng, pick(rng, HARDPOINT_SLOTS)) };
  if (roll === 1) {
    const id = state.options.length > 0 && rng() > 0.25 ? pick(rng, state.options).model_id : 'unknown-m\u0085';
    return { type: 'SELECT_CANDIDATE', modelId: id };
  }
  if (roll === 2) return { type: 'PREVIEW' };
  if (roll === 3) return { type: 'REQUEST_CONFIRM' };
  if (roll === 4 || roll === 5) {
    const phrase = state.preview && rng() > 0.35 ? ` ${state.preview.confirm_phrase} ` : 'wrong phrase';
    const inFlight = rng() < 0.2 ? pick(rng, HARDPOINT_SLOTS) : null;
    return { type: 'CONFIRM', confirmPhrase: phrase, inFlightSlot: inFlight };
  }
  if (roll === 6) {
    const target = state.preview?.target_model_id ?? (state.options[0]?.model_id ?? 'fallback-m0');
    const slot = rng() < 0.2 ? pick(rng, HARDPOINT_SLOTS) : state.slot;
    return { type: 'APPLY_COMMITTED', appliedModelId: target, probeMs: rng() < 0.2 ? Number.NaN : 18, slot };
  }
  if (roll === 7) {
    const restored = state.attachedModelId ?? 'restored-m0';
    return { type: 'APPLY_AUTO_ROLLED_BACK', reason: 'probe timeout', restoredModelId: restored, slot: state.slot };
  }
  if (roll === 8) return { type: 'APPLY_FAILED', reason: 'worker exited', slot: state.slot };
  if (roll === 9) return { type: 'REQUEST_ROLLBACK' };
  if (roll === 10) return { type: 'CANCEL' };
  const receipt = parseHardpointTransitionReceipt({ outcome: 'failed', slot: state.slot, reason: 'boom' });
  return actionFromTransitionReceipt(receipt);
}

function assertStateInvariants(prev: HardpointTransitionState, action: HardpointTransitionAction, next: HardpointTransitionState): void {
  expect(Object.isFrozen(next)).toBe(true);
  expect(next.transitionCount).toBeGreaterThanOrEqual(prev.transitionCount);
  if (next.phase === 'transitioning') {
    expect(next.activeTransitionSlot).toBe(next.slot);
    expect(next.slot).not.toBeNull();
  } else {
    expect(next.activeTransitionSlot).toBeNull();
  }
  if (prev.phase === 'transitioning' && !action.type.startsWith('APPLY_')) {
    expect(next.phase).toBe('transitioning');
    expect(next.slot).toBe(prev.slot);
    expect(next.attachedModelId).toBe(prev.attachedModelId);
    expect(next.lastError?.code).toBe('transition_in_progress');
  }
  if (next.preview !== null) {
    const opt = next.options.find((o) => o.model_id === next.preview!.target_model_id);
    expect(opt).toBeDefined();
    expect(opt!.compatible).toBe(true);
    expect(opt!.pin_status).not.toBe('digest_mismatch');
  }
  const view = selectHardpointTransitionView(next, next.preview?.confirm_phrase ?? '');
  expect(view.isLocked).toBe(next.phase === 'transitioning');
  expect(view.buttons.rollback.enabled).toBe(canRollbackHardpoint(next));
  const rb = reduceHardpointTransition(next, { type: 'REQUEST_ROLLBACK' });
  expect(rb.phase === 'confirm_pending' && rb.lastError === null).toBe(canRollbackHardpoint(next));
}

describe('hardpointTransition adversarial formal verification', () => {
  test('wire parsers fail closed on C0/C1 control chars, oversized IDs, non-finite numbers, and prototype pollution (512 trials)', () => {
    const rng = makeMulberry32(0x41a2_9c03);
    const protoKeysBefore = Object.getOwnPropertyNames(Object.prototype);

    for (let trial = 0; trial < 512; trial += 1) {
      const mode = trial % 8;
      if (mode === 0) {
        const ctrl = trial % 2 === 0 ? Math.floor(rng() * 0x20) : 0x7f + Math.floor(rng() * 0x21);
        const badId = `m${String.fromCharCode(ctrl)}x`;
        expect(() =>
          parseHardpointModelOption({
            model_id: badId,
            provider: 'p',
            runtime: 'r',
            pin_status: 'pinned',
            compatible: true,
            is_attached: false,
          }),
        ).toThrow(HardpointTransitionParseError);
      } else if (mode === 1) {
        const key = pick(rng, PROTO_KEYS);
        const raw = `{"${key}":{"polluted":true,"slot":"stt"},"slot":"stt","options":[]}`;
        const parsed = parseHardpointSlotSnapshot(raw);
        expect(parsed.slot).toBe('stt');
        expect(parsed.options).toEqual([]);
      } else if (mode === 2) {
        const inherited = Object.create({ slot: 'stt', options: [] });
        expect(() => parseHardpointSlotSnapshot(inherited)).toThrow(HardpointTransitionParseError);
      } else if (mode === 3) {
        const badNum = pick(rng, [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, -0.001]);
        expect(() =>
          parseHardpointModelOption({
            model_id: 'valid-id',
            provider: 'p',
            runtime: 'r',
            pin_status: 'pinned',
            compatible: true,
            latency_p90_ms: badNum,
            is_attached: false,
          }),
        ).toThrow(HardpointTransitionParseError);
      } else if (mode === 4) {
        const oversized = 'a'.repeat(MAX_HARDPOINT_MODEL_ID_LEN + 1 + Math.floor(rng() * 64));
        expect(() =>
          parseHardpointTransitionReceipt({ outcome: 'committed', slot: 'stt', applied_model_id: oversized }),
        ).toThrow(HardpointTransitionParseError);
      } else if (mode === 5) {
        const badSlot = pick(rng, [...PROTO_KEYS, 'avatar', '', 'stt\u0085']);
        expect(() => parseHardpointSlotSnapshot({ slot: badSlot, options: [] })).toThrow(HardpointTransitionParseError);
      } else if (mode === 6) {
        expect(() =>
          parseHardpointSlotSnapshot({
            slot: 'brain',
            attached_model_id: 'm1',
            options: [
              { model_id: 'm1', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: false },
              { model_id: 'm2', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: true },
            ],
          }),
        ).toThrow(HardpointTransitionParseError);
      } else {
        const badJson = pick(rng, ['{', 'null', '[]', '123', '"str"', 'true']);
        expect(() => parseHardpointTransitionReceipt(badJson)).toThrow(HardpointTransitionParseError);
      }
    }

    expect(Object.getOwnPropertyNames(Object.prototype)).toEqual(protoKeysBefore);
    expect(Reflect.get(Object.prototype, 'polluted')).toBeUndefined();
  });

  test('formatHardpointFootprint and direct OPEN_SLOT/CONFIRM reject non-finite numbers and control-char IDs', () => {
    const rng = makeMulberry32(0x77b1_3309);
    const adversarialNums = [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, -1, -100.5, null, 0, 42];
    for (let trial = 0; trial < 256; trial += 1) {
      const mem = pick(rng, adversarialNums);
      const lat = pick(rng, adversarialNums);
      const text = formatHardpointFootprint(mem, lat);
      expect(text.includes('NaN')).toBe(false);
      expect(text.includes('Infinity')).toBe(false);
      expect(text.includes('-')).toBe(false);
    }

    const badSnapshot: HardpointSlotSnapshot = {
      slot: 'stt',
      attached_model_id: 'bad\u0085id',
      prior_working_model_id: null,
      options: [],
    };
    const rejected = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, { type: 'OPEN_SLOT', snapshot: badSnapshot });
    expect(rejected.lastError?.code).toBe('invalid_model_id');
    expect(rejected.slot).toBeNull();
  });

  test('canRollbackHardpoint matches REQUEST_ROLLBACK eligibility when prior model becomes digest_mismatch or incompatible', () => {
    const snap = parseHardpointSlotSnapshot({
      slot: 'stt',
      attached_model_id: 'm-new',
      prior_working_model_id: 'm-old-bad',
      options: [
        { model_id: 'm-new', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: true },
        { model_id: 'm-old-bad', provider: 'p', runtime: 'r', pin_status: 'digest_mismatch', compatible: true, is_attached: false },
      ],
    });
    const state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, { type: 'OPEN_SLOT', snapshot: snap });
    expect(canRollbackHardpoint(state)).toBe(false);
    expect(selectHardpointTransitionView(state).buttons.rollback.enabled).toBe(false);
    const rb = reduceHardpointTransition(state, { type: 'REQUEST_ROLLBACK' });
    expect(rb.lastError?.code).toBe('digest_mismatch');
  });

  test('state machine upholds lock, eligibility, rollback-equivalence, and immutability across 512 randomized traces', () => {
    const rng = makeMulberry32(0xc0ff_ee42);
    for (let trace = 0; trace < 512; trace += 1) {
      let state: HardpointTransitionState = INITIAL_HARDPOINT_TRANSITION_STATE;
      const steps = 6 + Math.floor(rng() * 14);
      for (let step = 0; step < steps; step += 1) {
        const action = buildRandomAction(rng, state);
        const next = reduceHardpointTransition(state, action);
        assertStateInvariants(state, action, next);
        state = next;
      }
    }
  });
});
