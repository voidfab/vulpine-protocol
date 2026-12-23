import { describe, expect, test } from 'bun:test'

import { avatarReceipt, type AvatarDeclaration } from '../src/presentation'

// See docs/contracts/avatar-action.v1.md: the Client Core's receipt
// for a received avatar action against its own declaration. The first rig
// vocabulary is vulpi clip rig (the web frontend).

const VULPI_CLIPS = ['idle', 'thinking', 'working', 'sleeping', 'waking', 'attention', 'notification', 'error', 'affection']

const vulpi: AvatarDeclaration = {
  actions: ['set_state', 'play_animation', 'clear'],
  vocabulary: { play_animation: VULPI_CLIPS },
}

describe('avatarReceipt', () => {
  test('a declared verb with a name in the vocabulary is applied', () => {
    expect(avatarReceipt({ type: 'play_animation', animation: 'attention', queue: 'interrupt' }, vulpi)).toEqual({
      outcome: 'applied',
      verb: 'play_animation',
      argument: 'attention',
    })
    expect(avatarReceipt({ type: 'set_state', state: 'thinking' }, vulpi)).toEqual({
      outcome: 'applied',
      verb: 'set_state',
      argument: 'thinking',
    })
    expect(avatarReceipt({ type: 'clear' }, vulpi)).toEqual({ outcome: 'applied', verb: 'clear', argument: null })
    // The older `name` key still reads.
    expect(avatarReceipt({ type: 'play_animation', name: 'idle' }, vulpi).outcome).toBe('applied')
  })

  test('a name outside the vocabulary, an undeclared verb or an unknown verb is unsupported', () => {
    expect(avatarReceipt({ type: 'play_animation', animation: 'speaking' }, vulpi)).toEqual({
      outcome: 'unsupported',
      verb: 'play_animation',
      argument: 'speaking',
    })
    expect(avatarReceipt({ type: 'set_expression', expression: 'happy' }, vulpi).outcome).toBe('unsupported')
    expect(avatarReceipt({ type: 'wiggle' }, vulpi)).toEqual({ outcome: 'unsupported', verb: 'unknown', argument: null })
  })

  test('an empty declaration supports nothing; no vocabulary checks by verb only', () => {
    expect(avatarReceipt({ type: 'clear' }, { actions: [] }).outcome).toBe('unsupported')
    expect(avatarReceipt({ type: 'set_expression', expression: 'smug' }, { actions: ['set_expression'] }).outcome).toBe('applied')
  })

  test('a malformed action never throws and is unsupported', () => {
    for (const bad of [null, 'clear', 42, [], { type: 'set_expression' }, { type: 'focus', target: 'x'.repeat(65) }]) {
      expect(avatarReceipt(bad, { actions: ['set_expression', 'focus'] }).outcome).toBe('unsupported')
    }
  })
})
