// the face round 2 in the Client Core's
// table: Stack-chan's hand animations as the face's `play_animation` list
// and the ten-mood to eight-emotion fold.
import { describe, expect, test } from 'bun:test'

import {
  avatarReceipt,
  FACE_AVATAR_ACTIONS,
  FACE_EMOTIONS,
  FACE_HAND_ANIMATIONS,
  FACE_MOOD_FEATURE,
  faceDeclaration,
  isFaceHandAnimation,
  MOOD_EMOTION_FOLD,
  moodEmotion,
  MOODS,
} from '../src/presentation'
import { AVATAR_VERBS } from '../src/presentation/avatarReceipt'
import { CLIENT_FEATURES } from '../src'

describe('the hand animations', () => {
  test("are Stack-chan's three, declared as the face's closed play_animation list", () => {
    expect([...FACE_HAND_ANIMATIONS]).toEqual(['clap', 'thinking', 'rock-paper-scissors'])
    expect(faceDeclaration()).toEqual({
      avatar_actions: ['set_expression', 'play_animation', 'set_state', 'focus', 'clear'],
      avatar_vocabulary: { set_expression: [...FACE_EMOTIONS], play_animation: [...FACE_HAND_ANIMATIONS] },
    })
    expect(isFaceHandAnimation('clap')).toBe(true)
    expect(isFaceHandAnimation('none')).toBe(false)
  })

  test("the face's verbs keep the contract's verb order", () => {
    expect([...FACE_AVATAR_ACTIONS]).toEqual(AVATAR_VERBS.filter((verb) => (/* SAFETY: test fixture narrows runtime value to asserted type */ FACE_AVATAR_ACTIONS as readonly string[]).includes(verb)))
    expect([...FACE_AVATAR_ACTIONS]).toEqual([...AVATAR_VERBS])
  })

  test("the Client Core's receipt reads the hand list as the gateway's router does", () => {
    const declared = { actions: faceDeclaration().avatar_actions, vocabulary: faceDeclaration().avatar_vocabulary }
    expect(avatarReceipt({ type: 'play_animation', animation: 'clap' }, declared).outcome).toBe('applied')
    expect(avatarReceipt({ type: 'play_animation', name: 'rock-paper-scissors' }, declared).outcome).toBe('applied')
    expect(avatarReceipt({ type: 'play_animation', animation: 'attention' }, declared).outcome).toBe('unsupported')
    expect(avatarReceipt({ type: 'play_animation', animation: 'none' }, declared).outcome).toBe('unsupported')
  })
})

describe('the mood fold', () => {
  test('folds every one of the ten moods onto one of the eight emotions', () => {
    expect(Object.keys(MOOD_EMOTION_FOLD).sort()).toEqual([...MOODS].sort())
    for (const emotion of Object.values(MOOD_EMOTION_FOLD)) expect(FACE_EMOTIONS).toContain(emotion)
    expect({ ...MOOD_EMOTION_FOLD }).toEqual({
      steady: 'neutral',
      earnest: 'neutral',
      wry: 'doubtful',
      sassy: 'doubtful',
      reflective: 'sad',
      hushed: 'sleepy',
      dreamy: 'sleepy',
      menace: 'angry',
      playful: 'happy',
      lively: 'happy',
    })
  })

  test('reads the gateway word loosely and refuses what it does not know', () => {
    expect(moodEmotion('wry')).toBe('doubtful')
    expect(moodEmotion(' Menace ')).toBe('angry')
    expect(moodEmotion('unknown')).toBeNull()
    expect(moodEmotion('')).toBeNull()
    expect(moodEmotion('constructor')).toBeNull()
    expect(moodEmotion(null)).toBeNull()
    expect(moodEmotion(3)).toBeNull()
  })

  test('the feature a face declares is one the Client Core already speaks', () => {
    expect(FACE_MOOD_FEATURE).toBe('mood')
    expect(CLIENT_FEATURES).toContain(FACE_MOOD_FEATURE)
  })
})
