import { describe, expect, test } from 'bun:test'

import {
  avatarReceipt,
  defaultFaceState,
  FACE_AVATAR_ACTIONS,
  FACE_EMOTIONS,
  FACE_IDLE_MOTIONS,
  faceDeclaration,
  faceEmotionIndex,
  foldEmotion,
  isFaceEmotion,
  STACKCHAN_DEMO_FOLD,
} from '../src/presentation'

// the face state table, its fold for limited art and the
// declaration a face sends at bind (docs/contracts/avatar-action.v1.md).

describe('the face state table', () => {
  test('the eight emotions keep the wire order', () => {
    expect([...FACE_EMOTIONS]).toEqual(['neutral', 'angry', 'sad', 'happy', 'sleepy', 'doubtful', 'cold', 'hot'])
    expect(faceEmotionIndex('neutral')).toBe(0)
    expect(faceEmotionIndex('happy')).toBe(3)
    expect(faceEmotionIndex('hot')).toBe(7)
    expect(isFaceEmotion('doubtful')).toBe(true)
    expect(isFaceEmotion('smug')).toBe(false)
    expect(isFaceEmotion(3)).toBe(false)
  })

  test('the default face looks at the user with open eyes and a closed mouth', () => {
    const face = defaultFaceState()
    expect(face).toEqual({
      mouth: { open: 0 },
      eyes: { left: { open: 1, gazeX: 0, gazeY: 0 }, right: { open: 1, gazeX: 0, gazeY: 0 } },
      breath: 1,
      emotion: 'neutral',
      theme: { primary: { r: 255, g: 255, b: 255 }, secondary: { r: 0, g: 0, b: 0 } },
    })
    // A fresh table each call: one face never writes another's.
    face.eyes.left.open = 0
    expect(defaultFaceState().eyes.left.open).toBe(1)
  })

  test('the idle motions are parameters', () => {
    expect(FACE_IDLE_MOTIONS.blink).toEqual({ openMinMs: 400, openMaxMs: 5000, closeMinMs: 200, closeMaxMs: 400 })
    expect(FACE_IDLE_MOTIONS.breathMs).toBe(6000)
    expect(FACE_IDLE_MOTIONS.saccade.gain).toBe(0.2)
    expect(FACE_IDLE_MOTIONS.tickMs).toBe(33)
  })
})

describe('the 8-to-4 fold', () => {
  test('every emotion lands on one of the four drawings', () => {
    const drawn = Object.fromEntries(FACE_EMOTIONS.map((emotion) => [emotion, foldEmotion(STACKCHAN_DEMO_FOLD, emotion)]))
    expect(drawn).toEqual({
      neutral: 'normal',
      angry: 'angry',
      sad: 'sad',
      happy: 'happy',
      sleepy: 'sad',
      doubtful: 'normal',
      cold: 'sad',
      hot: 'happy',
    })
    for (const name of Object.values(drawn)) expect(STACKCHAN_DEMO_FOLD.expressions).toContain(name)
  })

  test('a map entry naming a drawing the pack lacks falls to the default', () => {
    const fold = { ...STACKCHAN_DEMO_FOLD, emotionMap: { happy: 'grin' } }
    expect(foldEmotion(fold, 'happy')).toBe('normal')
  })
})

describe('the face declaration', () => {
  test('declares the face verbs and the eight emotions as a closed list', () => {
    // play_animation and the hand animations joined the face.
    expect(faceDeclaration()).toEqual({
      avatar_actions: ['set_expression', 'play_animation', 'set_state', 'focus', 'clear'],
      avatar_vocabulary: { set_expression: [...FACE_EMOTIONS], play_animation: ['clap', 'thinking', 'rock-paper-scissors'] },
    })
    expect([...FACE_AVATAR_ACTIONS]).toEqual(faceDeclaration().avatar_actions)
  })

  test("the Client Core's receipt reads the declaration as the gateway's router does", () => {
    const declared = { actions: faceDeclaration().avatar_actions, vocabulary: faceDeclaration().avatar_vocabulary }
    expect(avatarReceipt({ type: 'set_expression', expression: 'sleepy' }, declared).outcome).toBe('applied')
    expect(avatarReceipt({ type: 'set_expression', expression: 'smile' }, declared).outcome).toBe('unsupported')
    expect(avatarReceipt({ type: 'play_animation', animation: 'attention' }, declared).outcome).toBe('unsupported')
    expect(avatarReceipt({ type: 'focus', target: 'away' }, declared).outcome).toBe('applied')
  })
})
