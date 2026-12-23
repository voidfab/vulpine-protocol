/**
 * Each media route's acquisition generation and lifecycle state (the Glyph's microphone:
 * probing, permission denied, the chosen device gone, active, replacing, degraded, a teardown not yet proven,
 * settled), carried to the gateway as the `media_route_report` client control so the Admin's Live sessions row reads
 * "microphone active · generation 3". Behind the hello feature `media_route_report`: the skin declares it
 * (`mediaRouteReport: true` on the client) and sends the frame only to a gateway whose hello offered it. The Client
 * Core stays the only capture and playback owner; the report never names a device id or label, only whether the
 * generation asked for the system default or a chosen device.
 */
import type { ClientControl } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '#textBoundary';

/** The hello feature both sides name. */
export const MEDIA_ROUTE_REPORT_FEATURE = 'media_route_report';

/** The frame's closed route words (protocol `AdminMediaRouteKind`). */
export const MEDIA_ROUTES = ['microphone', 'speaker'] as const;
/** The frame's closed lifecycle words (protocol `AdminMediaRouteState`). */
export const MEDIA_ROUTE_STATES = [
  'probing', 'denied', 'unavailable', 'stale', 'replacing', 'active', 'degraded', 'stopping', 'settled',
] as const;
/** The frame's closed selection words (protocol `AdminMediaRouteSelection`). */
export const MEDIA_ROUTE_SELECTIONS = ['default', 'chosen'] as const;

export type MediaRoute = (typeof MEDIA_ROUTES)[number];
export type MediaRouteState = (typeof MEDIA_ROUTE_STATES)[number];
export type MediaRouteSelection = (typeof MEDIA_ROUTE_SELECTIONS)[number];

/** One route's generation and state as the skin says it. */
export type MediaRouteHealth = {
  route: MediaRoute;
  /** The skin's acquisition count for the route: 1 for its first, one more for each acquisition, replacement or
   * reacquire. */
  generation: number;
  state: MediaRouteState;
  selection: MediaRouteSelection;
};

/** The gateway's bound on a generation (the wire's u32). */
export const MEDIA_ROUTE_MAX_GENERATION = 0xffff_ffff;

const known = <T extends string>(words: readonly T[], value: unknown): value is T =>
  typeof value === 'string' && words.some((word) => word === value);

/** The `media_route_report` control for `health`, or null when it is outside the gateway's bounds (a word it does not
 * know, a generation below 1 or past the wire's u32). */
export function mediaRouteReportControl(health: MediaRouteHealth | null | undefined): ClientControl | null {
  if (!isPlainObject(health)) return null;
  const route = ownProp(health, 'route');
  const generation = ownProp(health, 'generation');
  const state = ownProp(health, 'state');
  const selection = ownProp(health, 'selection');
  if (!known(MEDIA_ROUTES, route) || !known(MEDIA_ROUTE_STATES, state) || !known(MEDIA_ROUTE_SELECTIONS, selection)) {
    return null;
  }
  if (typeof generation !== 'number' || !Number.isInteger(generation) || generation < 1 || generation > MEDIA_ROUTE_MAX_GENERATION) {
    return null;
  }
  return { type: 'media_route_report', route, generation, state, selection };
}
