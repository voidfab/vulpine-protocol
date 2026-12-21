import { describe, expect, test } from 'bun:test';

import {
  HARDPOINT_PIN_STATUSES,
  HARDPOINT_SLOTS,
  HARDPOINT_TRANSITION_PHASES,
  HARDPOINT_TRANSITION_RISKS,
  HardpointTransitionParseError,
  INITIAL_HARDPOINT_TRANSITION_STATE,
  MAX_HARDPOINT_MODEL_ID_LEN,
  actionFromTransitionReceipt,
  canRollbackHardpoint,
  formatHardpointFootprint,
  hardpointPinStatusLabel,
  hardpointSlotLabel,
  hardpointSlotRequiresRestart,
  hardpointSlotTakesEffect,
  isHardpointModelSelectable,
  parseHardpointModelOption,
  parseHardpointSlotSnapshot,
  parseHardpointTransitionReceipt,
  reduceHardpointTransition,
  selectHardpointTransitionView,
  type HardpointBadgeTone,
  type HardpointBadgeView,
  type HardpointButtonState,
  type HardpointModelOption,
  type HardpointModelOptionView,
  type HardpointParseErrorCode,
  type HardpointPinBadgeView,
  type HardpointPinStatus,
  type HardpointRiskBadgeView,
  type HardpointRollbackButtonState,
  type HardpointSlotKind,
  type HardpointSlotSnapshot,
  type HardpointTransitionAction,
  type HardpointTransitionButtonsView,
  type HardpointTransitionError,
  type HardpointTransitionErrorCode,
  type HardpointTransitionPhase,
  type HardpointTransitionPreview,
  type HardpointTransitionReceipt,
  type HardpointTransitionRisk,
  type HardpointTransitionState,
  type HardpointTransitionView,
} from '../src/index';

function expectParseCode(fn: () => unknown, expectedCode: HardpointParseErrorCode): void {
  let caught: unknown = null;
  try {
    fn();
  } catch (err) {
    caught = err;
  }
  expect(caught).toBeInstanceOf(HardpointTransitionParseError);
  if (caught instanceof HardpointTransitionParseError) {
    expect(caught.code).toBe(expectedCode);
  }
}

function sampleSnapshot(slot: HardpointSlotKind): HardpointSlotSnapshot {
  return parseHardpointSlotSnapshot({
    slot,
    options: [
      {
        model_id: `${slot}-current-v1`,
        provider: 'built-in',
        runtime: 'in_process',
        pinned_digest: 'sha256:pin-v1',
        pin_status: 'pinned',
        compatible: true,
        latency_p90_ms: 45,
        memory_peak_mb: 320,
        is_attached: true,
      },
      {
        model_id: `${slot}-next-v2`,
        provider: 'pack',
        runtime: 'mlx_local',
        pinned_digest: 'sha256:pin-v2',
        pin_status: 'pinned',
        compatible: true,
        latency_p90_ms: 30,
        memory_peak_mb: 512,
        is_attached: false,
      },
      {
        model_id: `${slot}-unpinned-v3`,
        provider: 'user',
        runtime: 'http_sidecar',
        pin_status: 'unpinned',
        compatible: true,
        latency_p90_ms: 60,
        memory_peak_mb: null,
        is_attached: false,
      },
      {
        model_id: `${slot}-bad-digest`,
        provider: 'pack',
        runtime: 'mlx_local',
        pinned_digest: 'sha256:mismatch',
        pin_status: 'digest_mismatch',
        compatible: true,
        is_attached: false,
      },
      {
        model_id: `${slot}-incompatible`,
        provider: 'user',
        runtime: 'gpu_only',
        pin_status: 'pinned',
        compatible: false,
        incompatibility_reason: 'requires 24GB unified memory',
        is_attached: false,
      },
    ],
  });
}

