/**
 * A browser's client for a reach door. It dials the door over WebTransport, pinned by
 * the certificate hashes the gateway's key signed, proves this browser's own Ed25519 key in the door hello, and
 * then pairs or opens `vulpine/voice/1`. The contract is docs/contracts/reach-door.v1.md.
 *
 * -: when the gateway also serves a WebRTC door, a browser with no WebTransport dials that, and
 *   a browser whose WebTransport does not answer falls back to it after a short wait (`./doorRtc`). The hello,
 *   pairing and voice are the same bytes on either.
 * - The browser's key is a WebCrypto Ed25519 key made non-extractable: the page can sign with it and can never
 *   read it. It lives in this origin's IndexedDB with what pairing learned (the gateway's key, where its door is,
 *   the pins). Clearing the site's data forgets the pairing.
 * - Nothing here is trusted from a link until the gateway's signature over the pins is checked, and a browser
 *   that is already paired takes a link only from its own gateway.
 * - It needs a secure context (an https page, or a page on this machine): WebTransport and WebCrypto are not
 *   there otherwise, and `doorSupport` says which is missing.
 * -: a link may ask for a passkey. The browser then makes one for this page's site, pairs it in
 *   place of its own key, and proves it at every connect with an assertion, which the person confirms. The page's
 *   own key still opens the pairing session and is not paired.
 *
 * Plain TypeScript: does not accept Effect's bundle cost for browser-clean `packages/`.
 */
import { isDoorWay, rememberedFirst, usableWay, type DoorWay } from './doorRemember';
import {
  DOOR_PATH,
  MEDIA_KIND_REPLY,
  ReplyFence,
  decodeChallenge,
  decodeMediaFrame,
  decodeVerdict,
  doorStatement,
  encodeAnswer,
  encodeAssertion,
  encodePasskeyBlock,
  frameLen32,
  hex,
  parseDoorLink,
  pinsStatement,
  pointOfSpki,
  validPins,
  type Bytes,
  type DoorLink,
  type DoorPins,
  type DoorRelay,
  type MediaHeader,
} from './doorWire';
import { RtcDialError, datagramWriter, dialRtcDoor, type DoorStream, type DoorTransport } from './doorRtc';
import { isPlainObject, ownProp } from '../textBoundary';

/** Why a door call failed: one closed word, and the door's close code when it gave one. Never a key or an address. */
export class DoorError extends Error {
  constructor(
    readonly word: string,
    readonly code: number | null = null,
    cause?: unknown,
  ) {
    super(code === null ? `door: ${word}` : `door: ${word} (code ${code})`, cause === undefined ? undefined : { cause });
    this.name = 'DoorError';
  }
}

/** Whether `err` is a DOMException of the given name (WebCrypto and WebTransport fail with these). */
function named(err: unknown, name: string): boolean {
  return err instanceof Error && err.name === name;
}

/** Whether `err` is how a read or a wait fails once its session is over, on either kind of door. */
function sessionOver(err: unknown): boolean {
  return named(err, 'WebTransportError') || named(err, 'DoorClosed');
}

/** Which door a session came in by. */
export type DoorVia = 'webtransport' | 'webrtc';

/** How a door call dials. */
export interface DoorOptions {
  /** Dial this door only. Unset: WebTransport first, and the WebRTC door when the gateway serves one. */
  via?: DoorVia;
  /**
   * True dials the relay door only, false never dials it. Unset: the gateway's own addresses first, and the
   * relay beside them once they have failed or a moment has passed.
   */
  relay?: boolean;
  /**
   * True dials the way that won last alone, and the other ways only when it fails
   * (`doorRemember.ts`). Unset or false: every dial is the race, and nothing is remembered.
   */
  remember?: boolean;
  /** Optional cancellation signal for dialing, door hello, and voice hello. */
  signal?: AbortSignal;
}

function hasDoorTransport(scope: typeof globalThis): boolean {
  return typeof scope.WebTransport === 'function' || typeof scope.RTCPeerConnection === 'function';
}

function hasWebCrypto(scope: typeof globalThis): boolean {
  return scope.crypto !== undefined && scope.crypto.subtle !== undefined;
}

function pushMissing(missing: string[], ok: boolean, name: string): void {
  if (!ok) missing.push(name);
}

/** What this browser lacks for a door; an empty list when it can use one. */
export function doorSupport(scope: typeof globalThis = globalThis): string[] {
  const missing: string[] = [];
  pushMissing(missing, scope.isSecureContext === true, 'secure-context');
  // Either way in will do: the WebRTC door is for a browser that has no WebTransport.
  pushMissing(missing, hasDoorTransport(scope), 'webtransport');
  pushMissing(missing, hasWebCrypto(scope), 'webcrypto');
  pushMissing(missing, scope.indexedDB !== undefined, 'storage');
  return missing;
}

/**: the passkey a browser was paired with. Public values only; the private key never leaves its authenticator. */
interface DoorPasskey {
  credentialId: Bytes;
  /** The passkey's public key, an uncompressed P-256 point. The gateway's row is named by its SHA-256. */
  point: Bytes;
  /** The gateway's row asks for user verification at each connect. */
  verify: boolean;
}

/** What this browser keeps about its gateway once paired. */
export interface DoorRecord {
  /** The label the gateway paired this browser under. */
  label: string;
  pins: DoorPins;
  hosts: string[];
  /** The UDP port of the gateway's WebRTC door, when it serves one. */
  rtcPort: number | null;
  /**: the passkey this browser proves, when it was paired with one; null when its own key is paired. */
  passkey: DoorPasskey | null;
  /**: the relay door the gateway named, dialed when its own addresses do not answer. */
  relay: DoorRelay | null;
}

interface Stored {
  keys: CryptoKeyPair | null;
  record: DoorRecord | null;
}

const DB = 'vulpine-reach-door';
const STORE = 'door';
const ED25519 = { name: 'Ed25519' } as const;
const HELLO_TIMEOUT_MS = 5_000;
/**: how long a person is given to confirm a passkey prompt; the helper's doors wait as long for the answer. */
const PERSON_WAIT_MS = 60_000;
/** How long one WebRTC dial is given to open its channels. */
const RTC_WAIT_MS = 5_000;
/** How long WebTransport is given to answer before the WebRTC door is dialed beside it. */
const RTC_STAGGER_MS = 250;
/**: how long the gateway's own addresses are given to answer before the relay door is dialed beside them. */
const RELAY_STAGGER_MS = 500;
const VOICE_HELLO_TIMEOUT_MS = 15_000;

const FRAME_MAX = 4096;
const CONTROL_MAX = 1 << 20;
const UTF8_DECODER = new TextDecoder('utf-8', { fatal: true });
const UTF8_ENCODER = new TextEncoder();

function request<T>(made: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    made.onsuccess = () => resolve(made.result);
    made.onerror = () => reject(new DoorError('storage'));
  });
}

async function database(): Promise<IDBDatabase> {
  const opening = indexedDB.open(DB, 1);
  opening.onupgradeneeded = () => opening.result.createObjectStore(STORE);
  return request(opening);
}

function isValidPort(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 65_535;
}

function isKeyPair(value: unknown): value is CryptoKeyPair {
  return isPlainObject(value) && Object.hasOwn(value, 'privateKey') && Object.hasOwn(value, 'publicKey');
}

function isRecord(value: unknown): value is DoorRecord {
  if (!isPlainObject(value)) return false;
  return typeof ownProp(value, 'label') === 'string' && isPlainObject(ownProp(value, 'pins')) && Array.isArray(ownProp(value, 'hosts'));
}

function isOptionalPort(value: unknown): value is number | null {
  return value === null || isValidPort(value);
}

function isRelay(value: unknown): value is DoorRelay {
  if (!isPlainObject(value)) return false;
  return typeof ownProp(value, 'host') === 'string' && isValidPort(ownProp(value, 'port')) && isOptionalPort(ownProp(value, 'rtcPort'));
}

