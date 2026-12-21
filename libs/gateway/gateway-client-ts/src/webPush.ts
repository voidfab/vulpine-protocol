/**
 * Web Push for a browser skin (docs/contracts/reach-web-push.v1.md).
 *
 * A skin that sets `webPush: true` declares `web_push` at hello. The gateway then sends the key a browser subscribes
 * under (`web_push_key`, only while its Web Push is on). The skin subscribes at the browser's push service and hands
 * the subscription's endpoint back with `registerWebPush`. When a reply is cut off because the page's link went, the
 * gateway sends that endpoint one push with no body, and the page's service worker shows a notification.
 *
 * `resumeReplies: true` is the other half: the client asks a cut-off reply back when it returns as the same owner
 * (`resume_playback`), and tells the gateway when a reply arrived in full (`playback_received`), so a reply the page
 * already has never sends a push. The gateway keeps a reply only for a client that declared these, so a skin sets
 * both once its browser holds a subscription.
 *
 * Plain TypeScript: the browser calls here are the Push API's own.
 */

import { hasUnsafeControlOrInvisible, isPlainObject, ownProp } from '#textBoundary';

/** The hello feature a skin declares (`webPush: true`). */
export const WEB_PUSH_FEATURE = 'web_push';
/** `resumeReplies: true`: the gateway keeps a cut-off reply for this client, and reads what the client holds. */
export const WEB_PUSH_REPLY_FEATURES: readonly string[] = ['resume_playback', 'playback_received'];

/** The gateway's key: subscribe under it, then call `registerWebPush` with the endpoint. */
export type WebPushKeyEvent = { type: 'web_push_key'; key: string };

/** A cut-off reply asked back after a return: `started` before its audio, then `finished` or `refused`. */
export type PlaybackResumeEvent =
  | { type: 'playback_resume'; state: 'started'; turnId: string }
  | { type: 'playback_resume'; state: 'finished'; turnId: string; replayed: number }
  | { type: 'playback_resume'; state: 'refused'; turnId: string; reason: string };

/** An uncompressed P-256 point (65 bytes) in base64url is 87 characters. */
const KEY_SHAPE = /^[A-Za-z0-9_-]{87}$/;

/** The wire event as the client emits it; null when the key is not the closed shape. */
export function webPushKeyEvent(event: unknown): WebPushKeyEvent | null {
  if (!isPlainObject(event)) return null;
  const key = ownProp(event, 'key');
  if (typeof key !== 'string') return null;
  try {
    webPushKeyBytes(key);
  } catch {
    /* REASON: non-P-256 uncompressed point is rejected fail-closed as null event */
    return null;
  }
  return { type: 'web_push_key', key };
}

/** The key's bytes, as `pushManager.subscribe` takes them. Throws on a key that is not the closed shape. */
export function webPushKeyBytes(key: string): Uint8Array<ArrayBuffer> {
  if (typeof key !== 'string' || !KEY_SHAPE.test(key)) throw new Error('web_push_key_invalid');
  const text = atob(key.replaceAll('-', '+').replaceAll('_', '/'));
  const bytes = new Uint8Array(new ArrayBuffer(text.length));
  for (let at = 0; at < text.length; at += 1) bytes[at] = text.charCodeAt(at);
  if (bytes.length !== 65 || bytes[0] !== 4) throw new Error('web_push_key_invalid');
  return bytes;
}

/** Why this page cannot use Web Push, or null when it can. */
export type WebPushMissing = 'insecure' | 'no_service_worker' | 'no_push' | 'no_notifications';

function hasServiceWorker(scope: object): boolean {
  const navigator: unknown = Reflect.get(scope, 'navigator');
  if (!navigator || typeof navigator !== 'object') return false;
  const sw: unknown = Reflect.get(navigator, 'serviceWorker');
  return sw !== null && typeof sw === 'object';
}

/** What the page lacks for Web Push: a secure context, service workers, the Push API or notifications. */
export function webPushMissing(scope: object = globalThis): WebPushMissing | null {
  if (!scope || typeof scope !== 'object' || Reflect.get(scope, 'isSecureContext') !== true) return 'insecure';
  if (!hasServiceWorker(scope)) return 'no_service_worker';
  if (typeof Reflect.get(scope, 'PushManager') !== 'function') return 'no_push';
  if (typeof Reflect.get(scope, 'Notification') !== 'function') return 'no_notifications';
  return null;
}