describe('hardpoint metadata and constants parity', () => {
  test('exposes all 6 slots, pin statuses, phases, risks and restart semantics', () => {
    expect([...HARDPOINT_SLOTS]).toEqual(['stt', 'tts', 'brain', 'decision', 'wake', 'vision']);
    expect([...HARDPOINT_PIN_STATUSES]).toEqual(['pinned', 'unpinned', 'digest_mismatch']);
    expect([...HARDPOINT_TRANSITION_PHASES]).toEqual([
      'idle',
      'selecting_model',
      'previewing',
      'confirm_pending',
      'transitioning',
      'committed',
      'rolled_back',
      'failed',
    ]);
    expect([...HARDPOINT_TRANSITION_RISKS]).toEqual(['standard', 'elevated']);
    expect(MAX_HARDPOINT_MODEL_ID_LEN).toBe(128);

    const labels = HARDPOINT_SLOTS.map((slot) => hardpointSlotLabel(slot));
    expect(labels).toEqual([
      'Speech-to-Text',
      'Text-to-Speech',
      'Brain',
      'Decision Router',
      'Wake Detector',
      'Vision',
    ]);

    expect(hardpointSlotRequiresRestart('decision')).toBe(true);
    expect(hardpointSlotRequiresRestart('wake')).toBe(true);
    expect(hardpointSlotRequiresRestart('stt')).toBe(false);
    expect(hardpointSlotRequiresRestart('tts')).toBe(false);
    expect(hardpointSlotRequiresRestart('brain')).toBe(false);
    expect(hardpointSlotRequiresRestart('vision')).toBe(false);
    expect(hardpointSlotTakesEffect('decision')).toBe('after the gateway restarts');
    expect(hardpointSlotTakesEffect('stt')).toBe('next session; live sessions keep theirs');
    expect(hardpointPinStatusLabel('digest_mismatch')).toBe('digest mismatch');
    expect(formatHardpointFootprint(512, 30)).toBe('512 MB · 30 ms p90');
    expect(formatHardpointFootprint(512, null)).toBe('512 MB');
    expect(formatHardpointFootprint(null, 30)).toBe('30 ms p90');
    expect(formatHardpointFootprint(null, null)).toBe('footprint unknown');
  });
});