function isPasskey(value: unknown): value is DoorPasskey {
  if (!isPlainObject(value)) return false;
  return ownProp(value, 'credentialId') instanceof Uint8Array && ownProp(value, 'point') instanceof Uint8Array && typeof ownProp(value, 'verify') === 'boolean';
}

function normalizeOptionalPort(value: unknown): number | null {
  return isValidPort(value) ? value : null;
}

function normalizeOptionalPasskey(value: unknown): DoorPasskey | null {
  return isPasskey(value) ? value : null;
}

function normalizeOptionalRelay(value: unknown): DoorRelay | null {
  return isRelay(value) ? value : null;
}

function normalizeStoredRecord(record: unknown): DoorRecord | null {
  if (!isRecord(record)) return null;
  // A record kept before the WebRTC door existed names no port for it, and one kept before no passkey.
  return {
    ...record,
    rtcPort: normalizeOptionalPort(ownProp(record, 'rtcPort')),
    passkey: normalizeOptionalPasskey(ownProp(record, 'passkey')),
    relay: normalizeOptionalRelay(ownProp(record, 'relay')),
  };
}

async function stored(): Promise<Stored> {
  const db = await database();
  try {
    const store = db.transaction(STORE, 'readonly').objectStore(STORE);
    const [keys, record] = await Promise.all([request<unknown>(store.get('keys')), request<unknown>(store.get('record'))]);
    return { keys: isKeyPair(keys) ? keys : null, record: normalizeStoredRecord(record) };
  } finally {
    db.close();
  }
}

async function keep(name: 'keys' | 'record' | 'way', value: CryptoKeyPair | DoorRecord | DoorWay | null): Promise<void> {
  const db = await database();
  try {
    const store = db.transaction(STORE, 'readwrite').objectStore(STORE);
    if (value === null) await request(store.delete(name));
    else await request(store.put(value, name));
  } finally {
    db.close();
  }
}

/**: the way that won last, when one is kept whole. The dial has just read its key from the same store. */
async function keptWay(): Promise<DoorWay | null> {
  const db = await database();
  try {
    const way = await request<unknown>(db.transaction(STORE, 'readonly').objectStore(STORE).get('way'));
    return isDoorWay(way) ? way : null;
  } finally {
    db.close();
  }
}

/**
 * Keep or forget the way that won. A store that refuses the write never fails a connect: the next dial is the
 * race. Anything that is not the store's own refusal is thrown.
 */
async function keepWay(way: DoorWay | null): Promise<void> {
  try {
    await keep('way', way);
  } catch (err) {
    if (!(err instanceof DoorError) || err.word !== 'storage') throw err;
  }
}

async function sha256(bytes: Bytes): Promise<Bytes> {
  return new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
}

function isAborted(signal?: AbortSignal): boolean {
  return signal !== undefined && signal.aborted;
}

function checkAborted(signal?: AbortSignal): void {
  if (isAborted(signal)) throw new DoorError('aborted');
}

function ensurePasskeyApi(): void {
  if (typeof PublicKeyCredential !== 'function' || navigator.credentials === undefined) {
    throw new DoorError('no-passkey');
  }
}

function passkeyCreateOptions(pins: DoorPins, verify: boolean, signal?: AbortSignal): CredentialCreationOptions {
  return {
    ...(signal === undefined ? {} : { signal }),
    publicKey: {
      // Nothing reads this registration's own signature, so its challenge is only fresh bytes.
      challenge: crypto.getRandomValues(new Uint8Array(32)),
      rp: { name: 'Vulpine', id: location.hostname },
      user: { id: crypto.getRandomValues(new Uint8Array(16)), name: `gateway ${gatewayTag(pins)}`, displayName: 'Vulpine gateway' },
      pubKeyCredParams: [{ type: 'public-key', alg: -7 }],
      authenticatorSelection: { residentKey: 'discouraged', userVerification: verify ? 'required' : 'discouraged' },
      attestation: 'none',
      timeout: PERSON_WAIT_MS,
    },
  };
}

async function requestPasskeyCreation(pins: DoorPins, verify: boolean, signal?: AbortSignal): Promise<Credential | null> {
  try {
    return await navigator.credentials.create(passkeyCreateOptions(pins, verify, signal));
  } catch (err) {
    throw new DoorError(isAborted(signal) ? 'aborted' : 'passkey-canceled', null, err);
  }
}

function spkiPointFromAttestation(response: AuthenticatorAttestationResponse): Bytes | null {
  const spki = response.getPublicKeyAlgorithm() === -7 ? response.getPublicKey() : null;
  return spki === null ? null : pointOfSpki(new Uint8Array(spki));
}

function extractPasskeyRecord(made: Credential | null, verify: boolean): DoorPasskey {
  if (!(made instanceof PublicKeyCredential) || !(made.response instanceof AuthenticatorAttestationResponse)) {
    throw new DoorError('passkey-canceled');
  }
  const point = spkiPointFromAttestation(made.response);
  if (point === null) throw new DoorError('passkey-key');
  return { credentialId: new Uint8Array(made.rawId), point, verify };
}

/**
 * Make a passkey for this page's site and read its public key. The gateway takes ES256 only, and no
 * attestation is asked for. Refused `no-passkey` (this browser has none here),
 * `passkey-canceled` (the person or the browser said no) or `passkey-key` (not a key the gateway takes).
 */
async function makePasskey(pins: DoorPins, verify: boolean, signal?: AbortSignal): Promise<DoorPasskey> {
  checkAborted(signal);
  ensurePasskeyApi();
  const made = await requestPasskeyCreation(pins, verify, signal);
  checkAborted(signal);
  return extractPasskeyRecord(made, verify);
}

async function passkeyGetOptions(passkey: DoorPasskey, statement: Bytes, signal?: AbortSignal): Promise<CredentialRequestOptions> {
  return {
    ...(signal === undefined ? {} : { signal }),
    publicKey: {
      challenge: await sha256(statement),
      rpId: location.hostname,
      allowCredentials: [{ type: 'public-key', id: passkey.credentialId }],
      userVerification: passkey.verify ? 'required' : 'discouraged',
      timeout: PERSON_WAIT_MS,
    },
  };
}

async function requestAssertionCredential(
  passkey: DoorPasskey,
  statement: Bytes,
  signal?: AbortSignal,
): Promise<Credential | null> {
  try {
    return await navigator.credentials.get(await passkeyGetOptions(passkey, statement, signal));
  } catch (err) {
    throw new DoorError(isAborted(signal) ? 'aborted' : 'passkey-canceled', null, err);
  }
}

function encodeAssertionResponse(passkey: DoorPasskey, got: Credential | null): Bytes {
  if (!(got instanceof PublicKeyCredential) || !(got.response instanceof AuthenticatorAssertionResponse)) {
    throw new DoorError('passkey-canceled');
  }
  const { authenticatorData, clientDataJSON, signature } = got.response;
  const proof = encodeAssertion({
    point: passkey.point,
    authData: new Uint8Array(authenticatorData),
    clientData: new Uint8Array(clientDataJSON),
    signature: new Uint8Array(signature),
  });
  if (proof === null) throw new DoorError('bad-answer');
  return proof;
}

/**: the passkey's assertion for one hello's statement. The person confirms it; refused `passkey-canceled`. */
async function assertion(passkey: DoorPasskey, statement: Bytes, signal?: AbortSignal): Promise<Bytes> {
  checkAborted(signal);
  const got = await requestAssertionCredential(passkey, statement, signal);
  checkAborted(signal);
  return encodeAssertionResponse(passkey, got);
}

/** This browser's key pair, made on first use. The private key is non-extractable. */
async function keyPair(): Promise<CryptoKeyPair> {
  const have = (await stored()).keys;
  if (have !== null) return have;
  const made = await crypto.subtle.generateKey(ED25519, false, ['sign', 'verify']);
  if (!isKeyPair(made)) throw new DoorError('webcrypto');
  try {
    await keep('keys', made);
  } catch (err) {
    // The browser made the key and will not store it (seen in Playwright's WebKit: no CryptoKey can be cloned
    // there). A key that cannot be kept is no pairing, and it is never stored in a form the page could read.
    throw new DoorError('key-storage', null, err);
  }
  return made;
}

