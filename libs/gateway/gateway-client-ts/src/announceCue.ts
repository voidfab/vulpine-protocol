/**
 * The announce cue. The gateway's textless `announce_cue {id, source, critical, here}` says an
 * announcement was released for the operator: it goes to a skin whose hello declared `announce_cue` (the Glyph, whose
 * native orb raises a hand), and never for a line held back for quiet hours. What a skin draws on it is its own.
 */

/** The hello feature a skin declares to be cued (`announceCue: true`). */
export const ANNOUNCE_CUE_FEATURE = 'announce_cue';

/** The event the client emits: ids and closed words, never text. */
export type AnnounceCueEvent = {
  type: 'announce_cue';
  id: string;
  /** The announcement governor's source word (`herdr_lifecycle`, `camera_event`, `alarm`, ..., `other`). */
  source: string;
  /** The line breaks quiet hours. */
  critical: boolean;
  /** This client's own voice speaks it (false: a room speaker does). */
  here: boolean;
};

/** An announcement id's shape: 1 to 64 visible characters. */
const CUE_ID = /^[\x21-\x7e]{1,64}$/;
/** A source word: lowercase letters and `_`, at most 32. */
const CUE_SOURCE = /^[a-z][a-z_]{0,31}$/;

/** The wire event as the client emits it; null when it is not the closed shape. */
export function announceCueEvent(event: unknown): AnnounceCueEvent | null {
  if (!event || typeof event !== 'object' || Array.isArray(event)) return null;
  const own = (key: string): unknown => (Object.hasOwn(event, key) ? Reflect.get(event, key) : undefined);
  if (own('type') !== ANNOUNCE_CUE_FEATURE) return null;
  const id = own('id');
  const source = own('source');
  const critical = own('critical');
  const here = own('here');
  if (typeof id !== 'string' || !CUE_ID.test(id)) return null;
  if (typeof source !== 'string' || !CUE_SOURCE.test(source)) return null;
  if (typeof critical !== 'boolean' || typeof here !== 'boolean') return null;
  return { type: 'announce_cue', id, source, critical, here };
}
