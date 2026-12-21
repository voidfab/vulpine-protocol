/**
 * Laughter as a typed event. The gateway's `laughter {after_reply, since_reply_ms}` says the room
 * laughed shortly after one of fox's replies: it goes to a skin whose hello declared `laughter` (the Glyph, whose native
 * orb plays a delight beat). An event, never a mood: a flag and a number, no score, class, text or audio. What a skin
 * draws on it is its own.
 */

/** The hello feature a skin declares to be told (`laughter: true`). */
export const LAUGHTER_FEATURE = 'laughter';

/** The event the client emits. */
export type LaughterCueEvent = {
  type: 'laughter';
  /** The laugh came shortly after one of fox's replies finished playing. */
  after_reply: boolean;
  /** How long after the reply's end it was heard, ms. */
  since_reply_ms: number;
};

/** The longest `since_reply_ms` a gateway sends is 3,000; anything past a minute is not this event. */
const MAX_SINCE_MS = 60_000;

/** The wire event as the client emits it; null when it is not the closed shape. */
export function laughterCueEvent(event: unknown): LaughterCueEvent | null {
  if (!event || typeof event !== 'object' || Array.isArray(event)) return null;
  const own = (key: string): unknown => (Object.hasOwn(event, key) ? Reflect.get(event, key) : undefined);
  if (own('type') !== LAUGHTER_FEATURE) return null;
  const after_reply = own('after_reply');
  const since_reply_ms = own('since_reply_ms');
  if (typeof after_reply !== 'boolean') return null;
  if (
    typeof since_reply_ms !== 'number' ||
    !Number.isInteger(since_reply_ms) ||
    since_reply_ms < 0 ||
    since_reply_ms > MAX_SINCE_MS
  ) {
    return null;
  }
  return { type: 'laughter', after_reply, since_reply_ms };
}
