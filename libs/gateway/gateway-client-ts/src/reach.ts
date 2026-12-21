import type { ClientReach } from '@voidfab/vulpine-protocol';

/**
 * Reach: which reach route carries a
 * gateway url, as the shell knows it (the Glyph reads its relay's status
 * file): the route kind, the path it took and its round trip. The Core puts
 * it on `route_won` and in its hello, so the Admin's Live sessions row reads
 * "a client Mac, iroh direct, 41 ms". Closed words and a fleet label only: an
 * address, a key or a mail never passes. The same rule is
 * `ClientReach::bounded` in libs/gateway/gateway-protocol (client_reach.rs).
 *
 * Plain TypeScript: does not accept Effect's bundle cost for
 * browser-clean `packages/`.
 */
export const REACH_ROUTES: readonly string[] = Object.freeze(['lan', 'iroh', 'headscale', 'wireguard', 'cloudflare', 'ssh', 'command', 'tcp']);
/** The path words (`direct`, `relay`: iroh's; `lan`, `ssh`: the carrier itself). */
export const REACH_VIAS: readonly string[] = Object.freeze(['direct', 'relay', 'lan', 'ssh']);
/** A round trip past this is no measurement (ten minutes). */
const REACH_RTT_MAX_MS = 600_000;
const LABEL_MAX_CHARS = 32;

/** A fleet label (`a client Mac`, `pc1`): letters, digits, spaces, `.`, `_`, `-`, at most 32 characters, starting
 * with a letter; never only digits and dots (an IPv4 address). */
export function reachLabel(value: unknown): string | null {
  if (typeof value !== 'string') return null;
  const label = value.trim();
  if (label.length === 0 || label.length > LABEL_MAX_CHARS) return null;
  if (!/^[A-Za-z][A-Za-z0-9 ._-]*$/.test(label)) return null;
  return label;
}

/** The reach a shell handed over, bounded; null when it names no known route kind. */
export function clientReach(value: unknown): ClientReach | null {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const own = (key: string): unknown => (Object.hasOwn(value, key) ? Reflect.get(value, key) : undefined);
  const rawRoute = own('route');
  const route = typeof rawRoute === 'string' && REACH_ROUTES.includes(rawRoute) ? rawRoute : null;
  if (route === null) return null;
  const reach: ClientReach = { route };
  const rawVia = own('via');
  if (typeof rawVia === 'string' && REACH_VIAS.includes(rawVia)) reach.via = rawVia;
  const rawRtt = own('rtt_ms');
  if (typeof rawRtt === 'number' && Number.isFinite(rawRtt) && rawRtt >= 0 && rawRtt <= REACH_RTT_MAX_MS) {
    reach.rtt_ms = Math.round(rawRtt);
  }
  const from = reachLabel(own('from'));
  if (from !== null) reach.from = from;
  return reach;
}