async function publicKey(keys: CryptoKeyPair): Promise<Bytes> {
  return new Uint8Array(await crypto.subtle.exportKey('raw', keys.publicKey));
}

/** Whether `link`'s pins carry the signature of the gateway key the link names. */
async function linkVouched(link: DoorLink): Promise<boolean> {
  const statement = pinsStatement(link.pins);
  if (statement === null) return false;
  try {
    const key = await crypto.subtle.importKey('raw', link.pins.gateway, ED25519, false, ['verify']);
    return await crypto.subtle.verify(ED25519, key, link.signature, statement);
  } catch (err) {
    // 32 bytes that are not a public key vouch for nothing. Anything else is this browser's WebCrypto, not the link.
    if (named(err, 'DataError')) return false;
    throw new DoorError('webcrypto', null, err);
  }
}

/** The record this browser keeps, or null when it is not paired. */
export async function doorRecord(): Promise<DoorRecord | null> {
  return (await stored()).record;
}

/** Forget the pairing and this browser's key. The gateway's row stays until it is revoked there. */
export async function forgetDoor(): Promise<void> {
  await keep('record', null);
  await keep('keys', null);
  await keep('way', null);
}

/**
 * A writer nobody waits on still ends with its session, and its `closed` then rejects: handled here so the end of
 * a session is never an unhandled rejection on the page (WebKit reports one for each).
 */
function quietly<T>(writer: WritableStreamDefaultWriter<T>): WritableStreamDefaultWriter<T> {
  void writer.closed.catch(() => {
    // REASON: closed rejection is expected when stream aborts or peer disconnects.
    return undefined;
  });
  return writer;
}

function swallowPromise(promise: Promise<unknown>): void {
  void promise.catch(() => {
    // REASON: race loser or aborted work rejection is expected and handled by winner/caller.
  });
}

function safeReleaseLock(lockable: { releaseLock(): void }): void {
  try {
    lockable.releaseLock();
  } catch {
    // REASON: releasing a stream lock already released on teardown is expected.
  }
}

function releaseWriter<T>(writer: WritableStreamDefaultWriter<T> | null, mode: 'abort' | 'close'): void {
  if (writer === null) return;
  const done = mode === 'close' ? writer.close() : writer.abort();
  swallowPromise(done);
  safeReleaseLock(writer);
}

function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  return a.length === b.length && a.every((byte, at) => byte === b[at]);
}

function safeTimerMs(ms: number): number {
  return Number.isFinite(ms) && ms >= 0 ? Math.min(ms, 0x7fff_ffff) : 0;
}

/** A reader of `len32` frames and of a stream's whole rest, over one receiving stream. */
class FrameReader {
  private held: Bytes = new Uint8Array(0);
  private readonly reader: ReadableStreamDefaultReader<Uint8Array>;

  constructor(stream: ReadableStream<Uint8Array>) {
    this.reader = stream.getReader();
  }

  private async fill(maxHeld: number): Promise<boolean> {
    const { value, done } = await this.reader.read();
    if (done || value === undefined) return false;
    if (this.held.length + value.length > maxHeld) throw new DoorError('frame-too-large');
    const next = new Uint8Array(this.held.length + value.length);
    next.set(this.held);
    next.set(value, this.held.length);
    this.held = next;
    return true;
  }

  private async readHeader(cap: number): Promise<boolean> {
    while (this.held.length < 4) {
      if (!(await this.fill(cap))) {
        if (this.held.length === 0) return false;
        throw new DoorError('stream');
      }
    }
    return true;
  }

  private async readBody(length: number, cap: number): Promise<Bytes> {
    while (this.held.length < 4 + length) {
      if (!(await this.fill(cap))) throw new DoorError('stream');
    }
    const frame = this.held.slice(4, 4 + length);
    this.held = this.held.slice(4 + length);
    return frame;
  }

  /** The next frame of at most `max` bytes; null when the stream ended at a frame boundary. */
  async frame(max: number): Promise<Bytes | null> {
    const cap = max + 4 + 65_536;
    if (!(await this.readHeader(cap))) return null;
    const length = new DataView(this.held.buffer, this.held.byteOffset, this.held.byteLength).getUint32(0);
    if (length > max) throw new DoorError('frame-too-large');
    return this.readBody(length, cap);
  }

  /** Everything left, at most `max` bytes. */
  async rest(max: number): Promise<Bytes> {
    while (this.held.length <= max && (await this.fill(max))) ;
    if (this.held.length > max) throw new DoorError('frame-too-large');
    return this.held;
  }

  cancel(): void {
    void this.reader
      .cancel()
      .catch(() => {
        // REASON: cancelling a closed or errored frame stream during teardown is expected.
      })
      .finally(() => safeReleaseLock(this.reader));
  }
}

function attachAbort(signal: AbortSignal | undefined, fn: () => void): () => void {
  if (signal === undefined) return () => {};
  signal.addEventListener('abort', fn, { once: true });
  return () => signal.removeEventListener('abort', fn);
}

function timeout<T>(work: Promise<T>, ms: number, word: string, signal?: AbortSignal): Promise<T> {
  if (isAborted(signal)) {
    swallowPromise(work);
    return Promise.reject(new DoorError('aborted'));
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  let detach = () => {};
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new DoorError(word)), safeTimerMs(ms));
    detach = attachAbort(signal, () => reject(new DoorError('aborted')));
  });
  swallowPromise(work);
  return Promise.race([work, late]).finally(() => {
    clearTimeout(timer);
    detach();
  });
}

function doorUrl(host: string, port: number): string {
  return `https://${host.includes(':') ? `[${host}]` : host}:${port}${DOOR_PATH}`;
}

/** A connection to a door, the certificate hashes it may have shown, and which door it is. */
interface Dialed {
  transport: DoorTransport;
  pins: readonly Bytes[];
  via: DoorVia;
  /**: the connection goes through the relay door. */
  relayed: boolean;
  /** The one host that answered (what a browser may remember). */
  host: string;
}

/** Where a gateway's doors are and which certificates they serve. */
type Target = Pick<DoorRecord, 'pins' | 'hosts' | 'rtcPort' | 'relay'>;

/**
 * What a door's WebTransport is dialed with: the pinned certificate hashes, and `requireUnreliable`. A door is
 * HTTP/3 on one UDP port, so a browser that would fall back to HTTP/2 over TCP when QUIC is slow to answer (Safari
 * does) has nothing to fall back to there, and voice needs datagrams. Chromium does not know the member and
 * ignores it.
 */
export function doorDialOptions(pins: readonly Bytes[]): { serverCertificateHashes: { algorithm: string; value: Bytes }[]; requireUnreliable: true } {
  return { serverCertificateHashes: pins.map((value) => ({ algorithm: 'sha-256', value })), requireUnreliable: true };
}

type LiveWeb = { host: string; transport: WebTransport };

function closeWebTransports(live: readonly LiveWeb[], keep?: LiveWeb): void {
  for (const one of live) {
    if (one !== keep) one.transport.close();
  }
}

function openWebTransports(hosts: readonly string[], port: number, pins: readonly Bytes[]): LiveWeb[] {
  const options = doorDialOptions(pins);
  const live: LiveWeb[] = [];
  for (const host of hosts) {
    try {
      live.push({ host, transport: new WebTransport(doorUrl(host, port), options) });
    } catch (err) {
      // A browser that cannot pin a certificate by its hash cannot use a door at all; a host it cannot make a
      // URL of is one host fewer.
      if (named(err, 'NotSupportedError')) {
        closeWebTransports(live);
        throw new DoorError('webtransport', null, err);
      }
    }
  }
  return live;
}

