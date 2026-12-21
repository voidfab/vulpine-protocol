import { readFileSync } from 'node:fs';
import { describe, expect, test } from 'bun:test';

import {
  HARDPOINT_PIN_STATUSES,
  HARDPOINT_SLOTS,
  HARDPOINT_TRANSITION_RISKS,
  INITIAL_HARDPOINT_TRANSITION_STATE,
  hardpointPinStatusLabel,
  hardpointSlotLabel,
  hardpointSlotRequiresRestart,
  hardpointSlotTakesEffect,
  reduceHardpointTransition,
  selectHardpointTransitionView,
  type HardpointModelOption,
  type HardpointPinStatus,
  type HardpointSlotKind,
  type HardpointTransitionRisk,
} from '../src/index';

interface HardpointFixture {
  readonly schema: string;
  readonly enums: {
    readonly slots: readonly HardpointSlotKind[];
    readonly slot_labels: Readonly<Record<HardpointSlotKind, string>>;
    readonly restart_slots: readonly HardpointSlotKind[];
    readonly pin_statuses: readonly HardpointPinStatus[];
    readonly pin_labels: Readonly<Record<HardpointPinStatus, string>>;
    readonly risks: readonly HardpointTransitionRisk[];
    readonly takes_effect_next_session: string;
    readonly takes_effect_restart: string;
  };
  readonly preview_cases: readonly {
    readonly name: string;
    readonly mode: 'switch' | 'rollback_after_commit';
    readonly slot: HardpointSlotKind;
    readonly commit_target_model_id?: string;
    readonly target_model_id: string;
    readonly options: readonly HardpointModelOption[];
    readonly expected: {
      readonly slot: HardpointSlotKind;
      readonly current_model_id: string;
      readonly target_model_id: string;
      readonly target_provider: string;
      readonly target_runtime: string;
      readonly pin_status: HardpointPinStatus;
      readonly pinned_digest: string | null;
      readonly pin_check_passed: boolean;
      readonly risk: HardpointTransitionRisk;
      readonly risk_badge_label: string;
      readonly confirm_phrase: string;
      readonly rollback_target_model_id: string;
      readonly requires_restart: boolean;
      readonly takes_effect: string;
      readonly warnings: readonly string[];
      readonly diff_lines: readonly string[];
    };
  }[];
  readonly blocked_candidates: readonly {
    readonly name: string;
    readonly slot: HardpointSlotKind;
    readonly target_model_id: string;
    readonly expected_error: string;
    readonly options: readonly HardpointModelOption[];
  }[];
}

const fixturePath = new URL('./fixtures/parity/hardpoint_transition.v1.json', import.meta.url);
const fixture: HardpointFixture = JSON.parse(readFileSync(fixturePath, 'utf8'));

describe('hardpoint_transition parity fixture (Rust admin-core <-> TS client)', () => {
  test('enums, labels, restart flags, and takes-effect notes stay in lockstep', () => {
    expect(fixture.schema).toBe('vulpine.parity.hardpoint-transition.v1');
    expect([...HARDPOINT_SLOTS]).toEqual([...fixture.enums.slots]);
    expect([...HARDPOINT_PIN_STATUSES]).toEqual([...fixture.enums.pin_statuses]);
    expect([...HARDPOINT_TRANSITION_RISKS]).toEqual([...fixture.enums.risks]);

    for (const slot of HARDPOINT_SLOTS) {
      expect(hardpointSlotLabel(slot)).toBe(fixture.enums.slot_labels[slot]);
      const expectRestart = fixture.enums.restart_slots.includes(slot);
      expect(hardpointSlotRequiresRestart(slot)).toBe(expectRestart);
      expect(hardpointSlotTakesEffect(slot)).toBe(
        expectRestart ? fixture.enums.takes_effect_restart : fixture.enums.takes_effect_next_session,
      );
    }
    for (const status of HARDPOINT_PIN_STATUSES) {
      expect(hardpointPinStatusLabel(status)).toBe(fixture.enums.pin_labels[status]);
    }
  });

  test('preview confirm phrases, risk badges, warnings, and diff lines match every golden case', () => {
    for (const c of fixture.preview_cases) {
      const attached = c.options.find((o) => o.is_attached)?.model_id ?? null;
      let state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
        type: 'OPEN_SLOT',
        snapshot: {
          slot: c.slot,
          attached_model_id: attached,
          prior_working_model_id: attached,
          options: c.options,
        },
      });

      if (c.mode === 'rollback_after_commit') {
        const commitTarget = c.commit_target_model_id!;
        state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: commitTarget });
        state = reduceHardpointTransition(state, { type: 'PREVIEW' });
        state = reduceHardpointTransition(state, { type: 'CONFIRM', confirmPhrase: state.preview!.confirm_phrase });
        state = reduceHardpointTransition(state, {
          type: 'APPLY_COMMITTED',
          appliedModelId: commitTarget,
          probeMs: 15,
          note: null,
        });
        state = reduceHardpointTransition(state, { type: 'REQUEST_ROLLBACK' });
      } else {
        state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: c.target_model_id });
        state = reduceHardpointTransition(state, { type: 'PREVIEW' });
      }

      const preview = state.preview!;
      const view = selectHardpointTransitionView(state, preview.confirm_phrase);

      expect(preview.slot, c.name).toBe(c.expected.slot);
      expect(preview.current_model_id, c.name).toBe(c.expected.current_model_id);
      expect(preview.target_model_id, c.name).toBe(c.expected.target_model_id);
      expect(preview.target_provider, c.name).toBe(c.expected.target_provider);
      expect(preview.target_runtime, c.name).toBe(c.expected.target_runtime);
      expect(preview.pin_status, c.name).toBe(c.expected.pin_status);
      expect(preview.pinned_digest, c.name).toBe(c.expected.pinned_digest);
      expect(preview.pin_check_passed, c.name).toBe(c.expected.pin_check_passed);
      expect(preview.risk, c.name).toBe(c.expected.risk);
      expect(view.riskBadge?.label, c.name).toBe(c.expected.risk_badge_label);
      expect(preview.confirm_phrase, c.name).toBe(c.expected.confirm_phrase);
      expect(view.confirmPhrase, c.name).toBe(c.expected.confirm_phrase);
      expect(preview.rollback_target_model_id, c.name).toBe(c.expected.rollback_target_model_id);
      expect(preview.requires_restart, c.name).toBe(c.expected.requires_restart);
      expect(preview.takes_effect, c.name).toBe(c.expected.takes_effect);
      expect([...preview.warnings], c.name).toEqual([...c.expected.warnings]);
      expect([...preview.diff_lines], c.name).toEqual([...c.expected.diff_lines]);
      expect([...view.diffLines], c.name).toEqual([...c.expected.diff_lines]);
    }
  });

  test('blocked candidates report identical error codes', () => {
    for (const blocked of fixture.blocked_candidates) {
      const attached = blocked.options.find((o) => o.is_attached)?.model_id ?? null;
      let state = reduceHardpointTransition(INITIAL_HARDPOINT_TRANSITION_STATE, {
        type: 'OPEN_SLOT',
        snapshot: {
          slot: blocked.slot,
          attached_model_id: attached,
          prior_working_model_id: attached,
          options: blocked.options,
        },
      });
      state = reduceHardpointTransition(state, { type: 'SELECT_CANDIDATE', modelId: blocked.target_model_id });
      expect(state.lastError?.code, blocked.name).toBe(blocked.expected_error);
    }
  });
});