describe('strict fail-closed wire/JSON parsers', () => {
  test('parses valid model option, slot snapshot, and transition receipts from JSON or objects', () => {
    const opt: HardpointModelOption = parseHardpointModelOption(
      JSON.stringify({
        model_id: 'parakeet-v3',
        provider: 'built-in',
        runtime: 'mlx_local',
        pinned_digest: 'sha256:parakeet-v3',
        pin_status: 'pinned',
        compatible: true,
        latency_p90_ms: 42,
        memory_peak_mb: 640,
        is_attached: false,
      }),
    );
    expect(opt.footprint_summary).toBe('640 MB · 42 ms p90');
    expect(isHardpointModelSelectable(opt)).toBe(true);

    const committed: HardpointTransitionReceipt = parseHardpointTransitionReceipt(
      JSON.stringify({ outcome: 'committed', slot: 'stt', applied_model_id: 'parakeet-v3', probe_ms: 19, note: 'warm' }),
    );
    expect(committed.outcome).toBe('committed');
    const autoRb = parseHardpointTransitionReceipt({
      outcome: 'auto_rolled_back',
      slot: 'tts',
      reason: 'health probe timed out',
      restored_model_id: 'tts-current-v1',
    });
    expect(autoRb.outcome).toBe('auto_rolled_back');
    const failed = parseHardpointTransitionReceipt({ outcome: 'failed', reason: 'worker crashed' });
    expect(failed.outcome).toBe('failed');
  });

  test('fails closed on malformed payloads, unknown slots, missing IDs, and non-finite numbers', () => {
    expectParseCode(() => parseHardpointModelOption('{bad json'), 'invalid_json');
    expectParseCode(() => parseHardpointModelOption([]), 'invalid_type');
    expectParseCode(
      () =>
        parseHardpointModelOption({
          model_id: '',
          provider: 'pack',
          runtime: 'mlx',
          pin_status: 'pinned',
          compatible: true,
          is_attached: false,
        }),
      'missing_id',
    );
    expectParseCode(
      () =>
        parseHardpointModelOption({
          model_id: 'a'.repeat(MAX_HARDPOINT_MODEL_ID_LEN + 1),
          provider: 'pack',
          runtime: 'mlx',
          pin_status: 'pinned',
          compatible: true,
          is_attached: false,
        }),
      'invalid_model_id',
    );
    expectParseCode(
      () =>
        parseHardpointModelOption({
          model_id: 'bad\nid',
          provider: 'pack',
          runtime: 'mlx',
          pin_status: 'pinned',
          compatible: true,
          is_attached: false,
        }),
      'invalid_model_id',
    );
    expectParseCode(
      () =>
        parseHardpointModelOption({
          model_id: 'm1',
          provider: 'pack',
          runtime: 'mlx',
          pin_status: 'tampered',
          compatible: true,
          is_attached: false,
        }),
      'invalid_enum',
    );
    expectParseCode(
      () =>
        parseHardpointModelOption({
          model_id: 'm1',
          provider: 'pack',
          runtime: 'mlx',
          pin_status: 'pinned',
          compatible: true,
          latency_p90_ms: Number.NaN,
          is_attached: false,
        }),
      'non_finite_number',
    );
    expectParseCode(
      () =>
        parseHardpointModelOption({
          model_id: 'm1',
          provider: 'pack',
          runtime: 'mlx',
          pin_status: 'pinned',
          compatible: true,
          memory_peak_mb: Number.POSITIVE_INFINITY,
          is_attached: false,
        }),
      'non_finite_number',
    );
    expectParseCode(
      () =>
        parseHardpointModelOption({
          model_id: 'm1',
          provider: 'pack',
          runtime: 'mlx',
          pin_status: 'pinned',
          compatible: true,
          latency_p90_ms: -5,
          is_attached: false,
        }),
      'non_finite_number',
    );
    expectParseCode(() => parseHardpointSlotSnapshot({ slot: 'avatar', options: [] }), 'unknown_slot');
    expectParseCode(
      () =>
        parseHardpointSlotSnapshot({
          slot: 'stt',
          options: [
            { model_id: 'dup', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: false },
            { model_id: 'dup', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: false },
          ],
        }),
      'duplicate_model_id',
    );
    expectParseCode(
      () =>
        parseHardpointSlotSnapshot({
          slot: 'stt',
          options: [
            { model_id: 'a', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: true },
            { model_id: 'b', provider: 'p', runtime: 'r', pin_status: 'pinned', compatible: true, is_attached: true },
          ],
        }),
      'multiple_attached_models',
    );
    expectParseCode(() => parseHardpointTransitionReceipt({ outcome: 'unknown' }), 'invalid_enum');
    expectParseCode(
      () => parseHardpointTransitionReceipt({ outcome: 'committed', applied_model_id: 'm2', probe_ms: Number.NaN }),
      'non_finite_number',
    );
    expectParseCode(
      () => parseHardpointTransitionReceipt({ outcome: 'committed', slot: 'bogus', applied_model_id: 'm2' }),
      'unknown_slot',
    );
  });
});