async function raceWebTransports(live: readonly LiveWeb[], pins: readonly Bytes[], signal: AbortSignal): Promise<Dialed> {
  const closeAll = () => closeWebTransports(live);
  const detach = attachAbort(signal, closeAll);
  try {
    const won = await Promise.any(live.map((one) => one.transport.ready.then(() => one)));
    if (signal.aborted) {
      closeAll();
      throw new DoorError('unreachable');
    }
    closeWebTransports(live, won);
    return { transport: won.transport, pins, via: 'webtransport', relayed: false, host: won.host };
  } catch (err) {
    closeAll();
    throw new DoorError('unreachable', null, err);
  } finally {
    detach();
  }
}

/** Dial every host at once over WebTransport and keep the first door that answers; the rest are closed. */
async function dialWeb(hosts: readonly string[], port: number, pins: readonly Bytes[], signal: AbortSignal): Promise<Dialed> {
  if (signal.aborted) throw new DoorError('unreachable');
  const live = openWebTransports(hosts, port, pins);
  if (live.length === 0 || signal.aborted) {
    closeWebTransports(live);
    throw new DoorError('unreachable');
  }
  return raceWebTransports(live, pins, signal);
}

function closeLateRtcWinners(
  tries: readonly Promise<{ host: string; door: DoorTransport }>[],
  won: { host: string; door: DoorTransport },
): void {
  void Promise.allSettled(tries).then((all) => {
    for (const one of all) {
      if (one.status === 'fulfilled' && one.value !== won) one.value.door.close();
    }
  });
}

function startRtcAttempt(
  host: string,
  port: number,
  pin: Bytes,
  abort: AbortController,
  onUnpinned: () => void,
): Promise<{ host: string; door: DoorTransport }> {
  // A candidate is an address: this machine's name is written as its loopback address.
  const addr = host === 'localhost' ? '127.0.0.1' : host;
  return dialRtcDoor(addr, port, pin, RTC_WAIT_MS, abort.signal).then(
    (door) => ({ host, door }),
    (err: unknown) => {
      // A door answered and served another certificate: no other host of this gateway serves this one either.
      if (err instanceof RtcDialError && err.unpinned) onUnpinned();
      throw err;
    },
  );
}

/** Every host at once over WebRTC with one pinned certificate; the first door to open wins and the rest are closed. */
async function rtcRace(hosts: readonly string[], port: number, pin: Bytes, outer: AbortSignal): Promise<{ host: string; door: DoorTransport }> {
  if (outer.aborted) throw new RtcDialError(false);
  const abort = new AbortController();
  const stop = () => abort.abort();
  const detach = attachAbort(outer, stop);
  let unpinned = false;
  const markUnpinned = () => {
    unpinned = true;
    stop();
  };
  const tries = hosts.map((host) => startRtcAttempt(host, port, pin, abort, markUnpinned));
  try {
    const won = await Promise.any(tries);
    stop();
    closeLateRtcWinners(tries, won);
    if (outer.aborted) {
      won.door.close();
      throw new RtcDialError(false);
    }
    return won;
  } catch {
    // REASON: RtcDialError(unpinned) summarizes the aggregated race failure for dialRtc.
    throw new RtcDialError(unpinned);
  } finally {
    detach();
  }
}

async function tryRtcPin(
  hosts: readonly string[],
  port: number,
  pin: Bytes,
  signal: AbortSignal,
): Promise<{ dialed: Dialed } | { unpinned: boolean }> {
  try {
    const won = await rtcRace(hosts, port, pin, signal);
    return { dialed: { transport: won.door, pins: [pin], via: 'webrtc', relayed: false, host: won.host } };
  } catch (err) {
    return { unpinned: err instanceof RtcDialError && err.unpinned };
  }
}

type RtcPinOutcome = { dialed: Dialed } | { unpinned: boolean };

function isTerminalRtcOutcome(outcome: RtcPinOutcome): boolean {
  return 'dialed' in outcome || !outcome.unpinned;
}

async function tryRtcPinsLoop(
  hosts: readonly string[],
  port: number,
  pins: readonly Bytes[],
  signal: AbortSignal,
): Promise<RtcPinOutcome> {
  let unpinned = false;
  for (const pin of pins) {
    if (signal.aborted) return { unpinned };
    const outcome = await tryRtcPin(hosts, port, pin, signal);
    // Nothing answered: another certificate would not change that.
    if (isTerminalRtcOutcome(outcome)) return outcome;
    unpinned = true;
  }
  return { unpinned };
}

/** Dial the WebRTC door. A browser checks one certificate hash per connection, so each pin is its own attempt. */
async function dialRtc(hosts: readonly string[], port: number, pins: readonly Bytes[], signal: AbortSignal): Promise<Dialed> {
  const outcome = await tryRtcPinsLoop(hosts, port, pins, signal);
  if ('dialed' in outcome) return outcome.dialed;
  // A door answered with a certificate this browser never learned: its pins are older than the door's.
  throw new DoorError(outcome.unpinned ? 'pins-expired' : 'unreachable');
}

async function waitForFirstOrDelay(ms: number, first: Promise<Dialed>, signal?: AbortSignal): Promise<boolean> {
  const settled = Promise.allSettled([first]).then(([one]) => one?.status === 'fulfilled');
  let timer: ReturnType<typeof setTimeout> | undefined;
  let detach = () => {};
  const wait = new Promise<boolean>((resolve) => {
    timer = setTimeout(() => resolve(false), safeTimerMs(ms));
    detach = attachAbort(signal, () => resolve(true));
  });
  return Promise.race([settled, wait]).finally(() => {
    clearTimeout(timer);
    detach();
  });
}

function abortDeferredFirst(first: Promise<Dialed> | undefined): never {
  if (first !== undefined) swallowPromise(first);
  throw new DoorError('unreachable');
}

/** Start `dial` once `first` has failed or `ms` have passed; never, when `first` answered in time. */
async function later(
  ms: number,
  first: Promise<Dialed> | undefined,
  dialFn: () => Promise<Dialed>,
  signal?: AbortSignal,
): Promise<Dialed> {
  if (isAborted(signal)) abortDeferredFirst(first);
  if (first !== undefined && (await waitForFirstOrDelay(ms, first, signal))) {
    throw new DoorError('unreachable');
  }
  return dialFn();
}

/** Every failure inside `err`, however the races that failed were nested. */
function failures(err: unknown): unknown[] {
  return err instanceof AggregateError ? err.errors.flatMap(failures) : [err];
}

/** The word a failed dial is reported with: the most telling of what each way said. */
function dialFailure(err: unknown): DoorError {
  const said = failures(err);
  const telling = said.find((one): one is DoorError => one instanceof DoorError && one.word !== 'unreachable');
  return telling ?? new DoorError('unreachable', null, err);
}

function hostsForWay(hosts: readonly string[], by: DoorVia, skip: { via: DoorVia; host: string } | null): readonly string[] {
  if (skip === null || skip.via !== by) return hosts;
  return hosts.filter((host) => host !== skip.host);
}

function canDialWeb(via: DoorVia | undefined, hosts: readonly string[]): boolean {
  return via !== 'webrtc' && typeof WebTransport === 'function' && hosts.length > 0;
}

function canDialRtc(via: DoorVia | undefined, rtcPort: number | null, hosts: readonly string[]): boolean {
  return via !== 'webtransport' && rtcPort !== null && typeof RTCPeerConnection === 'function' && hosts.length > 0;
}

