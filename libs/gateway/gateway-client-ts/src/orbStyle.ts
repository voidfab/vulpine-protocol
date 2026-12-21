/**
 * The orb style the operator asked for by voice ("change the orb to phosphor"). The gateway's
 * `orb_style` verb sends the orb-styles registry id to a skin whose hello declared `orb_style` (the Glyph, whose
 * native orb wears it); the skin applies it as its own preference.
 */

/** The hello feature a skin whose orb wears orb styles declares (`orbStyle: true`). */
export const ORB_STYLE_FEATURE = 'orb_style';

/**
 * The hello feature a skin declares beside `orb_style` while its Labs switch is on (`orbStyleLabs: true`,
 * or `setOrbStyleLabs(true)` before the next hello): the gateway's verb then sends the Labs-only styles (Plasma, the thinking orbs)
 * too; without it the operator hears that the style is a Labs one.
 */
export const ORB_STYLE_LABS_FEATURE = 'orb_style_labs';

/** The event the client emits: the registry id (`classic`, `phosphor`, ...). */
export type OrbStyleEvent = { type: 'orb_style'; style: string };

/** A registry id's shape: lowercase letters, digits and `-`, at most 32. */
const STYLE_ID = /^[a-z0-9][a-z0-9-]{0,31}$/;

/** The wire event as the client emits it; null when its style is not an id's shape. */
export function orbStyleEvent(event: unknown): OrbStyleEvent | null {
  if (!event || typeof event !== 'object' || Array.isArray(event) || !Object.hasOwn(event, 'style')) return null;
  const style: unknown = Reflect.get(event, 'style');
  return typeof style === 'string' && STYLE_ID.test(style) ? { type: 'orb_style', style } : null;
}
