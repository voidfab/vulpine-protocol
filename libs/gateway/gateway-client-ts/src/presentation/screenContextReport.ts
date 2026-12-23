/**
 * The ScreenContext presence feed — the front app on the skin's machine as typed brain input:
 * its bundle id, a coarse category and the seconds since the last keyboard or pointer input — carried to the gateway
 * as the `screen_context_report` client control, which attaches it to each brain turn as `screen_context`. Behind
 * the hello feature `screen_context_report`: the skin declares it (`screenContextReport: true` on the client) and
 * sends the frame only to a gateway whose hello offered it. `null` is the skin's switch turned off: the frame then
 * carries no context and the gateway drops what it held. Never a window title, never text, never pixels.
 */
import type { ClientControl } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '#textBoundary';

/** The hello feature both sides name. */
export const SCREEN_CONTEXT_REPORT_FEATURE = 'screen_context_report';

/** The frame's closed category words (protocol `AdminScreenCategory`). */
export const SCREEN_CATEGORIES = ['editor', 'browser', 'terminal', 'chat', 'media', 'other'] as const;
export type ScreenCategory = (typeof SCREEN_CATEGORIES)[number];

/** One sample of the front app as the skin reads it. */
export type ScreenContextSample = {
  /** The front app's bundle id, or null when nothing is frontmost. */
  bundleId: string | null;
  category: ScreenCategory;
  /** Seconds since the last keyboard or pointer input. */
  idleS: number;
};

/** The gateway's bound on the idle seconds (30 days). */
export const SCREEN_CONTEXT_MAX_IDLE_S = 30 * 24 * 3600;

/** A bundle id's shape (the gateway's rule): reverse-DNS characters only, 1 to 255 of them. */
const BUNDLE_ID = /^[A-Za-z0-9._-]{1,255}$/;
const isScreenCategory = (value: unknown): value is ScreenCategory =>
  SCREEN_CATEGORIES.some((candidate) => candidate === value);

/** The `screen_context_report` control for `sample` (the clearing frame for null), or null when the sample is
 * outside the gateway's bounds (a category word it does not know, an idle that is not a non-negative number). A
 * bundle id outside its shape rides as no name; a fractional idle floors; a very long one is held at the bound. */
export function screenContextReportControl(sample: ScreenContextSample | null | undefined): ClientControl | null {
  if (sample === null || sample === undefined) return { type: 'screen_context_report' };
  if (!isPlainObject(sample)) return null;
  const bundleId = ownProp(sample, 'bundleId');
  const category = ownProp(sample, 'category');
  const idleS = ownProp(sample, 'idleS');
  if (!isScreenCategory(category)) return null;
  if (typeof idleS !== 'number' || !Number.isFinite(idleS) || idleS < 0) return null;
  const idle = Math.min(Math.floor(idleS), SCREEN_CONTEXT_MAX_IDLE_S);
  const named = typeof bundleId === 'string' && BUNDLE_ID.test(bundleId);
  return {
    type: 'screen_context_report',
    context: named ? { bundle_id: bundleId, category, idle_s: idle } : { category, idle_s: idle },
  };
}