/** The ways into one place: WebTransport at `port`, and the WebRTC door at `rtcPort` beside it when there is one. */
function waysTo(
  hosts: readonly string[],
  port: number,
  rtcPort: number | null,
  pins: readonly Bytes[],
  via: DoorVia | undefined,
  signal: AbortSignal,
  skip: { via: DoorVia; host: string } | null = null,
): Promise<Dialed>[] {
  // a way that was dialed alone and failed is not dialed again in the race that follows.
  const web = hostsForWay(hosts, 'webtransport', skip);
  const rtc = hostsForWay(hosts, 'webrtc', skip);
  const ways: Promise<Dialed>[] = [];
  if (canDialWeb(via, web)) ways.push(dialWeb(web, port, pins, signal));
  if (canDialRtc(via, rtcPort, rtc)) {
    ways.push(later(RTC_STAGGER_MS, ways[0], () => dialRtc(rtc, rtcPort!, pins, signal), signal));
  }
  return ways;
}

/** The first of `ways` to answer. Every other one that answers later is closed. */
async function firstOf(ways: readonly Promise<Dialed>[]): Promise<Dialed> {
  const won = await Promise.any(ways);
  void Promise.allSettled(ways).then((all) => {
    for (const one of all) {
      if (one.status === 'fulfilled' && one.value !== won) one.value.transport.close();
    }
  });
  return won;
}

function combineSignals(a: AbortSignal, b?: AbortSignal): { signal: AbortSignal; detach: () => void } {
  const combined = new AbortController();
  const stop = () => combined.abort();
  const detachA = attachAbort(a, stop);
  const detachB = attachAbort(b, stop);
  if (a.aborted || isAborted(b)) stop();
  return {
    signal: combined.signal,
    detach: () => {
      detachA();
      detachB();
    },
  };
}

function portsForWay(target: Target, way: DoorWay): { port: number; rtcPort: number | null } {
  if (!way.relayed) return { port: target.pins.port, rtcPort: target.rtcPort };
  return { port: target.relay !== null ? target.relay.port : target.pins.port, rtcPort: target.relay !== null ? target.relay.rtcPort : null };
}

async function dialRememberedWay(
  target: Target,
  pins: readonly Bytes[],
  way: DoorWay,
  raceSignal: AbortSignal,
  outerSignal?: AbortSignal,
): Promise<Dialed> {
  const { signal, detach } = combineSignals(raceSignal, outerSignal);
  try {
    const { port, rtcPort } = portsForWay(target, way);
    const tries = waysTo([way.host], port, rtcPort, pins, way.via, signal);
    if (tries.length === 0) throw new DoorError('unreachable');
    const won = await firstOf(tries);
    if (signal.aborted) {
      won.transport.close();
      throw new DoorError(isAborted(outerSignal) ? 'aborted' : 'unreachable');
    }
    won.relayed = way.relayed;
    return won;
  } finally {
    detach();
  }
}

function placesOf(target: Target): {
  hosts: string[];
  rtcPort: number | null;
  relayHost: string | null;
  relayRtcPort: number | null;
} {
  return {
    hosts: target.hosts,
    rtcPort: target.rtcPort,
    relayHost: target.relay !== null ? target.relay.host : null,
    relayRtcPort: target.relay !== null ? target.relay.rtcPort : null,
  };
}

async function dialRemembered(target: Target, pins: readonly Bytes[], options: DoorOptions): Promise<Dialed> {
  // the way that won last is dialed alone; the race runs only when it fails, without it.
  const last = usableWay(await keptWay(), placesOf(target), { via: options.via, relay: options.relay });
  checkAborted(options.signal);
  try {
    const ended = await rememberedFirst(
      last,
      (way, signal) => dialRememberedWay(target, pins, way, signal, options.signal),
      (skip) => race(target, pins, options, skip),
      (late) => late.transport.close(),
    );
    return ended.won;
  } catch (err) {
    checkAborted(options.signal);
    // Nothing opened: what was remembered was wrong.
    if (last !== null) await keepWay(null);
    throw err;
  }
}

/**
 * Dial a gateway's doors: WebTransport, and the WebRTC door beside it when there is one.: when the gateway
 * named a relay door, it is dialed the same two ways once the gateway's own addresses have all failed or
 * `RELAY_STAGGER_MS` have passed. The first to answer wins. The relay passes sealed packets to the same door, so
 * the same pins hold there.
 */
async function dial(target: Target, pins: readonly Bytes[], options: DoorOptions): Promise<Dialed> {
  checkAborted(options.signal);
  if (pins.length === 0) throw new DoorError('pins-expired');
  if (options.remember !== true) return race(target, pins, options, null);
  return dialRemembered(target, pins, options);
}

function resolveRelayTarget(target: Target, options: DoorOptions): DoorRelay | null {
  const relay = options.relay === false ? null : target.relay;
  if (options.relay === true && relay === null) throw new DoorError('no-relay');
  return relay;
}

function makeRelayWay(
  relay: DoorRelay,
  pins: readonly Bytes[],
  via: DoorVia | undefined,
  signal: AbortSignal,
  skipRelay: DoorWay | null,
  home: readonly Promise<Dialed>[],
): Promise<Dialed> {
  const through = async (): Promise<Dialed> => {
    const tries = waysTo([relay.host], relay.port, relay.rtcPort, pins, via, signal, skipRelay);
    if (tries.length === 0) throw new DoorError(skipRelay === null ? 'webtransport' : 'unreachable');
    const won = await firstOf(tries);
    won.relayed = true;
    return won;
  };
  const first = home.length === 0 ? undefined : Promise.any(home);
  return later(RELAY_STAGGER_MS, first, through, signal);
}

function skipFor(skip: DoorWay | null, relayed: boolean): DoorWay | null {
  return skip !== null && skip.relayed === relayed ? skip : null;
}

function buildHomeWays(
  target: Target,
  pins: readonly Bytes[],
  options: DoorOptions,
  skip: DoorWay | null,
  signal: AbortSignal,
): Promise<Dialed>[] {
  if (options.relay === true) return [];
  return waysTo(target.hosts, target.pins.port, target.rtcPort, pins, options.via, signal, skipFor(skip, false));
}

function buildRaceWays(
  target: Target,
  pins: readonly Bytes[],
  options: DoorOptions,
  skip: DoorWay | null,
  signal: AbortSignal,
): Promise<Dialed>[] {
  const relay = resolveRelayTarget(target, options);
  const home = buildHomeWays(target, pins, options, skip, signal);
  const ways = [...home];
  if (relay !== null) ways.push(makeRelayWay(relay, pins, options.via, signal, skipFor(skip, true), home));
  return ways;
}

async function awaitRaceWinner(ways: readonly Promise<Dialed>[], signal?: AbortSignal): Promise<Dialed> {
  try {
    const won = await firstOf(ways);
    if (isAborted(signal)) {
      won.transport.close();
      throw new DoorError('aborted');
    }
    return won;
  } catch (err) {
    checkAborted(signal);
    throw dialFailure(err);
  }
}

/** The race over every way in, without the one at `skip` (a remembered way already dialed alone and down). */
async function race(target: Target, pins: readonly Bytes[], options: DoorOptions, skip: DoorWay | null): Promise<Dialed> {
  checkAborted(options.signal);
  const abort = new AbortController();
  const detach = attachAbort(options.signal, () => abort.abort());
  try {
    const ways = buildRaceWays(target, pins, options, skip, abort.signal);
    // No WebTransport here, and no WebRTC door there (or the caller asked for a door this browser cannot dial). With
    // a way left out, there was simply no other way.
    if (ways.length === 0) throw new DoorError(skip === null ? 'webtransport' : 'unreachable');
    return await awaitRaceWinner(ways, options.signal);
  } finally {
    detach();
    abort.abort();
  }
}

async function readIncomingKnockStream(transport: DoorTransport, signal?: AbortSignal): Promise<DoorStream> {
  const incoming = transport.incomingBidirectionalStreams.getReader();
  const detach = attachAbort(signal, () => swallowPromise(incoming.cancel()));
  let stream: DoorStream | undefined;
  try {
    checkAborted(signal);
    stream = (await incoming.read()).value;
  } finally {
    detach();
    safeReleaseLock(incoming);
  }
  if (stream === undefined) throw new DoorError('stream');
  return stream;
}

