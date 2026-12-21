/**
 * The Client Core's half of the hello's version floors (libs/gateway/gateway-protocol/src/version_floor.rs).
 *
 * A skin that knows its own build passes `clientVersion` (its product key, its version, the oldest gateway it works
 * with and how it is updated); the hello carries it as `capabilities.client_version`. A gateway that finds either
 * side below the other's floor answers `update_needed` instead of the receipt: the client holds (no redial, since
 * every redial would meet the same answer) and emits `update_needed` so the skin can say, calmly, what to update and
 * where. `retryAfterUpdate()` lifts the hold. A hello without `clientVersion` is admitted as before.
 */
import type { ClientVersion, UpdateNeeded, UpdateRoute, UpdateSide } from '@voidfab/vulpine-protocol';
import { hasUnsafeControlOrInvisible } from '#textBoundary';

export type { ClientVersion, UpdateNeeded, UpdateRoute, UpdateSide };

export type UpdateNeededEvent = { type: 'update_needed'; update: UpdateNeeded };

const SIDES: readonly UpdateSide[] = ['client', 'gateway'];
const ROUTES: readonly UpdateRoute[] = ['sparkle', 'testflight', 'gateway_app', 'other'];
/** The protocol's bound on a product key or a version (version_floor.rs `FIELD_MAX_CHARS`). */
const FIELD_MAX = 32;

/** The `update_needed` body as it arrives: every field unchecked until `parseUpdateNeeded` reads it. */
type WireUpdateNeeded = {
  readonly side?: unknown;
  readonly product?: unknown;
  readonly version?: unknown;
  readonly floor?: unknown;
  readonly update_via?: unknown;
};

const field = (value: unknown): string | null =>
  typeof value === 'string' && value.trim().length >= 1 && value.length <= FIELD_MAX && !hasUnsafeControlOrInvisible(value) ? value.trim() : null;

/** The wire's `update_needed` body, or null when it is outside its shape. An unknown route reads as `other`. */
export function parseUpdateNeeded(value: unknown): UpdateNeeded | null {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return null;
  const own = (key: keyof WireUpdateNeeded): unknown => (Object.hasOwn(value, key) ? Reflect.get(value, key) : undefined);
  const side = SIDES.find((known) => known === own('side'));
  const product = field(own('product'));
  const version = field(own('version'));
  const floor = field(own('floor'));
  if (!side || !product || !version || !floor) return null;
  const update_via = ROUTES.find((known) => known === own('update_via')) ?? 'other';
  return { side, product, version, floor, update_via };
}

/** What the hello carries for a skin's `clientVersion` option: bounded, or nothing (no floor). */
export function helloClientVersion(version: ClientVersion | undefined): ClientVersion | null {
  if (!version || typeof version !== 'object' || Array.isArray(version)) return null;
  const product = field(version.product);
  const own = field(version.version);
  if (!product || !own) return null;
  const minGateway = field(version.min_gateway);
  return {
    product,
    version: own,
    ...(minGateway ? { min_gateway: minGateway } : {}),
    update_via: ROUTES.includes(version.update_via) ? version.update_via : 'other',
  };
}