/** The part of a service worker registration this needs (the tests pass a stand-in). */
export type PushRegistration = {
  pushManager: {
    getSubscription(): Promise<PushSubscriptionLike | null>;
    subscribe(options: { userVisibleOnly: boolean; applicationServerKey: Uint8Array<ArrayBuffer> }): Promise<PushSubscriptionLike>;
  };
};
type PushSubscriptionLike = {
  endpoint: string;
  options?: { applicationServerKey?: ArrayBuffer | null };
  unsubscribe(): Promise<boolean>;
};

function keyBufferBytes(held: unknown): Uint8Array | null {
  try {
    if (held instanceof ArrayBuffer) return new Uint8Array(held);
    if (ArrayBuffer.isView(held)) return new Uint8Array(held.buffer, held.byteOffset, held.byteLength);
    return null;
  } catch {
    /* REASON: detached ArrayBuffer fails closed to mismatch so subscription is re-created */
    return null;
  }
}

function sameKey(held: ArrayBuffer | null | undefined, wanted: Uint8Array): boolean {
  const bytes = keyBufferBytes(held);
  return bytes !== null && bytes.length === wanted.length && bytes.every((byte, at) => byte === wanted[at]);
}

const MAX_WEB_PUSH_ENDPOINT_CHARS = 2048;

function isEndpointStringShape(endpoint: unknown): endpoint is string {
  if (typeof endpoint !== 'string') return false;
  return endpoint.length > 0 && endpoint.length <= MAX_WEB_PUSH_ENDPOINT_CHARS;
}

function hasCleanEndpointChars(endpoint: string): boolean {
  return !hasUnsafeControlOrInvisible(endpoint) && !/\s/.test(endpoint);
}

function isAllowedHttpsUrl(parsed: URL): boolean {
  return parsed.protocol === 'https:'
    && parsed.username.length === 0
    && parsed.password.length === 0
    && parsed.hash.length === 0;
}

function parseHttpsEndpoint(endpoint: string): URL {
  let parsed: URL;
  try {
    parsed = new URL(endpoint);
  } catch {
    /* REASON: malformed push endpoint URL is rejected fail-closed with one closed code */
    throw new Error('web_push_endpoint_invalid');
  }
  if (!isAllowedHttpsUrl(parsed)) {
    throw new Error('web_push_endpoint_invalid');
  }
  return parsed;
}

function validateWebPushEndpoint(endpoint: unknown): string {
  if (!isEndpointStringShape(endpoint) || !hasCleanEndpointChars(endpoint)) {
    throw new Error('web_push_endpoint_invalid');
  }
  parseHttpsEndpoint(endpoint);
  return endpoint;
}

export function isValidWebPushEndpoint(endpoint: unknown): endpoint is string {
  try {
    validateWebPushEndpoint(endpoint);
    return true;
  } catch {
    /* REASON: invalid push endpoint fails closed to false for caller gating */
    return false;
  }
}

/**
 * The endpoint of this browser's subscription under `key`: the one it already holds, or a new one. A subscription
 * made under another key (the gateway's key changed, or another gateway's) is dropped first: a push service takes a
 * push only from the key the subscription was made under.
 */
export async function subscribeWebPush(registration: PushRegistration, key: string): Promise<string> {
  const wanted = webPushKeyBytes(key);
  const held = await registration.pushManager.getSubscription();
  if (held && sameKey(held.options?.applicationServerKey, wanted)) {
    return validateWebPushEndpoint(held.endpoint);
  }
  if (held) await held.unsubscribe();
  const made = await registration.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: wanted });
  return validateWebPushEndpoint(made?.endpoint);
}

/** Drop this browser's subscription. True when there was one. */
export async function unsubscribeWebPush(registration: PushRegistration): Promise<boolean> {
  const held = await registration.pushManager.getSubscription();
  return held ? held.unsubscribe() : false;
}