async function readPinnedChallenge(reader: FrameReader, pins: readonly Bytes[]) {
  const challenge = decodeChallenge((await reader.frame(FRAME_MAX)) ?? new Uint8Array(0));
  if (challenge === null) throw new DoorError('bad-challenge');
  // The door must be one this browser pinned: nothing is signed for any other.
  if (!pins.some((pin) => sameBytes(pin, challenge.fingerprint))) throw new DoorError('unpinned-door');
  return challenge;
}

async function signDoorStatement(
  keys: CryptoKeyPair,
  passkey: DoorPasskey | null,
  statement: Bytes,
  signal?: AbortSignal,
): Promise<Bytes> {
  if (passkey !== null) return assertion(passkey, statement, signal);
  return new Uint8Array(await crypto.subtle.sign(ED25519, keys.privateKey, statement));
}

async function buildKnockAnswer(
  reader: FrameReader,
  keys: CryptoKeyPair,
  alpn: string,
  pins: readonly Bytes[],
  passkey: DoorPasskey | null,
  signal?: AbortSignal,
): Promise<Bytes> {
  const challenge = await readPinnedChallenge(reader, pins);
  const peer = passkey === null ? await publicKey(keys) : await sha256(passkey.point);
  const proof = await signDoorStatement(keys, passkey, doorStatement(challenge, peer, alpn, ''), signal);
  const answer = encodeAnswer({ peer, alpn, service: '', proof, webauthn: passkey !== null });
  if (answer === null) throw new DoorError('bad-answer');
  return answer;
}

async function readKnockVerdict(reader: FrameReader): Promise<void> {
  const verdict = decodeVerdict((await reader.frame(FRAME_MAX)) ?? new Uint8Array(0));
  if (verdict === null) throw new DoorError('bad-verdict');
  if (!verdict.admitted) throw new DoorError(verdict.reason, verdict.code);
}

/**
 * The door hello on a fresh transport: prove this browser's key for `alpn`, or its passkey when it was
 * paired with one. Resolves when admitted.
 */
async function knock(
  transport: DoorTransport,
  keys: CryptoKeyPair,
  alpn: string,
  pins: readonly Bytes[],
  passkey: DoorPasskey | null,
  signal?: AbortSignal,
): Promise<void> {
  const stream = await readIncomingKnockStream(transport, signal);
  const reader = new FrameReader(stream.readable);
  const writer = quietly(stream.writable.getWriter());
  const detach = attachAbort(signal, () => {
    reader.cancel();
    releaseWriter(writer, 'abort');
  });
  let succeeded = false;
  try {
    checkAborted(signal);
    const answer = await buildKnockAnswer(reader, keys, alpn, pins, passkey, signal);
    checkAborted(signal);
    await writer.write(frameLen32(answer));
    await readKnockVerdict(reader);
    succeeded = true;
  } finally {
    detach();
    reader.cancel();
    releaseWriter(writer, succeeded ? 'close' : 'abort');
  }
}

async function admitDialed(
  dialed: Dialed,
  keys: CryptoKeyPair,
  alpn: string,
  options: DoorOptions,
  passkey: DoorPasskey | null,
): Promise<Dialed> {
  const knockAbort = new AbortController();
  const detach = attachAbort(options.signal, () => knockAbort.abort());
  try {
    checkAborted(options.signal);
    // The door must name a certificate this connection could have been shown. A passkey's hello waits for a person.
    const wait = passkey === null ? HELLO_TIMEOUT_MS : PERSON_WAIT_MS;
    await timeout(knock(dialed.transport, keys, alpn, dialed.pins, passkey, knockAbort.signal), wait, 'hello-timeout', options.signal);
    checkAborted(options.signal);
    // a way has won only once the door's hello was answered on it.
    if (options.remember === true) await keepWay({ relayed: dialed.relayed, via: dialed.via, host: dialed.host });
    checkAborted(options.signal);
    return dialed;
  } catch (err) {
    knockAbort.abort();
    dialed.transport.close();
    throw err;
  } finally {
    detach();
  }
}

async function open(target: Target, alpn: string, options: DoorOptions, passkey: DoorPasskey | null): Promise<Dialed> {
  checkAborted(options.signal);
  const valid = validPins(target.pins, Math.floor(Date.now() / 1000));
  const keys = await keyPair();
  checkAborted(options.signal);
  const dialed = await dial(target, valid, options);
  return admitDialed(dialed, keys, alpn, options, passkey);
}

function checkPairLive(settled: boolean, signal?: AbortSignal): void {
  if (settled || isAborted(signal)) throw new DoorError('aborted');
}

function decodePairReply(rawReply: Bytes): string {
  let reply: string;
  try {
    reply = UTF8_DECODER.decode(rawReply).trim();
  } catch (err) {
    throw new DoorError('bad-reply', null, err);
  }
  if (!reply.startsWith('ok ')) throw new DoorError(reply.startsWith('no ') ? reply.slice(3) : 'bad-reply');
  return reply.slice(3);
}

async function writeAndReadPair(
  writer: WritableStreamDefaultWriter<Uint8Array>,
  reader: FrameReader,
  token: Bytes,
  block: Bytes,
  isLive: () => void,
  markClosed: () => void,
): Promise<Bytes> {
  await writer.write(token);
  isLive();
  if (block.length > 0) {
    await writer.write(block);
    isLive();
  }
  await writer.close();
  markClosed();
  isLive();
  return reader.rest(256);
}

function cleanupPairWriter(writer: WritableStreamDefaultWriter<Uint8Array> | null, writerClosed: boolean): void {
  if (writer === null) return;
  if (writerClosed) safeReleaseLock(writer);
  else releaseWriter(writer, 'abort');
}

async function exchangePair(transport: DoorTransport, token: Bytes, block: Bytes, signal?: AbortSignal): Promise<string> {
  let pairReader: FrameReader | null = null;
  let pairWriter: WritableStreamDefaultWriter<Uint8Array> | null = null;
  let writerClosed = false;
  let settled = false;
  const isLive = () => checkPairLive(settled, signal);
  const markClosed = () => {
    writerClosed = true;
  };
  try {
    checkAborted(signal);
    const stream = await timeout(transport.createBidirectionalStream(), HELLO_TIMEOUT_MS, 'pair-timeout', signal);
    checkAborted(signal);
    pairWriter = quietly(stream.writable.getWriter());
    pairReader = new FrameReader(stream.readable);
    const rawReply = await timeout(writeAndReadPair(pairWriter, pairReader, token, block, isLive, markClosed), HELLO_TIMEOUT_MS, 'pair-timeout', signal);
    checkAborted(signal);
    return decodePairReply(rawReply);
  } finally {
    settled = true;
    pairReader?.cancel();
    cleanupPairWriter(pairWriter, writerClosed);
    transport.close({ closeCode: 0, reason: '' });
  }
}

async function parseAndVerifyLink(fragment: string, signal?: AbortSignal): Promise<DoorLink> {
  checkAborted(signal);
  const link = parseDoorLink(fragment);
  if (link === null) throw new DoorError('bad-link');
  if (!(await linkVouched(link))) throw new DoorError('unsigned-link');
  checkAborted(signal);
  return link;
}

async function refreshExistingPairing(have: DoorRecord, link: DoorLink): Promise<DoorRecord> {
  if (!sameBytes(have.pins.gateway, link.pins.gateway)) throw new DoorError('another-gateway');
  // Already paired with this gateway: the link's signed pins and its hosts replace the kept ones. Its
  // invitation, if it has one, is left unspent for the browser it was meant for.
  const record = { label: have.label, pins: link.pins, hosts: link.hosts, rtcPort: link.rtcPort, passkey: have.passkey, relay: link.relay };
  await keep('record', record);
  return record;
}

async function preparePasskeyBlock(link: DoorLink, signal?: AbortSignal): Promise<{ passkey: DoorPasskey | null; block: Bytes }> {
  const passkey = link.passkey === null ? null : await makePasskey(link.pins, link.passkey, signal);
  checkAborted(signal);
  const block = passkey === null ? new Uint8Array(0) : encodePasskeyBlock(passkey.point, passkey.credentialId);
  if (block === null) throw new DoorError('passkey-key');
  return { passkey, block };
}

