/**
 * A face's state as one table, from the
 * Stack-chan firmware (Apache-2.0,
 * `firmware/host/modules/ui/state/face-state.ts:1-68`). Every face a rig
 * draws (shapes, an image pack, a dog or a fox) renders from this ONE
 * struct; the avatar-action verbs write it through the Face, Motion and
 * Lighting capabilities below (docs/contracts/avatar-action.v1.md, "A face
 * on a satellite").
 *
 * The state table, its defaults and the emotion order are adapted from
 * https://github.com/stack-chan/stack-chan
 * (Copyright 2021 Shinya Ishikawa, Apache-2.0) and changed: the types, the
 * clamping, and the mood and capability parts are Vulpine's.
 *
 * No runtime imports: the ESPHome satellite bridge loads this file under
 * node's type stripping as well as through the package (a type import is
 * erased there).
 */
import type { Mood } from './mood'

/** The eight emotions in their stable wire order (the index is Stack-chan's `Emotion` number). */
export const FACE_EMOTIONS = ['neutral', 'angry', 'sad', 'happy', 'sleepy', 'doubtful', 'cold', 'hot'] as const
export type FaceEmotion = (typeof FACE_EMOTIONS)[number]

export function isFaceEmotion(value: unknown): value is FaceEmotion {
  return typeof value === 'string' && (/* SAFETY: runtime contract guarantees narrowed type at this boundary */ FACE_EMOTIONS as readonly string[]).includes(value)
}

/** The emotion's wire number (0..=7). */
export function faceEmotionIndex(emotion: FaceEmotion): number {
  return FACE_EMOTIONS.indexOf(emotion)
}

export type FaceRgb = { r: number; g: number; b: number }
export type FaceEye = { open: number; gazeX: number; gazeY: number }
export type FaceEyeKey = 'left' | 'right'
export type FaceThemeKey = 'primary' | 'secondary'

/**
 * The face state table. `open` values are 0..=1; gaze is -1..=1 on each
 * axis with 0,0 looking at the user (+x the rig's right, +y up); `breath`
 * is the breathing phase 0..=1.
 */
export type FaceState = {
  mouth: { open: number }
  eyes: { left: FaceEye; right: FaceEye }
  breath: number
  emotion: FaceEmotion
  theme: { primary: FaceRgb; secondary: FaceRgb }
}

export function defaultFaceState(): FaceState {
  return {
    mouth: { open: 0 },
    eyes: { left: { open: 1, gazeX: 0, gazeY: 0 }, right: { open: 1, gazeX: 0, gazeY: 0 } },
    breath: 1,
    emotion: 'neutral',
    theme: { primary: { r: 255, g: 255, b: 255 }, secondary: { r: 0, g: 0, b: 0 } },
  }
}

/**
 * The idle motions a face runs on its own, as parameters (Stack-chan's
 * `behaviors/face.ts:67-71`): blink open 400-5000 ms then closed
 * 200-400 ms, a 6 s breath, a saccade every 300-2000 ms at gain 0.2, all
 * ticking at 33 ms. A face holds a desired and a current state; the
 * motions write the current one. Nothing on the wire carries these.
 */
export const FACE_IDLE_MOTIONS = Object.freeze({
  blink: { openMinMs: 400, openMaxMs: 5000, closeMinMs: 200, closeMaxMs: 400 },
  breathMs: 6000,
  saccade: { updateMinMs: 300, updateMaxMs: 2000, gain: 0.2 },
  tickMs: 33,
})

/** Stack-chan's `FaceCapability` (capabilities.ts:99-104). */
export interface FaceCapability {
  setColor(key: FaceThemeKey, r: number, g: number, b: number): void
  setEmotion(emotion: FaceEmotion): void
  setEyeOpen(key: FaceEyeKey, value: number): void
  setMouthOpen(value: number): void
}

/**
 * Stack-chan's `MotionCapability` (capabilities.ts:106-112), the gaze half:
 * `lookAt` takes the rig-frame point the contract's `focus` names. Poses
 * and torque (a servo body) are not part of this.
 */
export interface MotionCapability {
  lookAt(x: number, y: number): void
  lookAway(): void
}

/** Stack-chan's `LightingCapability` (capabilities.ts:166-172), one named light at a time. */
export interface LightingCapability {
  lightOn(name: string, r: number, g: number, b: number): void
  lightOff(name: string): void
  lightBlink(name: string, r: number, g: number, b: number, durationMs: number): void
}

/**
 * Stack-chan's hand
 * animations (`RobotUI.setHandAnimation`, capabilities.ts:58, hands.ts:21),
 * declared as the face's `play_animation` list under the firmware's own
 * names. `none` is the hands at rest: a release, never a declared name.
 */
export const FACE_HAND_ANIMATIONS = ['clap', 'thinking', 'rock-paper-scissors'] as const
export type FaceHandAnimation = (typeof FACE_HAND_ANIMATIONS)[number]
export type FaceHands = FaceHandAnimation | 'none'

export function isFaceHandAnimation(value: unknown): value is FaceHandAnimation {
  return typeof value === 'string' && (/* SAFETY: runtime contract guarantees narrowed type at this boundary */ FACE_HAND_ANIMATIONS as readonly string[]).includes(value)
}

/** How long one hand animation plays before the next queued one (a rig preset; nothing on the wire carries it). */
export const FACE_HAND_ANIMATION_MS = 3_000

