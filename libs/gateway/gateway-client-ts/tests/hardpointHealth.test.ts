import { describe, expect, test } from 'bun:test';
import {
  HARDPOINT_ADVISOR_ACTIONS,
  HARDPOINT_HEALTH_STATUSES,
  HARDPOINT_SLOTS,
  INITIAL_HARDPOINT_TRANSITION_STATE,
  MAX_HARDPOINT_HEALTH_RECEIPTS,
  parseHardpointSlotSnapshot,
  reduceHardpointTransition,
  summarizeHardpointSlotHealth,
  type HardpointSlotKind,
  type HardpointTransitionReceipt,
  type HardpointTransitionState,
} from '../src/index';

const VALID_DIGEST_A = 'sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
const VALID_DIGEST_B = 'sha256:fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210';

function openState(slot: HardpointSlotKind): HardpointTransitionState {
  const snapshot = parseHardpointSlotSnapshot({
    slot,
    attached_model_id: `${slot}-current-v1`,
    prior_working_model_id: `${slot}-prior-v0`,
    options: [
      {
        model_id: `${slot}-prior-v0`,
        provider: 'built-in',
        runtime: 'in_process',
        pinned_digest: VALID_DIGEST_A,
        pin_status: 'pinned',
        compatible: true,
        is_attached: false,
      },
      {
        model_id: `${slot}-current-v1`,
        provider: 'pack',
        runtime: 'mlx_local',
        pinned_digest: VALID_DIGEST_B,
        pin_status: 'pinned',
        compatible: true,
        is_attached: true,
      },
      {
        model_id: `${slot}-next-v2`,
        provider: 'pack',
        runtime: 'mlx_local',
        pinned_digest: VALID_DIGEST_B,
        pin_status: 'pinned',
        compatible: true,
        is_attached: false,
      },
    ],
  });
  return reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, { type: 'OPEN_SLOT', snapshot });
}

function committed(slot: HardpointSlotKind, id: string): HardpointTransitionReceipt {
  return { outcome: 'committed', slot, applied_model_id: id, probe_ms: 25, note: null };
}

function autoRb(slot: HardpointSlotKind, restored: string): HardpointTransitionReceipt {
  return { outcome: 'auto_rolled_back', slot, reason: 'probe failed', restored_model_id: restored };
}

function failed(slot: HardpointSlotKind): HardpointTransitionReceipt {
  return { outcome: 'failed', slot, reason: 'worker timeout' };
}