describe('hardpoint transition reducer lifecycle across all 6 slots', () => {
  test('executes OPEN_SLOT -> SELECT -> PREVIEW -> CONFIRM -> COMMITTED -> REQUEST_ROLLBACK -> COMMITTED for every slot', () => {
    for (const slot of HARDPOINT_SLOTS) {
      let state: HardpointTransitionState = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
        type: 'OPEN_SLOT',
        snapshot: sampleSnapshot(slot),
      });
      expect(state.slot).toBe(slot);
      expect(state.phase).toBe('selecting_model');
      expect(state.attachedModelId).toBe(`${slot}-current-v1`);
      expect(canRollbackHardpoint(state)).toBe(false);

      state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: `${slot}-next-v2` });
      expect(state.selectedModelId).toBe(`${slot}-next-v2`);
      expect(state.lastError).toBeNull();

      state = reduceHardpointTransition(state, { type: 'PREVIEW' });
      expect(state.phase).toBe('previewing');
      const preview: HardpointTransitionPreview | null = state.preview;
      expect(preview).not.toBeNull();
      expect(preview?.confirm_phrase).toBe(`switch ${slot} to ${slot}-next-v2`);
      expect(preview?.rollback_target_model_id).toBe(`${slot}-current-v1`);
      expect(preview?.risk).toBe(hardpointSlotRequiresRestart(slot) ? 'elevated' : 'standard');

      state = reduceHardpointTransition(state, { type: 'REQUEST_CONFIRM' });
      expect(state.phase).toBe('confirm_pending');

      state = reduceHardpointTransition(state, {
        type: 'CONFIRM',
        confirmPhrase: `switch ${slot} to ${slot}-next-v2`,
      });
      expect(state.phase).toBe('transitioning');
      expect(state.activeTransitionSlot).toBe(slot);

      const receipt = parseHardpointTransitionReceipt({
        outcome: 'committed',
        slot,
        applied_model_id: `${slot}-next-v2`,
        probe_ms: 24,
        note: 'verified',
      });
      const commitAction: HardpointTransitionAction = actionFromTransitionReceipt(receipt);
      state = reduceHardpointTransition(state, commitAction);
      expect(state.phase).toBe('committed');
      expect(state.attachedModelId).toBe(`${slot}-next-v2`);
      expect(state.priorWorkingModelId).toBe(`${slot}-current-v1`);
      expect(state.transitionCount).toBe(1);
      expect(canRollbackHardpoint(state)).toBe(true);

      state = reduceHardpointTransition(state, { type: 'REQUEST_ROLLBACK' });
      expect(state.phase).toBe('confirm_pending');
      expect(state.preview?.confirm_phrase).toBe(`rollback ${slot} to ${slot}-current-v1`);

      state = reduceHardpointTransition(state, {
        type: 'CONFIRM',
        confirmPhrase: `rollback ${slot} to ${slot}-current-v1`,
      });
      expect(state.phase).toBe('transitioning');

      state = reduceHardpointTransition(state, {
        type: 'APPLY_COMMITTED',
        slot,
        appliedModelId: `${slot}-current-v1`,
        probeMs: 12,
      });
      expect(state.phase).toBe('committed');
      expect(state.attachedModelId).toBe(`${slot}-current-v1`);
      expect(state.transitionCount).toBe(2);
    }
  });

  test('blocks no-op, digest_mismatch, incompatible, and unknown candidates', () => {
    const state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
      type: 'OPEN_SLOT',
      snapshot: sampleSnapshot('brain'),
    });

    const noop = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'brain-current-v1' });
    expect(noop.lastError?.code).toBe('same_model_no_op');

    const digestBlocked = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'brain-bad-digest' });
    expect(digestBlocked.lastError?.code).toBe('digest_mismatch');

    const incompatBlocked = reduceHardpointTransition(state, {
      type: 'SELECT_CANDIDATE',
      modelId: 'brain-incompatible',
    });
    expect(incompatBlocked.lastError?.code).toBe('incompatible_model');

    const unknownBlocked = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'missing-model' });
    expect(unknownBlocked.lastError?.code).toBe('unknown_model');
  });

  test('enforces confirm phrase and blocks concurrent slot transitions', () => {
    let state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
      type: 'OPEN_SLOT',
      snapshot: sampleSnapshot('brain'),
    });
    state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'brain-unpinned-v3' });
    state = reduceHardpointTransition(state, { type: 'PREVIEW' });
    expect(state.preview?.risk).toBe('elevated');
    expect(state.preview?.warnings.length).toBeGreaterThan(0);

    const wrongPhrase = reduceHardpointTransition(state, { type: 'CONFIRM', confirmPhrase: 'yes do it' });
    expect(wrongPhrase.phase).toBe('confirm_pending');
    expect(wrongPhrase.lastError?.code).toBe('confirm_phrase_mismatch');

    const externalConcurrent = reduceHardpointTransition(wrongPhrase, {
      type: 'CONFIRM',
      confirmPhrase: 'switch brain to brain-unpinned-v3',
      inFlightSlot: 'stt',
    });
    expect(externalConcurrent.phase).toBe('confirm_pending');
    expect(externalConcurrent.lastError?.code).toBe('transition_in_progress');
    expect(externalConcurrent.lastError?.slot).toBe('stt');

    const transitioning = reduceHardpointTransition(wrongPhrase, {
      type: 'CONFIRM',
      confirmPhrase: 'switch brain to brain-unpinned-v3',
    });
    expect(transitioning.phase).toBe('transitioning');

    const openWhileLocked = reduceHardpointTransition(transitioning, {
      type: 'OPEN_SLOT',
      snapshot: sampleSnapshot('tts'),
    });
    expect(openWhileLocked.phase).toBe('transitioning');
    expect(openWhileLocked.slot).toBe('brain');
    expect(openWhileLocked.lastError?.code).toBe('transition_in_progress');

    const cancelWhileLocked = reduceHardpointTransition(transitioning, { type: 'CANCEL' });
    expect(cancelWhileLocked.phase).toBe('transitioning');
    expect(cancelWhileLocked.lastError?.code).toBe('transition_in_progress');

    const wrongSlotOutcome = reduceHardpointTransition(transitioning, {
      type: 'APPLY_COMMITTED',
      slot: 'tts',
      appliedModelId: 'brain-unpinned-v3',
    });
    expect(wrongSlotOutcome.phase).toBe('transitioning');
    expect(wrongSlotOutcome.lastError?.code).toBe('invalid_phase');
  });

  test('handles auto-rollback, failed outcomes, and cancel cleanly', () => {
    let state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
      type: 'OPEN_SLOT',
      snapshot: sampleSnapshot('tts'),
    });
    state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'tts-next-v2' });
    state = reduceHardpointTransition(state, { type: 'PREVIEW' });
    state = reduceHardpointTransition(state, { type: 'CONFIRM', confirmPhrase: 'switch tts to tts-next-v2' });

    const autoRbReceipt = parseHardpointTransitionReceipt({
      outcome: 'auto_rolled_back',
      slot: 'tts',
      reason: 'first-byte probe failed',
      restored_model_id: 'tts-current-v1',
    });
    const rolledBack = reduceHardpointTransition(state, actionFromTransitionReceipt(autoRbReceipt));
    expect(rolledBack.phase).toBe('rolled_back');
    expect(rolledBack.attachedModelId).toBe('tts-current-v1');
    expect(rolledBack.lastError?.code).toBe('auto_rolled_back');
    expect(rolledBack.lastNote).toBe('Restored prior working model automatically.');
    expect(canRollbackHardpoint(rolledBack)).toBe(false);

    const failReceipt = parseHardpointTransitionReceipt({ outcome: 'failed', slot: 'tts', reason: 'socket closed' });
    const failed = reduceHardpointTransition(state, actionFromTransitionReceipt(failReceipt));
    expect(failed.phase).toBe('failed');
    expect(failed.lastError?.code).toBe('transition_failed');

    const cancelled = reduceHardpointTransition(failed, { type: 'CANCEL' });
    expect(cancelled.phase).toBe('idle');
    expect(cancelled.preview).toBeNull();
    expect(cancelled.selectedModelId).toBeNull();
    expect(cancelled.lastError).toBeNull();
  });
});