/**
 * Take a door link. A link with an invitation pairs this browser (refused `key-storage` when the browser will not
 * keep its key); a link without one refreshes a paired browser's
 * pins and hosts. Returns the record now kept. Refused with a word: `bad-link`, `unsigned-link`,
 * `another-gateway` (this browser is paired with a different one), `not-paired` (a link with no invitation, here),
 * or the gateway's own refusal (`unknown`, `expired`, `already-paired`).
 *
 * a link whose invitation is for a passkey makes one first (the browser asks the person, so call this from a
 * click), then pairs it. Nothing is spent when the passkey is not made: the same link may be taken again.
 */
export async function takeDoorLink(fragment: string, options: DoorOptions = {}): Promise<DoorRecord> {
  const link = await parseAndVerifyLink(fragment, options.signal);
  const have = await doorRecord();
  checkAborted(options.signal);
  if (have !== null) return refreshExistingPairing(have, link);
  if (link.token === null) throw new DoorError('not-paired');
  const { passkey, block } = await preparePasskeyBlock(link, options.signal);
  // The pairing session is opened by this page's own key either way; with a passkey, that key only carries it.
  // Defer persisting the winning way until pairing and record storage both succeed (avoid partial pairing state).
  const dialed = await open(link, 'pair', { ...options, remember: false }, null);
  const label = await exchangePair(dialed.transport, link.token, block, options.signal);
  checkAborted(options.signal);
  const record = { label, pins: link.pins, hosts: link.hosts, rtcPort: link.rtcPort, passkey, relay: link.relay };
  await keep('record', record);
  if (options.remember === true) await keepWay({ relayed: dialed.relayed, via: dialed.via, host: dialed.host });
  return record;
}

/**: whether `fragment` is a link whose invitation is for a passkey, so a page asks before it takes it. */
export function doorLinkAsksPasskey(fragment: string): boolean {
  const link = parseDoorLink(fragment);
  return link !== null && link.passkey !== null;
}

/** The helper's accept of a voice hello (docs/contracts/reach-voice.v1.md). */
export interface VoiceAccept {
  media: 'datagram' | 'stream';
  epoch: number;
  uplinkKbps: number;
  replyKbps: number;
}

function clampEpoch(epoch: number): number {
  return Number.isInteger(epoch) && epoch >= 0 ? epoch & 0xffff : 0;
}

/** The reply epoch after a protocol 5 frame of `type`: it moves on `turn_started` and `audio_reset`. */
export function replyEpochAfter(type: unknown, epoch: number): number {
  const base = clampEpoch(epoch);
  return type === 'turn_started' || type === 'audio_reset' ? (base + 1) & 0xffff : base;
}

/** What a voice session hands its owner. */
export interface DoorVoiceHandlers {
  /** One protocol 5 JSON frame from the gateway, as text. */
  onControl?: (text: string) => void;
  /** One fresh reply frame: its header and its Opus packet. A frame of an older epoch never arrives here. */
  onReply?: (header: MediaHeader, packet: Bytes) => void;
}

interface DecodedControlFrame {
  readonly text: string;
  readonly type: unknown;
  readonly forward: boolean;
}

function shouldForwardControl(parsed: unknown, type: unknown): boolean {
  if (type !== undefined) return true;
  return !(isPlainObject(parsed) && Object.hasOwn(parsed, 'voice'));
}

function decodeControlFrame(frame: Bytes): DecodedControlFrame {
  const text = UTF8_DECODER.decode(frame);
  const parsed: unknown = JSON.parse(text);
  const type = isPlainObject(parsed) ? ownProp(parsed, 'type') : undefined;
  return { text, type, forward: shouldForwardControl(parsed, type) };
}

function isControlProtocolError(err: unknown): boolean {
  return err instanceof SyntaxError || err instanceof TypeError || err instanceof DoorError;
}

function invokeControlHandler(handlers: DoorVoiceHandlers, text: string): void {
  try {
    handlers.onControl?.(text);
  } catch {
    // REASON: isolate throwing owner callback so background control pump never triggers an unhandled rejection.
  }
}

function invokeReplyHandler(handlers: DoorVoiceHandlers, header: MediaHeader, packet: Bytes): void {
  try {
    handlers.onReply?.(header, packet);
  } catch {
    // REASON: isolate throwing owner callback so background datagram pump never triggers an unhandled rejection.
  }
}

function parseVoiceHelloAnswer(rawAnswer: Bytes | null): VoiceAccept {
  const answer: unknown = JSON.parse(UTF8_DECODER.decode(rawAnswer ?? new Uint8Array(0)));
  const accept = voiceAccept(answer);
  if (accept === null) throw new DoorError(refusalWord(answer));
  return accept;
}

function buildVoiceHelloBytes(maxDatagramSize: number): Bytes {
  const hello = {
    v: 1,
    codecs: ['opus'],
    frame_ms: [20, 10],
    rate_hz: 24000,
    channels: 1,
    reference_channel: false,
    max_datagram: maxDatagramSize,
  };
  return frameLen32(UTF8_ENCODER.encode(JSON.stringify(hello)));
}

async function exchangeVoiceHello(
  control: WritableStreamDefaultWriter<Uint8Array>,
  reader: FrameReader,
  maxDatagramSize: number,
  signal?: AbortSignal,
): Promise<VoiceAccept> {
  const rawAnswer = await timeout(
    (async () => {
      await control.write(buildVoiceHelloBytes(maxDatagramSize));
      return reader.frame(CONTROL_MAX);
    })(),
    VOICE_HELLO_TIMEOUT_MS,
    'hello-timeout',
    signal,
  );
  checkAborted(signal);
  return parseVoiceHelloAnswer(rawAnswer);
}

interface VoiceStreams {
  control: WritableStreamDefaultWriter<Uint8Array>;
  datagrams: WritableStreamDefaultWriter<Uint8Array>;
  reader: FrameReader;
  accept: VoiceAccept;
}

async function openVoiceStreams(transport: DoorTransport, signal?: AbortSignal): Promise<VoiceStreams> {
  let datagrams: WritableStreamDefaultWriter<Uint8Array> | null = null;
  let control: WritableStreamDefaultWriter<Uint8Array> | null = null;
  let reader: FrameReader | null = null;
  try {
    checkAborted(signal);
    // Before the hello: a browser that cannot send a datagram here is told so, and the helper is not asked.
    datagrams = datagramWriter(transport.datagrams);
    if (datagrams === null) throw new DoorError('datagrams');
    quietly(datagrams);
    const stream = await timeout(transport.createBidirectionalStream(), VOICE_HELLO_TIMEOUT_MS, 'hello-timeout', signal);
    control = quietly(stream.writable.getWriter());
    reader = new FrameReader(stream.readable);
    const accept = await exchangeVoiceHello(control, reader, transport.datagrams.maxDatagramSize, signal);
    return { control, datagrams, reader, accept };
  } catch (err) {
    reader?.cancel();
    releaseWriter(control, 'abort');
    releaseWriter(datagrams, 'abort');
    transport.close();
    throw err instanceof DoorError ? err : new DoorError('voice-hello', null, err);
  }
}

/** One `vulpine/voice/1` session through the door. */
export class DoorVoice {
  private readonly fence = new ReplyFence();
  private replyEpoch: number;
  private closedState = false;
  private transportClosed = false;
  private controlReader: FrameReader | null = null;
  private datagramReader: ReadableStreamDefaultReader<Uint8Array> | null = null;