/** Stack-chan's hand half of `RobotUI` (one animation at a time). */
export interface HandCapability {
  setHandAnimation(animation: FaceHands): void
}

/**
 * The ten vulpine moods (`MOODS` in ./mood.ts)
 * folded onto the eight emotions, so a face that declares the `mood`
 * feature shows the gateway's mood between avatar actions (the contract's
 * precedence: presence < mood < a brain action). In the
 * table `sad` names reflective, `cold` and `hot`
 * are left to the producers. A mood outside the ten folds to nothing (the
 * face keeps its phase look).
 */
export const MOOD_EMOTION_FOLD: Readonly<Record<Mood, FaceEmotion>> = Object.freeze({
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

/** The emotion a mood folds onto, or null for an empty, `unknown` or unnamed mood. */
export function moodEmotion(mood: unknown): FaceEmotion | null {
  if (typeof mood !== 'string') return null
  const key = mood.trim().toLowerCase()
  return Object.prototype.hasOwnProperty.call(MOOD_EMOTION_FOLD, key) ? MOOD_EMOTION_FOLD[/* SAFETY: runtime contract guarantees narrowed type at this boundary */ key as Mood] : null
}

/** The client feature a face declares so the gateway sends it the reply's mood. */
export const FACE_MOOD_FEATURE = 'mood'

/**
 * A fold for limited art: a pack that draws fewer looks than the eight
 * emotions maps each emotion onto one it has, and an unmapped emotion onto
 * its default (Stack-chan's `image-avatar-pack.ts:150-166`). The producer
 * never learns of it: the rig still declares all eight names.
 */
export type EmotionFold = {
  id: string
  defaultExpression: string
  expressions: readonly string[]
  emotionMap: Readonly<Partial<Record<FaceEmotion, string>>>
}

/** The demo sprite pack's 8-to-4 fold: four drawings, `doubtful` falls to the default. */
export const STACKCHAN_DEMO_FOLD: EmotionFold = Object.freeze({
  id: 'stackchan-demo',
  defaultExpression: 'normal',
  expressions: Object.freeze(['normal', 'happy', 'sad', 'angry']),
  emotionMap: Object.freeze({
    neutral: 'normal',
    happy: 'happy',
    sad: 'sad',
    angry: 'angry',
    sleepy: 'sad',
    hot: 'happy',
    cold: 'sad',
  }),
})

/** The drawing a fold shows for an emotion. */
export function foldEmotion(fold: EmotionFold, emotion: FaceEmotion): string {
  const drawn = fold.emotionMap[emotion]
  return drawn !== undefined && fold.expressions.includes(drawn) ? drawn : fold.defaultExpression
}

/**
 * The verbs a face renders, in the contract's verb order: the expression,
 * the hands, the phase, the gaze and a release.
 */
export const FACE_AVATAR_ACTIONS = Object.freeze(['set_expression', 'play_animation', 'set_state', 'focus', 'clear'] as const)

/**
 * What a face declares in its `hello` (avatar-action.v1, "The vocabulary a
 * rig publishes at bind"): its verbs, the eight emotions as its closed
 * `set_expression` list in the wire order, and the hand
 * animations as its closed `play_animation` list.
 */
export function faceDeclaration(): {
  avatar_actions: string[]
  avatar_vocabulary: { set_expression: string[]; play_animation: string[] }
} {
  return {
    avatar_actions: [...FACE_AVATAR_ACTIONS],
    avatar_vocabulary: { set_expression: [...FACE_EMOTIONS], play_animation: [...FACE_HAND_ANIMATIONS] },
  }
}

/** A face rig's report (the `rig_report` fields): what it was asked for and what it painted. */
export type FaceRigReport = {
  kind: 'face'
  manifestId: string
  state: FaceEmotion
  decode: 'table' | 'text'
  drawnAs?: string
  /** The mood layer the face holds (the gateway's mood and the emotion it folds onto). */
  mood?: { name: string; foldsTo: FaceEmotion }
}

/** A face's mood layer as FaceRig.setMood keeps it. */
export type FaceMoodLayer = { mood: string; emotion: FaceEmotion }

/**
 * The `rig_report` a face sends for the emotion it holds,
 * so the Admin's rig line reads "rig: stackchan-demo · face · sleepy drawn
 * as sad": the fold's id as the manifest, the emotion as the state, and the
 * drawing only when the fold shows another (`decode` `table` for sprites or
 * shapes, `text` for the fixture's text face). Sent only to a gateway that
 * offers `rig_face` (rigReport.ts).: with a mood layer the
 * report carries it too, so the Admin's avatar card reads "mood: wry →
 * doubtful"; a face with no fold (it draws all eight) names its manifest
 * `table`, as its text screen does.
 */
export function faceRigReport(fold: EmotionFold | null, emotion: FaceEmotion, decode: 'table' | 'text' = 'table', mood: FaceMoodLayer | null = null): FaceRigReport {
  const drawn = fold ? foldEmotion(fold, emotion) : emotion
  const report: FaceRigReport = { kind: 'face', manifestId: fold ? fold.id : 'table', state: emotion, decode }
  const withMood = mood ? { ...report, mood: { name: mood.mood, foldsTo: mood.emotion } } : report
  return drawn === emotion ? withMood : { ...withMood, drawnAs: drawn }
}