describe('UI view-model selector', () => {
  test('projects idle, preview, confirmation prompt, and option badges', () => {
    const idleView: HardpointTransitionView = selectHardpointTransitionView(INITIAL_HARDPOINT_TRANSITION_STATE);
    const idleTone: HardpointBadgeTone = idleView.phaseBadge.tone;
    const idleButtons: HardpointTransitionButtonsView = idleView.buttons;
    expect(idleTone).toBe('idle');
    expect([
      idleButtons.selectCandidate.enabled,
      idleButtons.preview.enabled,
      idleButtons.confirm.enabled,
      idleButtons.rollback.enabled,
      idleButtons.cancel.enabled,
    ]).toEqual([false, false, false, false, false]);

    let state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
      type: 'OPEN_SLOT',
      snapshot: sampleSnapshot('vision'),
    });
    state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'vision-next-v2' });
    state = reduceHardpointTransition(state, { type: 'PREVIEW' });

    const partialView = selectHardpointTransitionView(state, 'switch vision');
    const pinBadge: HardpointPinBadgeView | null = partialView.pinBadge;
    const riskBadge: HardpointRiskBadgeView | null = partialView.riskBadge;
    const confirmBtn: HardpointButtonState = partialView.buttons.confirm;
    const optViews: readonly HardpointModelOptionView[] = partialView.options;
    expect(pinBadge).toEqual({ status: 'pinned', label: 'pinned', tone: 'ok' });
    expect(riskBadge).toEqual({ risk: 'standard', label: 'standard', tone: 'ok' });
    expect(partialView.confirmationPrompt).toBe('Type "switch vision to vision-next-v2" to confirm.');
    expect(partialView.confirmInputMatches).toBe(false);
    expect(confirmBtn.enabled).toBe(false);
    const digestOpt = optViews.find((o) => o.modelId === 'vision-bad-digest');
    const incompatOpt = optViews.find((o) => o.modelId === 'vision-incompatible');
    expect(digestOpt).toBeDefined();
    expect(incompatOpt).toBeDefined();
    if (digestOpt && incompatOpt) {
      expect([digestOpt.selectable, digestOpt.badge.label, incompatOpt.badge.label]).toEqual([
        false,
        'blocked: digest',
        'blocked: compat',
      ]);
    }

    const readyView = selectHardpointTransitionView(state, 'switch vision to vision-next-v2');
    expect(readyView.confirmInputMatches).toBe(true);
    expect(readyView.buttons.confirm.enabled).toBe(true);
  });

  test('projects locked transitioning view and committed one-click rollback affordance', () => {
    let state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
      type: 'OPEN_SLOT',
      snapshot: sampleSnapshot('vision'),
    });
    state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: 'vision-next-v2' });
    state = reduceHardpointTransition(state, { type: 'PREVIEW' });
    state = reduceHardpointTransition(state, { type: 'CONFIRM', confirmPhrase: 'switch vision to vision-next-v2' });

    const lockedView = selectHardpointTransitionView(state);
    expect(lockedView.isLocked).toBe(true);
    expect(lockedView.buttons.cancel.enabled).toBe(false);
    expect(lockedView.buttons.selectCandidate.enabled).toBe(false);

    state = reduceHardpointTransition(state, { type: 'APPLY_COMMITTED', appliedModelId: 'vision-next-v2', probeMs: 14 });
    const committedView = selectHardpointTransitionView(state);
    const rbBtn: HardpointRollbackButtonState = committedView.buttons.rollback;
    const badgeView: HardpointBadgeView = committedView.phaseBadge;
    const errShape: HardpointTransitionError | null = state.lastError;
    const errCode: HardpointTransitionErrorCode | null = committedView.errorCode;
    const phase: HardpointTransitionPhase = committedView.phase;
    const pinStatus: HardpointPinStatus = 'pinned';
    const risk: HardpointTransitionRisk = 'standard';
    expect([rbBtn.enabled, rbBtn.targetModelId, badgeView.tone, errShape, errCode, phase, pinStatus, risk]).toEqual([
      true,
      'vision-current-v1',
      'ok',
      null,
      null,
      'committed',
      'pinned',
      'standard',
    ]);
  });
});
