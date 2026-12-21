/**
 * Mood colour shared by every Frontend Skin. The gateway's mood chip names a
 * palette key; the operator can pin one, and the pin wins.
 */
export const MOODS = ['steady', 'wry', 'sassy', 'earnest', 'reflective', 'hushed', 'menace', 'playful', 'lively', 'dreamy'] as const
export type Mood = (typeof MOODS)[number]

/**
 * The moods the voice is served in (the gateway's mood bank;
 * the gateway `Mood`, in its order). The gateway's `mood` event names one of them for
 * a reply, often with a strength (`cheerful:soft`); `neutral` is the voice's own, so the look keeps its colors.
 */
export const SERVED_MOODS = ['neutral', 'cheerful', 'calm', 'excited', 'empathetic', 'apologetic', 'serious', 'whisper', 'sarcastic', 'friendly', 'curious', 'reflective', 'urgent'] as const
export type ServedMood = (typeof SERVED_MOODS)[number]

export type MoodRgb = readonly [number, number, number]

export type MoodPalette = {
  ink: MoodRgb
  ember: MoodRgb
  field: MoodRgb
}

const MOOD_PALETTES: Record<string, MoodPalette> = {
  steady: { ink: [232, 196, 140], ember: [180, 120, 48], field: [18, 10, 6] },
  wry: { ink: [186, 214, 110], ember: [92, 120, 36], field: [12, 16, 8] },
  sassy: { ink: [255, 132, 78], ember: [176, 48, 28], field: [22, 8, 6] },
  earnest: { ink: [255, 228, 176], ember: [210, 150, 64], field: [20, 12, 6] },
  reflective: { ink: [168, 188, 214], ember: [72, 96, 140], field: [8, 12, 20] },
  hushed: { ink: [156, 102, 78], ember: [88, 40, 28], field: [10, 6, 6] },
  menace: { ink: [210, 46, 36], ember: [120, 8, 8], field: [14, 4, 4] },
  playful: { ink: [255, 204, 72], ember: [220, 120, 24], field: [18, 12, 4] },
  lively: { ink: [206, 255, 96], ember: [120, 176, 32], field: [10, 16, 6] },
  dreamy: { ink: [198, 164, 255], ember: [96, 64, 160], field: [12, 8, 22] },
  // the served moods (`reflective` is above; `neutral` is steady, `sarcastic` speaks in wry's color).
  cheerful: { ink: [255, 222, 84], ember: [222, 142, 30], field: [20, 14, 4] },
  friendly: { ink: [255, 178, 128], ember: [196, 98, 54], field: [20, 10, 7] },
  excited: { ink: [255, 124, 96], ember: [200, 54, 40], field: [22, 8, 6] },
  calm: { ink: [132, 208, 196], ember: [48, 120, 116], field: [6, 14, 14] },
  curious: { ink: [124, 198, 255], ember: [40, 104, 176], field: [6, 12, 20] },
  empathetic: { ink: [244, 168, 190], ember: [164, 72, 104], field: [18, 8, 12] },
  apologetic: { ink: [188, 178, 220], ember: [98, 86, 144], field: [11, 9, 18] },
  serious: { ink: [150, 170, 192], ember: [60, 78, 104], field: [8, 10, 14] },
  whisper: { ink: [152, 140, 172], ember: [72, 62, 94], field: [9, 7, 12] },
  urgent: { ink: [255, 96, 60], ember: [176, 28, 16], field: [22, 6, 4] },
}

/** A served mood that speaks in another mood's color. */
const MOOD_ALIASES: Record<string, string> = { neutral: 'steady', sarcastic: 'wry' }

/** A mood word as the tables key it: trimmed, lowercased, its strength (`cheerful:soft`) dropped. */
export function moodKey(mood: string | null | undefined): string {
  const key = mood?.trim().toLowerCase() ?? ''
  const colon = key.indexOf(':')
  return colon < 0 ? key : key.slice(0, colon).trim()
}

/** Whether a mood keeps the look's own colors: none, `steady`, or the served `neutral` (at any strength). */
export function isSteadyMood(mood: string | null | undefined): boolean {
  const key = moodKey(mood)
  return key === '' || key === 'steady' || key === 'neutral'
}

export function isMood(value: string): value is Mood {
  return (/* SAFETY: runtime contract guarantees narrowed type at this boundary */ MOODS as readonly string[]).includes(value)
}

/** The mood a face shows: the operator's pin wins over the gateway's mood. */
export function effectiveMood(pinned: string, gateway: string): string {
  return isMood(pinned) ? pinned : gateway
}

/**
 * A named mood's palette; an empty mood is steady, an unknown one hashes to a stable warm hue.: a served mood
 * is read without its strength, and `neutral` is steady.
 */
export function basePaletteForMood(mood: string | null | undefined): MoodPalette {
  const named = moodKey(mood)
  const key = Object.hasOwn(MOOD_ALIASES, named) ? MOOD_ALIASES[named]! : named
  if (key && Object.hasOwn(MOOD_PALETTES, key)) return MOOD_PALETTES[key]!
  if (!key) return MOOD_PALETTES.steady!
  const hue = hashHue(key)
  return {
    ink: [clampByte(190 + hue), clampByte(140 + (hue % 40)), clampByte(80 + ((hue * 3) % 90))],
    ember: [clampByte(120 + (hue % 50)), clampByte(70 + ((hue * 2) % 40)), clampByte(30 + (hue % 30))],
    field: [12, 8, 10],
  }
}

export const rgbCss = (rgb: readonly number[], alpha = 1) => {
  const safeAlpha = Number.isFinite(alpha) ? Math.min(1, Math.max(0, alpha)) : 1
  return `rgb(${clampByte(rgb[0] ?? 0)} ${clampByte(rgb[1] ?? 0)} ${clampByte(rgb[2] ?? 0)} / ${safeAlpha})`
}

function hashHue(mood: string): number {
  let hash = 0
  for (let index = 0; index < mood.length; index += 1) {
    hash = (hash * 33 + mood.charCodeAt(index)) >>> 0
  }
  return hash % 56
}

function clampByte(value: number): number {
  if (!Number.isFinite(value) || value < 0) return 0
  if (value > 255) return 255
  return Math.round(value)
}