describe('summarizeHardpointSlotHealth', () => {
  test('exports closed status and advisor action vocabularies', () => {
    expect(HARDPOINT_HEALTH_STATUSES).toEqual([
      'healthy',
      'transitioning',
      'rollback_in_progress',
      'degraded',
      'unhealthy',
    ]);
    expect(HARDPOINT_ADVISOR_ACTIONS).toEqual(['stay', 'retry', 'rollback', 'inspect']);
  });

  test('healthy and in-flight forward switch recommend stay', () => {
    const state = openState('tts');
    const healthy = summarizeHardpointSlotHealth(state, [committed('tts', 'tts-current-v1')]);
    expect(healthy.status).toBe('healthy');
    expect(healthy.statusBadge.tone).toBe('ok');
    expect(healthy.recommendedAction).toBe('stay');
    expect(healthy.flapping).toBe(false);
    expect(healthy.rollbackInProgress).toBe(false);
    expect(healthy.rollbackAvailable).toBe(true);
    expect(healthy.rollbackTargetModelId).toBe('tts-prior-v0');

    let switching = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'tts-next-v2' });
    switching = reduceHardpointTransition(switching, { type: 'PREVIEW' });
    switching = reduceHardpointTransition(switching, {
      type: 'CONFIRM',
      confirmPhrase: 'switch tts to tts-next-v2',
    });
    const inFlight = summarizeHardpointSlotHealth(switching, []);
    expect(inFlight.status).toBe('transitioning');
    expect(inFlight.recommendedAction).toBe('stay');
    expect(inFlight.rollbackInProgress).toBe(false);
    expect(inFlight.rollbackAvailable).toBe(false);
  });

  test('detects active rollback in progress from reducer state and explicit option', () => {
    let rolling = reduceHardpointTransition(openState('stt'), { type: 'REQUEST_ROLLBACK' });
    rolling = reduceHardpointTransition(rolling, {
      type: 'CONFIRM',
      confirmPhrase: 'rollback stt to stt-prior-v0',
    });
    const summary = summarizeHardpointSlotHealth(rolling, []);
    expect(summary.status).toBe('rollback_in_progress');
    expect(summary.statusBadge.label).toBe('rollback in progress');
    expect(summary.rollbackInProgress).toBe(true);
    expect(summary.rollbackAvailable).toBe(false);
    expect(summary.recommendedAction).toBe('inspect');

    const explicit = summarizeHardpointSlotHealth(openState('brain'), [], { rollbackInProgress: true });
    expect(explicit.status).toBe('rollback_in_progress');
    expect(explicit.rollbackInProgress).toBe(true);
    expect(explicit.recommendedAction).toBe('inspect');
  });

  test('single failure recommends retry while flapping and repeated failures recommend inspect', () => {
    const state = openState('tts');
    const single = summarizeHardpointSlotHealth(state, [failed('tts')]);
    expect(single.status).toBe('degraded');
    expect(single.flapping).toBe(false);
    expect(single.recentFailureCount).toBe(1);
    expect(single.recommendedAction).toBe('retry');

    const twoFail = summarizeHardpointSlotHealth(state, [failed('tts'), failed('tts')]);
    expect(twoFail.status).toBe('unhealthy');
    expect(twoFail.flapping).toBe(true);
    expect(twoFail.consecutiveFailureCount).toBe(2);
    expect(twoFail.recommendedAction).toBe('inspect');

    const flap = summarizeHardpointSlotHealth(state, [
      autoRb('tts', 'tts-prior-v0'),
      failed('stt'),
      committed('tts', 'tts-next-v2'),
      autoRb('tts', 'tts-prior-v0'),
    ]);
    expect(flap.recentReceiptCount).toBe(3);
    expect(flap.recentRollbackCount).toBe(2);
    expect(flap.flapping).toBe(true);
    expect(flap.status).toBe('unhealthy');
    expect(flap.recommendedAction).toBe('inspect');
  });

  test('degraded or unhealthy slot recommends rollback only when safe target exists', () => {
    const state = openState('vision');
    const degraded = summarizeHardpointSlotHealth(state, [], { slotDegraded: true });
    expect(degraded.status).toBe('degraded');
    expect(degraded.recommendedAction).toBe('rollback');
    expect(degraded.advice).toContain('vision-prior-v0');

    const unhealthy = summarizeHardpointSlotHealth(state, [], { slotUnhealthy: true });
    expect(unhealthy.status).toBe('unhealthy');
    expect(unhealthy.recommendedAction).toBe('rollback');

    const noRbState: HardpointTransitionState = { ...state, priorWorkingModelId: null };
    const unhealthyNoRb = summarizeHardpointSlotHealth(noRbState, [], { slotUnhealthy: true });
    expect(unhealthyNoRb.status).toBe('unhealthy');
    expect(unhealthyNoRb.rollbackAvailable).toBe(false);
    expect(unhealthyNoRb.recommendedAction).toBe('inspect');
  });

  test('seeded adversarial receipt streams respect bounds and invariants', () => {
    let seed = 0x16abba12n;
    const nextU32 = (): number => {
      seed = (seed + 0x9e3779b97f4a7c15n) & 0xffffffffffffffffn;
      let z = seed;
      z = ((z ^ (z >> 30n)) * 0xbf58476d1ce4e5b9n) & 0xffffffffffffffffn;
      z = ((z ^ (z >> 27n)) * 0x94d049bb133111ebn) & 0xffffffffffffffffn;
      return Number((z ^ (z >> 31n)) & 0xffffffffn);
    };

    const state = openState('decision');
    for (let i = 0; i < 64; i += 1) {
      const len = nextU32() % 140;
      const receipts: HardpointTransitionReceipt[] = [];
      for (let j = 0; j < len; j += 1) {
        const slot = HARDPOINT_SLOTS[nextU32() % HARDPOINT_SLOTS.length] ?? 'decision';
        const kind = nextU32() % 3;
        if (kind === 0) receipts.push(committed(slot, 'decision-current-v1'));
        else if (kind === 1) receipts.push(autoRb(slot, 'decision-prior-v0'));
        else receipts.push(failed(slot));
      }
      const summary = summarizeHardpointSlotHealth(state, receipts, {
        recentWindow: nextU32() % 200,
        flapThreshold: nextU32() % 32,
        rollbackInProgress: (nextU32() & 1) === 1,
        slotDegraded: (nextU32() & 1) === 1,
        slotUnhealthy: (nextU32() & 1) === 1,
      });
      expect(summary.recentReceiptCount).toBeLessThanOrEqual(MAX_HARDPOINT_HEALTH_RECEIPTS);
      expect(summary.recentFailureCount).toBeLessThanOrEqual(summary.recentReceiptCount);
      expect(summary.recentRollbackCount).toBeLessThanOrEqual(summary.recentFailureCount);
      expect(summary.consecutiveFailureCount).toBeLessThanOrEqual(summary.recentFailureCount);
      if (summary.rollbackInProgress) {
        expect(summary.status).toBe('rollback_in_progress');
        expect(summary.recommendedAction).toBe('inspect');
      }
      if (summary.flapping && !summary.rollbackInProgress) {
        expect(summary.recommendedAction).toBe('inspect');
      }
    }
  });
});