  private constructor(
    private readonly transport: DoorTransport,
    private readonly control: WritableStreamDefaultWriter<Uint8Array>,
    private readonly datagrams: WritableStreamDefaultWriter<Uint8Array>,
    readonly accept: VoiceAccept,
    /** Which door this session came in by. */
    readonly via: DoorVia,
    /**: the session goes through the relay door. */
    readonly relayed: boolean,
  ) {
    this.replyEpoch = accept.epoch;
    this.fence.advance(accept.epoch);
    void this.transport.closed.then(
      () => this.teardown(null),
      () => {
        // REASON: transport.closed rejection triggers voice teardown; the caller reads the error via `voice.closed`.
        this.teardown(null);
      },
    );
  }

  /** Open a voice session for the paired gateway. Refused with the door's or the helper's word. */
  static async open(handlers: DoorVoiceHandlers = {}, options: DoorOptions = {}): Promise<DoorVoice> {
    checkAborted(options.signal);
    const record = await doorRecord();
    checkAborted(options.signal);
    if (record === null) throw new DoorError('not-paired');
    const { transport, via, relayed } = await open(record, 'voice', options, record.passkey);
    const { control, datagrams, reader, accept } = await openVoiceStreams(transport, options.signal);
    const voice = new DoorVoice(transport, control, datagrams, accept, via, relayed);
    void voice.readControl(reader, handlers);
    void voice.readDatagrams(handlers);
    return voice;
  }

  /** How many reply frames were dropped for being of an older epoch. */
  get staleReplies(): number {
    return this.fence.stale;
  }

  /** Send one protocol 5 JSON frame to the gateway. */
  async sendControl(text: string): Promise<void> {
    if (this.closedState) throw new DoorError('closed');
    const bytes = UTF8_ENCODER.encode(text);
    if (bytes.length > CONTROL_MAX) throw new DoorError('frame-too-large');
    await this.control.write(frameLen32(bytes));
  }

  /** Send one media frame (a mic frame from `encodeMediaFrame`) as a datagram. */
  async sendMedia(frame: Uint8Array): Promise<void> {
    if (this.closedState) throw new DoorError('closed');
    await this.datagrams.write(frame);
  }

  /** How the session ended: the close code and the reason's word. */
  get closed(): Promise<{ code: number | null; reason: string }> {
    return this.transport.closed.then(
      (info) => ({ code: info.closeCode ?? null, reason: info.reason ?? '' }),
      // No close code came: the connection dropped (`lost`), or the browser failed some other way.
      (err: unknown) => ({ code: null, reason: sessionOver(err) ? 'lost' : 'failed' }),
    );
  }

  close(): void {
    this.teardown({ closeCode: 0, reason: 'done' });
  }

  private closeTransportOnce(closeTransport: { closeCode: number; reason: string } | null): void {
    if (closeTransport !== null && !this.transportClosed) {
      this.transportClosed = true;
      this.transport.close(closeTransport);
    } else if (closeTransport === null) {
      this.transportClosed = true;
    }
  }

  private cancelReaders(): void {
    const ctrlReader = this.controlReader;
    this.controlReader = null;
    ctrlReader?.cancel();
    const dgramReader = this.datagramReader;
    this.datagramReader = null;
    if (dgramReader !== null) swallowPromise(dgramReader.cancel());
  }

  private teardown(closeTransport: { closeCode: number; reason: string } | null): void {
    const firstClose = !this.closedState;
    this.closedState = true;
    this.closeTransportOnce(closeTransport);
    this.cancelReaders();
    if (firstClose) {
      releaseWriter(this.control, 'abort');
      releaseWriter(this.datagrams, 'abort');
    }
  }

  private processControlFrame(frame: Bytes, handlers: DoorVoiceHandlers): void {
    const decoded = decodeControlFrame(frame);
    // The epoch moves before the owner sees the frame, so a frame of the cut reply that raced it is dropped.
    this.replyEpoch = replyEpochAfter(decoded.type, this.replyEpoch);
    this.fence.advance(this.replyEpoch);
    // A frame with no `type` and a `voice` member is the voice layer's own and is never the owner's.
    if (!this.closedState && decoded.forward) invokeControlHandler(handlers, decoded.text);
  }

  private handleControlReadError(err: unknown): void {
    if (this.closedState) return;
    // A control frame that is not valid UTF-8/JSON, is cut short or is over the cap ends the session, as the contract says.
    if (isControlProtocolError(err) || !sessionOver(err)) this.teardown({ closeCode: 1, reason: 'control' });
    else this.teardown(null);
  }

  private async pumpControlFrames(reader: FrameReader, handlers: DoorVoiceHandlers): Promise<void> {
    for (let frame = await reader.frame(CONTROL_MAX); frame !== null; frame = await reader.frame(CONTROL_MAX)) {
      if (this.closedState) break;
      this.processControlFrame(frame, handlers);
    }
    if (!this.closedState) this.teardown({ closeCode: 0, reason: 'done' });
  }

  private async readControl(reader: FrameReader, handlers: DoorVoiceHandlers): Promise<void> {
    this.controlReader = reader;
    try {
      await this.pumpControlFrames(reader, handlers);
    } catch (err) {
      this.handleControlReadError(err);
    } finally {
      if (this.controlReader === reader) this.controlReader = null;
    }
  }

  private isAdmittedReply(frame: ReturnType<typeof decodeMediaFrame>): frame is NonNullable<ReturnType<typeof decodeMediaFrame>> {
    return frame !== null && frame.header.kind === MEDIA_KIND_REPLY && this.fence.admit(frame.header.epoch);
  }

  private processDatagram(packet: Uint8Array, handlers: DoorVoiceHandlers): void {
    const frame = decodeMediaFrame(packet);
    if (!this.isAdmittedReply(frame) || this.closedState) return;
    invokeReplyHandler(handlers, frame.header, frame.packet);
  }

  private handleDatagramReadError(err: unknown): void {
    if (this.closedState) return;
    if (sessionOver(err)) this.teardown(null);
    else this.teardown({ closeCode: 1, reason: 'datagram' });
  }

  private async pumpDatagrams(reader: ReadableStreamDefaultReader<Uint8Array>, handlers: DoorVoiceHandlers): Promise<void> {
    for (let next = await reader.read(); !next.done; next = await reader.read()) {
      if (this.closedState) break;
      this.processDatagram(next.value, handlers);
    }
  }

  private async readDatagrams(handlers: DoorVoiceHandlers): Promise<void> {
    const reader = this.transport.datagrams.readable.getReader();
    this.datagramReader = reader;
    try {
      await this.pumpDatagrams(reader, handlers);
    } catch (err) {
      this.handleDatagramReadError(err);
    } finally {
      if (this.datagramReader === reader) this.datagramReader = null;
      safeReleaseLock(reader);
    }
  }
}

function inRange(value: number, min: number, max: number): boolean {
  return value >= min && value <= max;
}

function parseEpoch(value: unknown): number {
  if (typeof value !== 'number' || !Number.isInteger(value)) return 0;
  return inRange(value, 0, 0xffff) ? value : 0;
}

function parseKbps(value: unknown): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return 0;
  return inRange(value, 0, 512) ? value : 0;
}

function voiceAccept(answer: unknown): VoiceAccept | null {
  if (!isPlainObject(answer) || ownProp(answer, `${'cod'}ec`) !== 'opus') return null;
  const media = ownProp(answer, 'media') === 'stream' ? 'stream' : 'datagram';
  return {
    media,
    epoch: parseEpoch(ownProp(answer, 'epoch')),
    uplinkKbps: parseKbps(ownProp(answer, 'uplink_kbps')),
    replyKbps: parseKbps(ownProp(answer, 'reply_kbps')),
  };
}

function refusalWord(answer: unknown): string {
  const word = isPlainObject(answer) ? ownProp(answer, 'refuse') : undefined;
  return typeof word === 'string' && /^[a-z-]{1,32}$/.test(word) ? `refused-${word}` : 'voice-hello';
}

/** The gateway's key as its paired devices list shows it: the first eight hex characters. */
export function gatewayTag(pins: DoorPins): string {
  return hex(pins.gateway.subarray(0, 4));
}
