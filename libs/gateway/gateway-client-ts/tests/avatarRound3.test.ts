import { describe, expect, test } from 'bun:test';
import {
  avatarReceipt,
  avatarReceiptControl,
  rigReportControl,
  rigReportForGateway,
  RIG_DECODE_UNDER_PASS_FEATURE,
  sameAvatarVocabulary,
} from '../src/presentation';

// (the avatar round 3): the pure pieces of the per-action
// avatar receipt (NOT DONE), the re-declared vocabulary
// and the `img_under_pass` decode word (630).

const declared = { actions: ['play_animation', 'clear'], vocabulary: { play_animation: ['idle', 'error'] } };

describe('avatarReceiptControl', () => {
  test('an applied action is drawn; an unsupported one refused with its closed reason', () => {
    const drawn = avatarReceipt({ type: 'play_animation', animation: 'error' }, declared);
    expect(avatarReceiptControl('avatar-1', drawn, declared)).toEqual({
      type: 'avatar_receipt', action_id: 'avatar-1', verb: 'play_animation', outcome: 'drawn',
    });
    const outside = avatarReceipt({ type: 'play_animation', animation: 'moonwalk' }, declared);
    expect(avatarReceiptControl('avatar-2', outside, declared)).toEqual({
      type: 'avatar_receipt', action_id: 'avatar-2', verb: 'play_animation', outcome: 'refused', reason: 'unknown_argument',
    });
    const undeclared = avatarReceipt({ type: 'set_state', state: 'idle' }, declared);
    expect(avatarReceiptControl('avatar-3', undeclared, declared)).toMatchObject({ verb: 'set_state', outcome: 'refused', reason: 'undeclared' });
    const unknown = avatarReceipt({ type: 'wiggle' }, declared);
    expect(avatarReceiptControl('avatar-4', unknown, declared)).toMatchObject({ verb: 'unknown', reason: 'undeclared' });
  });

  test('no usable action id (an older gateway) is no receipt', () => {
    const drawn = avatarReceipt({ type: 'clear' }, declared);
    expect(avatarReceiptControl(undefined, drawn, declared)).toBeNull();
    expect(avatarReceiptControl('', drawn, declared)).toBeNull();
    expect(avatarReceiptControl('x'.repeat(65), drawn, declared)).toBeNull();
    expect(avatarReceiptControl(7, drawn, declared)).toBeNull();
  });
});

describe('sameAvatarVocabulary', () => {
  test('the same names in the same order, and the same opt-out', () => {
    const a = { play_animation: ['idle', 'error'], presence_draws_tools: true };
    expect(sameAvatarVocabulary(a, { play_animation: ['idle', 'error'], presence_draws_tools: true })).toBe(true);
    expect(sameAvatarVocabulary(a, { play_animation: ['error', 'idle'], presence_draws_tools: true })).toBe(false);
    expect(sameAvatarVocabulary(a, { play_animation: ['idle', 'error'] })).toBe(false);
    expect(sameAvatarVocabulary(null, undefined)).toBe(true);
  });
});

describe('rigReportForGateway', () => {
  const underPass = rigReportControl({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img_under_pass' });

  test('a gateway that offers the word gets it; an older one reads img', () => {
    expect(rigReportForGateway(underPass, new Set(['rig_report', RIG_DECODE_UNDER_PASS_FEATURE]))).toEqual(underPass);
    expect(rigReportForGateway(underPass, new Set(['rig_report']))).toEqual({
      type: 'rig_report', kind: 'clip', manifest_id: 'vulpi v4', state: 'idle', decode: 'img',
    });
    const snapshots = rigReportControl({ kind: 'clip', decode: 'snapshots' });
    expect(rigReportForGateway(snapshots, new Set())).toEqual(snapshots);
    expect(rigReportForGateway(null, new Set())).toBeNull();
  });
});
