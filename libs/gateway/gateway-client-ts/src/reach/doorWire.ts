/**
 * The bytes a browser exchanges with a reach door. The contract is
 * docs/contracts/reach-door.v1.md; the Rust side is `reach_core::door` and `reach_core::door_link`, and the two are
 * held together by shared vectors (tests/reachDoorWire.test.ts) and by a real browser dialing a real door
 * (the web frontend/ probe).
 *
 * Pure functions over bytes: no network, no WebCrypto, nothing of the DOM. Plain TypeScript: does not
 * accept Effect's bundle cost for browser-clean `packages/`.
 */

import { isPlainObject, ownProp } from '#textBoundary';

/** Bytes this module made itself, so they are backed by a plain ArrayBuffer (what WebCrypto and streams take). */
export type Bytes = Uint8Array<ArrayBuffer>;

const DOOR_VERSION = 1;
/** The path of a door's WebTransport URL. */
export const DOOR_PATH = '/reach/1';
/** The proof kinds this client sends: an Ed25519 signature over the statement, or a WebAuthn assertion. */
const PROOF_ED25519 = 1;
const PROOF_WEBAUTHN = 2;
const NONCE_BYTES = 32;
const FINGERPRINT_BYTES = 32;
const KEY_BYTES = 32;
const WORD_MAX = 64;
const PINS_MAX = 4;
const HOSTS_MAX = 8;
const TOKEN_BYTES = 32;
const DOMAIN = 'vulpine-reach-door-v1\0';
const PINS_DOMAIN = 'vulpine-reach-door-pins-v1\0';

const ascii = new TextEncoder();

export function hex(bytes: Uint8Array): string {
  let out = '';
  for (const byte of bytes) out += byte.toString(16).padStart(2, '0');
  return out;
}

function isHexString(text: unknown): text is string {
  return typeof text === 'string' && text.length % 2 === 0 && /^[0-9a-fA-F]*$/.test(text);
}

/** Hex of any even length; null for anything else. */
export function unhex(text: string): Bytes | null {
  if (!isHexString(text)) return null;
  const out = new Uint8Array(text.length / 2);
  for (let i = 0; i < out.length; i += 1) out[i] = Number.parseInt(text.slice(i * 2, i * 2 + 2), 16);
  return out;
}

function concat(parts: readonly Uint8Array[]): Bytes {
  const out = new Uint8Array(parts.reduce((total, part) => total + part.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

function isSizedBytes(value: unknown, length: number): value is Uint8Array {
  return value instanceof Uint8Array && value.length === length;
}

function isBoundedBytes(value: unknown, least: number, most: number): value is Uint8Array {
  return value instanceof Uint8Array && value.length >= least && value.length <= most;
}

function isValidPort(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 0xffff;
}

function isNonNegativeSafeInt(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}

function isU32(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 0xffff_ffff;
}

/** A word on the wire: printable ASCII with no space, at most 64 bytes. */
function wordOk(word: unknown): word is string {
  return typeof word === 'string' && word.length <= WORD_MAX && /^[\x21-\x7e]*$/.test(word);
}

function word(text: string): Bytes {
  return concat([Uint8Array.of(text.length), ascii.encode(text)]);
}

/** What a door sends first. */
interface DoorChallenge {
  nonce: Bytes;
  /** The SHA-256 of the certificate the door serves. */
  fingerprint: Bytes;
}

export function decodeChallenge(frame: Uint8Array): DoorChallenge | null {
  if (!isSizedBytes(frame, 1 + NONCE_BYTES + FINGERPRINT_BYTES) || frame[0] !== DOOR_VERSION) return null;
  return { nonce: frame.slice(1, 1 + NONCE_BYTES), fingerprint: frame.slice(1 + NONCE_BYTES) };
}

/** The bytes a proof covers: the domain line, the nonce, the fingerprint, the client's key and the two words. */
export function doorStatement(challenge: DoorChallenge, peer: Uint8Array, alpn: string, service: string): Bytes {
  return concat([ascii.encode(DOMAIN), challenge.nonce, challenge.fingerprint, peer, word(alpn), word(service)]);
}

function parseAnswerWords(alpn: unknown, service: unknown): { alpn: string; service: string } | null {
  if (!wordOk(alpn) || alpn.length === 0 || !wordOk(service)) return null;
  return { alpn, service };
}

function parseAnswerBytes(peer: unknown, proof: unknown): { peer: Uint8Array; proof: Uint8Array } | null {
  if (!isSizedBytes(peer, KEY_BYTES) || !isBoundedBytes(proof, 0, 0xffff)) return null;
  return { peer, proof };
}

function parseAnswerCore(answer: object): { peer: Uint8Array; proof: Uint8Array; alpn: string; service: string } | null {
  const bytes = parseAnswerBytes(ownProp(answer, 'peer'), ownProp(answer, 'proof'));
  const words = parseAnswerWords(ownProp(answer, 'alpn'), ownProp(answer, 'service'));
  return bytes === null || words === null ? null : { ...bytes, ...words };
}

function parseAnswerParts(answer: unknown): { peer: Uint8Array; proof: Uint8Array; alpn: string; service: string; kind: number } | null {
  if (!isPlainObject(answer)) return null;
  const core = parseAnswerCore(answer);
  if (core === null) return null;
  return { ...core, kind: ownProp(answer, 'webauthn') === true ? PROOF_WEBAUTHN : PROOF_ED25519 };
}

/**
 * The client's answer; null when a word or the proof is not what a frame may carry. `webauthn`: the proof is a
 * passkey's assertion (`encodeAssertion`) and `peer` is the SHA-256 of the passkey's public key.
 */
export function encodeAnswer(answer: { peer: Uint8Array; alpn: string; service: string; proof: Uint8Array; webauthn?: boolean }): Bytes | null {
  const parts = parseAnswerParts(answer);
  if (parts === null) return null;
  return concat([
    Uint8Array.of(DOOR_VERSION),
    parts.peer,
    Uint8Array.of(parts.kind),
    word(parts.alpn),
    word(parts.service),
    len16(parts.proof.length),
    parts.proof,
  ]);
}

// a passkey's bytes, as `reach_core::passkey` reads them.

/** An uncompressed P-256 point: 4, then X and Y. */
const POINT_BYTES = 65;
/** Everything before the point in a P-256 SubjectPublicKeyInfo, which is what `getPublicKey()` returns. */
const SPKI_HEAD = Uint8Array.of(
  0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
);
const CREDENTIAL_ID_MAX = 1023;

function pointOk(point: unknown): point is Uint8Array {
  return isSizedBytes(point, POINT_BYTES) && point[0] === 4;
}

const len16 = (length: number) => Uint8Array.of(length >> 8, length & 0xff);

/** The point inside a P-256 public key as a browser hands it over; null for any other bytes. */
export function pointOfSpki(spki: Uint8Array): Bytes | null {
  if (!isSizedBytes(spki, SPKI_HEAD.length + POINT_BYTES) || !SPKI_HEAD.every((byte, at) => byte === spki[at])) return null;
  const point = spki.slice(SPKI_HEAD.length);
  return pointOk(point) ? point : null;
}

/** A passkey in the pairing message, after the invitation's token; null when it is not one a gateway takes. */
export function encodePasskeyBlock(point: Uint8Array, credentialId: Uint8Array): Bytes | null {
  if (!pointOk(point) || !isBoundedBytes(credentialId, 1, CREDENTIAL_ID_MAX)) return null;
  return concat([Uint8Array.of(3), SPKI_HEAD, point, len16(credentialId.length), credentialId]);
}

function parseAssertionCore(assertion: object): { point: Uint8Array; authData: Uint8Array } | null {
  const point = ownProp(assertion, 'point');
  const authData = ownProp(assertion, 'authData');
  if (!pointOk(point) || !isBoundedBytes(authData, 37, 512)) return null;
  return { point, authData };
}

function parseAssertionPayload(assertion: object): { clientData: Uint8Array; signature: Uint8Array } | null {
  const clientData = ownProp(assertion, 'clientData');
  const signature = ownProp(assertion, 'signature');
  if (!isBoundedBytes(clientData, 1, 1024) || !isBoundedBytes(signature, 8, 72)) return null;
  return { clientData, signature };
}

/** A passkey's assertion as the door hello carries it (proof kind 2); null when a part is outside its bounds. */
export function encodeAssertion(assertion: { point: Uint8Array; authData: Uint8Array; clientData: Uint8Array; signature: Uint8Array }): Bytes | null {
  if (!isPlainObject(assertion)) return null;
  const core = parseAssertionCore(assertion);
  const payload = parseAssertionPayload(assertion);
  if (core === null || payload === null) return null;
  return concat([
    core.point,
    len16(core.authData.length),
    core.authData,
    len16(payload.clientData.length),
    payload.clientData,
    Uint8Array.of(payload.signature.length),
    payload.signature,
  ]);
}

/** What the door decided. `code` is a reach close code; `reason` is one word. */
interface DoorVerdict {
  admitted: boolean;
  code: number;
  reason: string;
}

function verdictHeaderOk(frame: unknown): frame is Uint8Array {
  return frame instanceof Uint8Array && frame.length >= 7 && frame[0] === DOOR_VERSION && frame[1]! <= 1;
}

export function decodeVerdict(frame: Uint8Array): DoorVerdict | null {
  if (!verdictHeaderOk(frame) || frame.length !== 7 + frame[6]!) return null;
  const reason = String.fromCharCode(...frame.subarray(7));
  if (!wordOk(reason)) return null;
  const code = new DataView(frame.buffer, frame.byteOffset + 2, 4).getUint32(0);
  return { admitted: frame[1] === 1, code, reason };
}

/** One certificate a door serves or will serve next. */
interface DoorPin {
  sha256: Bytes;
  /** When the certificate stops being valid, unix seconds. */
  notAfter: number;
}

/** The certificates a gateway's door serves. */
export interface DoorPins {
  gateway: Bytes;
  port: number;
  pins: DoorPin[];
}

function encodePinRow(pin: unknown): Bytes | null {
  if (!isPlainObject(pin)) return null;
  const sha256 = ownProp(pin, 'sha256');
  const notAfter = ownProp(pin, 'notAfter');
  if (!isSizedBytes(sha256, FINGERPRINT_BYTES) || !isNonNegativeSafeInt(notAfter)) return null;
  const row = new Uint8Array(FINGERPRINT_BYTES + 8);
  row.set(sha256);
  new DataView(row.buffer).setBigUint64(FINGERPRINT_BYTES, BigInt(notAfter));
  return row;
}

function isBoundedPinList(list: unknown): list is readonly unknown[] {
  return Array.isArray(list) && list.length > 0 && list.length <= PINS_MAX;
}

function readOwnPinRow(list: readonly unknown[], index: number): Bytes | null {
  return Object.hasOwn(list, index) ? encodePinRow(list[index]) : null;
}

function encodePinRows(list: unknown): Bytes[] | null {
  if (!isBoundedPinList(list)) return null;
  const rows: Bytes[] = [];
  for (let i = 0; i < list.length; i += 1) {
    const row = readOwnPinRow(list, i);
    if (row === null) return null;
    rows.push(row);
  }
  return rows;
}

function parsePinHeader(pins: object): { gateway: Uint8Array; port: number } | null {
  const gateway = ownProp(pins, 'gateway');
  const port = ownProp(pins, 'port');
  if (!isSizedBytes(gateway, KEY_BYTES) || !isValidPort(port)) return null;
  return { gateway, port };
}

function parsePinsBundle(pins: object): { gateway: Uint8Array; port: number; rows: Bytes[] } | null {
  const header = parsePinHeader(pins);
  if (header === null) return null;
  const rows = encodePinRows(ownProp(pins, 'pins'));
  return rows === null ? null : { ...header, rows };
}

/** The bytes the gateway's key signs for a pins list; null when the list is empty or too long. */
export function pinsStatement(pins: DoorPins): Bytes | null {
  const bundle = isPlainObject(pins) ? parsePinsBundle(pins) : null;
  if (bundle === null) return null;
  return concat([
    ascii.encode(PINS_DOMAIN),
    bundle.gateway,
    len16(bundle.port),
    Uint8Array.of(bundle.rows.length),
    ...bundle.rows,
  ]);
}

function isFreshNotAfter(value: unknown, nowSeconds: number): boolean {
  return typeof value === 'number' && Number.isFinite(value) && value > nowSeconds;
}

function validPinHash(pin: unknown, nowSeconds: number): Bytes | null {
  if (!isPlainObject(pin) || !isFreshNotAfter(ownProp(pin, 'notAfter'), nowSeconds)) return null;
  const sha256 = ownProp(pin, 'sha256');
  return isSizedBytes(sha256, FINGERPRINT_BYTES) ? Uint8Array.from(sha256) : null;
}

function readValidPinAt(list: readonly unknown[], index: number, nowSeconds: number): Bytes | null {
  return Object.hasOwn(list, index) ? validPinHash(list[index], nowSeconds) : null;
}

function isNonNegativeFinite(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value) && value >= 0;
}

function rawPinList(pins: unknown, nowSeconds: number): readonly unknown[] | null {
  if (!isNonNegativeFinite(nowSeconds) || !isPlainObject(pins)) return null;
  const list = ownProp(pins, 'pins');
  return Array.isArray(list) ? list : null;
}

/** The hashes whose certificate is still valid at `nowSeconds`: what a client pins. */
export function validPins(pins: DoorPins, nowSeconds: number): Bytes[] {
  const rawList = rawPinList(pins, nowSeconds);
  if (rawList === null) return [];
  const out: Bytes[] = [];
  for (let i = 0; i < rawList.length; i += 1) {
    const hash = readValidPinAt(rawList, i, nowSeconds);
    if (hash !== null) out.push(hash);
  }
  return out;
}

/** What a browser is handed in a page URL's fragment. Nothing in it is trusted until its signature is checked. */
export interface DoorLink {
  pins: DoorPins;
  /** The gateway's Ed25519 signature over `pinsStatement(pins)`. */
  signature: Bytes;
  /** Where the door is dialed. */
  hosts: string[];
  /** The UDP port of the gateway's WebRTC door, when it serves one. */
  rtcPort: number | null;
  /** A one-use invitation token, when the link pairs. */
  token: Bytes | null;
  /**: the invitation is for a passkey; the value is whether its row asks for user verification. Only with a token. */
  passkey: boolean | null;
  /**: a relay door to dial when the hosts do not answer. */
  relay: DoorRelay | null;
}

/**: a relay door as a link names it: where it is, and its UDP port for each door kind. */
export interface DoorRelay {
  host: string;
  port: number;
  /** The relay's UDP port for WebRTC, when it passes that door too. */
  rtcPort: number | null;
}

const LINK_KEYS: readonly string[] = ['v', 'g', 'p', 'h', 'c', 's', 't', 'w', 'k', 'r'];
const HOST = /^[A-Za-z0-9.:-]{1,253}$/;

function parseRelayPorts(port: string | undefined, rtc: string | undefined): { port: number; rtcPort: number | null } | null {
  const web = linkPort(port);
  const rtcPort = rtc === undefined ? null : linkPort(rtc);
  return web === 0 || rtcPort === 0 ? null : { port: web, rtcPort };
}

function isRelayHost(host: string | undefined, more: string | undefined): host is string {
  return host !== undefined && more === undefined && HOST.test(host);
}

/** `<host>@<port>[@<port>]`; null for anything else. */
function linkRelay(text: string): DoorRelay | null {
  const [host, port, rtc, more] = text.split('@');
  if (!isRelayHost(host, more)) return null;
  const ports = parseRelayPorts(port, rtc);
  return ports === null ? null : { host, ...ports };
}

/** A port as a link writes it: 1 to 65535, no leading zero. 0 for anything else. */
function linkPort(text: string | undefined): number {
  const port = /^[1-9]\d{0,4}$/.test(text ?? '') ? Number(text) : 0;
  return port > 0xffff ? 0 : port;
}

function sized(text: string | undefined, bytes: number): Bytes | null {
  const out = text === undefined ? null : unhex(text);
  return out !== null && out.length === bytes ? out : null;
}

function isLinkFragment(fragment: unknown): fragment is string {
  return typeof fragment === 'string' && fragment.length > 0 && fragment.length <= 4096;
}

function parseLinkPair(pair: string, fields: Map<string, string>): boolean {
  const at = pair.indexOf('=');
  const key = at < 0 ? '' : pair.slice(0, at);
  if (!LINK_KEYS.includes(key) || fields.has(key)) return false;
  fields.set(key, pair.slice(at + 1));
  return true;
}

/** A link's fields by their letter; null for a pair with no `=`, a letter this version does not know, or one named twice. */
function linkFields(fragment: string): Map<string, string> | null {
  if (!isLinkFragment(fragment)) return null;
  const fields = new Map<string, string>();
  for (const pair of fragment.replace(/^#/, '').split('&')) {
    if (!parseLinkPair(pair, fields)) return null;
  }
  return fields;
}

function isPinTimestamp(text: string | undefined): text is string {
  return text !== undefined && /^\d{1,15}$/.test(text);
}

function parsePinEntry(row: string): DoorPin | null {
  const [sha256, notAfter, more] = row.split('.');
  const hash = sized(sha256, FINGERPRINT_BYTES);
  if (hash === null || more !== undefined || !isPinTimestamp(notAfter)) return null;
  return { sha256: hash, notAfter: Number(notAfter) };
}

function collectPinEntries(rows: readonly string[]): DoorPin[] | null {
  const pins: DoorPin[] = [];
  for (const row of rows) {
    const parsed = parsePinEntry(row);
    if (parsed === null) return null;
    pins.push(parsed);
  }
  return pins;
}

/** `<sha256>.<not_after>[,...]`: one to four pins; null for anything else. */
function linkPins(text: string): DoorPin[] | null {
  const rows = text.split(',');
  return rows.length === 0 || rows.length > PINS_MAX ? null : collectPinEntries(rows);
}

/** A field a link may leave out: null when it is absent, `undefined` when it is there and is not what it should be. */
function optional<T>(text: string | undefined, read: (text: string) => T | null): T | null | undefined {
  if (text === undefined) return null;
  return read(text) ?? undefined;
}

function passkeyKindFlag(kind: string): boolean | undefined {
  if (kind === '1') return false;
  return kind === '2' ? true : undefined;
}

function parsePasskeyFlag(kind: string | undefined, token: Bytes | null): boolean | null | undefined {
  if (kind === undefined) return null;
  if (token === null) return undefined;
  return passkeyKindFlag(kind);
}

function readOptionalPort(fields: Map<string, string>): number | null | undefined {
  return optional(fields.get('w'), (text) => linkPort(text) || null);
}

function readOptionalToken(fields: Map<string, string>): Bytes | null | undefined {
  return optional(fields.get('t'), (text) => sized(text, TOKEN_BYTES));
}

function readOptionalRelay(fields: Map<string, string>): DoorRelay | null | undefined {
  return optional(fields.get('r'), linkRelay);
}

function readPortAndToken(fields: Map<string, string>): { rtcPort: number | null; token: Bytes | null } | null {
  const rtcPort = readOptionalPort(fields);
  const token = readOptionalToken(fields);
  return rtcPort === undefined || token === undefined ? null : { rtcPort, token };
}

function readRelayAndPasskey(fields: Map<string, string>, token: Bytes | null): { relay: DoorRelay | null; passkey: boolean | null } | null {
  const relay = readOptionalRelay(fields);
  const passkey = parsePasskeyFlag(fields.get('k'), token);
  return relay === undefined || passkey === undefined ? null : { relay, passkey };
}

/** What a link carries beside its signed pins and hosts; null when one of them is not what it should be. */
function linkExtras(fields: Map<string, string>): Pick<DoorLink, 'rtcPort' | 'token' | 'passkey' | 'relay'> | null {
  const first = readPortAndToken(fields);
  if (first === null) return null;
  const second = readRelayAndPasskey(fields, first.token);
  return second === null ? null : { ...first, ...second };
}

function parseLinkHosts(text: string | undefined): string[] | null {
  if (text === undefined) return null;
  const hosts = text.split(',');
  return hosts.length <= HOSTS_MAX && hosts.every((host) => HOST.test(host)) ? hosts : null;
}

function parseLinkGatewayPort(fields: Map<string, string>): { gateway: Bytes; port: number } | null {
  const gateway = sized(fields.get('g'), KEY_BYTES);
  const port = linkPort(fields.get('p'));
  return gateway === null || port === 0 ? null : { gateway, port };
}

function parseLinkPinsBlock(fields: Map<string, string>): DoorPins | null {
  const head = parseLinkGatewayPort(fields);
  if (head === null) return null;
  const pins = linkPins(fields.get('c') ?? '');
  return pins === null ? null : { ...head, pins };
}

function parseLinkRequired(fields: Map<string, string>): { pins: DoorPins; signature: Bytes; hosts: string[] } | null {
  const pins = parseLinkPinsBlock(fields);
  const signature = sized(fields.get('s'), 64);
  const hosts = parseLinkHosts(fields.get('h'));
  if (pins === null || signature === null || hosts === null) return null;
  return { pins, signature, hosts };
}

function parseDoorLinkFields(fields: Map<string, string>): DoorLink | null {
  const required = parseLinkRequired(fields);
  if (required === null) return null;
  const extras = linkExtras(fields);
  return extras === null ? null : { ...required, ...extras };
}

/**
 * Read a door link's fragment (with or without its `#`). Null for another version, a missing or repeated field, a
 * field this version does not know, or a value that is not what it should be.
 */
export function parseDoorLink(fragment: string): DoorLink | null {
  const fields = linkFields(fragment);
  return fields !== null && fields.get('v') === '1' ? parseDoorLinkFields(fields) : null;
}

/** One `len32` frame: a big-endian u32 length, then the bytes. */
export function frameLen32(body: Uint8Array): Bytes {
  const out = new Uint8Array(4 + body.length);
  new DataView(out.buffer).setUint32(0, body.length);
  out.set(body, 4);
  return out;
}

/*
 * The WebRTC door: what both ends fix in place of signalling, and how streams ride one data channel.
 * The Rust side is `reach_core::door_rtc`, and the vectors in tests/reachDoorWire.test.ts are the ones it asserts.
 */

/** The door's ICE user name fragment and password. Public: they let ICE match a check to the door and prove nothing. */
const RTC_ICE_UFRAG = 'reachdoor';
const RTC_ICE_PWD = 'reachdoorreachdoorreachdoor';
const RTC_SCTP = 5000;
/** The reliable channel: every stream rides it as frames, one frame per message. */
export const RTC_STREAMS = { id: 0, label: 'reach' } as const;
/** The unreliable channel: one datagram per message. */
export const RTC_DATAGRAMS = { id: 1, label: 'reach-datagrams' } as const;
/** The largest datagram: one that travels in a single packet. */
export const RTC_DATAGRAM_MAX = 1024;
/** The most stream bytes one data frame carries. */
export const RTC_CHUNK_MAX = 16 * 1024;
const RTC_REASON_MAX = 120;

/** One message on the reliable channel. */
export type RtcFrame =
  | { kind: 'data'; stream: number; bytes: Bytes }
  | { kind: 'fin'; stream: number }
  | { kind: 'reset'; stream: number; code: number }
  | { kind: 'stop'; stream: number; code: number }
  | { kind: 'close'; code: number; reason: string };

/** A frame's bytes: a kind byte, a four-byte big-endian word, then the rest. */
function rtcFrame(kind: number, word: number, rest: Uint8Array): Bytes {
  const out = new Uint8Array(5 + rest.length);
  out[0] = kind;
  new DataView(out.buffer).setUint32(1, word >>> 0);
  out.set(rest, 5);
  return out;
}

function u32(value: number): Bytes {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, value >>> 0);
  return out;
}

function encodeRtcData(frame: object): Bytes | null {
  const stream = ownProp(frame, 'stream');
  const bytes = ownProp(frame, 'bytes');
  if (!isU32(stream) || !isBoundedBytes(bytes, 0, RTC_CHUNK_MAX)) return null;
  return rtcFrame(0, stream, bytes);
}

function encodeRtcFin(frame: object): Bytes | null {
  const stream = ownProp(frame, 'stream');
  return isU32(stream) ? rtcFrame(1, stream, new Uint8Array(0)) : null;
}

function encodeRtcCodeFrame(kind: number, frame: object): Bytes | null {
  const stream = ownProp(frame, 'stream');
  const code = ownProp(frame, 'code');
  if (!isU32(stream) || !isU32(code)) return null;
  return rtcFrame(kind, stream, u32(code));
}

function encodeRtcClose(frame: object): Bytes | null {
  const code = ownProp(frame, 'code');
  const reason = ownProp(frame, 'reason');
  if (!isU32(code) || typeof reason !== 'string') return null;
  const encoded = ascii.encode(reason);
  return encoded.length > RTC_REASON_MAX ? null : rtcFrame(4, code, encoded);
}

const RTC_ENCODERS = new Map<string, (frame: object) => Bytes | null>([
  ['data', encodeRtcData],
  ['fin', encodeRtcFin],
  ['reset', (frame) => encodeRtcCodeFrame(2, frame)],
  ['stop', (frame) => encodeRtcCodeFrame(3, frame)],
  ['close', encodeRtcClose],
]);

/** The frame as one message; null for data over the chunk cap or a reason that is too long. */
export function encodeRtcFrame(frame: RtcFrame): Bytes | null {
  if (!isPlainObject(frame)) return null;
  const kind = ownProp(frame, 'kind');
  const encoder = typeof kind === 'string' ? RTC_ENCODERS.get(kind) : undefined;
  return encoder === undefined ? null : encoder(frame);
}

function closeFrame(code: number, rest: Bytes): RtcFrame | null {
  if (rest.length > RTC_REASON_MAX) return null;
  try {
    return { kind: 'close', code, reason: new TextDecoder('utf-8', { fatal: true }).decode(rest) };
  } catch (err) {
    // A reason that is not UTF-8 is not a close frame: that is the TypeError a fatal decoder throws.
    if (err instanceof TypeError) return null;
    throw err;
  }
}

function decodeRtcCode(rest: Bytes): number | null {
  return rest.length === 4 ? new DataView(rest.buffer, rest.byteOffset, 4).getUint32(0) : null;
}

function decodeRtcStreamCode(kind: 'reset' | 'stop', stream: number, rest: Bytes): RtcFrame | null {
  const code = decodeRtcCode(rest);
  return code === null ? null : { kind, stream, code };
}

const RTC_DECODERS = new Map<number, (word: number, rest: Bytes) => RtcFrame | null>([
  [0, (stream, rest) => (rest.length > RTC_CHUNK_MAX ? null : { kind: 'data', stream, bytes: rest })],
  [1, (stream, rest) => (rest.length === 0 ? { kind: 'fin', stream } : null)],
  [2, (stream, rest) => decodeRtcStreamCode('reset', stream, rest)],
  [3, (stream, rest) => decodeRtcStreamCode('stop', stream, rest)],
  [4, closeFrame],
]);

/** One message as a frame; null for a kind this version does not know or a frame that is not its kind's shape. */
export function decodeRtcFrame(message: Uint8Array): RtcFrame | null {
  if (!(message instanceof Uint8Array) || message.length < 5) return null;
  const decode = RTC_DECODERS.get(message[0]!);
  if (decode === undefined) return null;
  const word = new DataView(message.buffer, message.byteOffset, message.byteLength).getUint32(1);
  return decode(word, message.slice(5));
}

/** The id of the `n`th stream of its kind opened by one end: who opened it and whether it is one-way are in it. */
export function rtcStreamId(n: number, oneWay: boolean, byDoor: boolean): number {
  return ((n << 2) | (oneWay ? 2 : 0) | (byDoor ? 1 : 0)) >>> 0;
}

function rtcAnswerTokensOk(host: unknown, mid: unknown): boolean {
  return typeof host === 'string' && HOST.test(host) && typeof mid === 'string' && /^[A-Za-z0-9+/_-]{1,32}$/.test(mid);
}

/**
 * The door's session description, as a client builds it: nothing is exchanged, so a client writes the door's
 * answer itself from the door's address and one pinned certificate hash. `mid` is the one the client's own offer
 * named. Null for a host, a port, a hash or a `mid` that is not what a description may carry.
 */
export function rtcDoorAnswer(host: string, port: number, fingerprint: Uint8Array, mid: string): string | null {
  if (!rtcAnswerTokensOk(host, mid) || !isSizedBytes(fingerprint, FINGERPRINT_BYTES) || !isValidPort(port)) return null;
  const hash = [...fingerprint].map((byte) => byte.toString(16).padStart(2, '0').toUpperCase()).join(':');
  return [
    'v=0',
    'o=- 1 1 IN IP4 127.0.0.1',
    's=-',
    't=0 0',
    'a=ice-lite',
    `a=group:BUNDLE ${mid}`,
    `m=application ${port} UDP/DTLS/SCTP webrtc-datachannel`,
    'c=IN IP4 0.0.0.0',
    `a=mid:${mid}`,
    `a=ice-ufrag:${RTC_ICE_UFRAG}`,
    `a=ice-pwd:${RTC_ICE_PWD}`,
    `a=fingerprint:sha-256 ${hash}`,
    'a=setup:passive',
    `a=sctp-port:${RTC_SCTP}`,
    'a=max-message-size:262144',
    `a=candidate:1 1 udp 2130706431 ${host} ${port} typ host`,
    'a=end-of-candidates',
    '',
  ].join('\r\n');
}

/* vulpine/voice/1 media frames (docs/contracts/reach-voice.v1.md): a 12-byte header, then one Opus packet. */

export const MEDIA_KIND_MIC = 1;
export const MEDIA_KIND_REPLY = 3;
const MEDIA_HEADER_LEN = 12;
const MEDIA_PACKET_MAX = 1275;
const MEDIA_FLAGS_KNOWN = 0b111;

export interface MediaHeader {
  kind: number;
  flags: number;
  epoch: number;
  seq: number;
  /** Samples at 24 kHz from the epoch's start. */
  mediaTs: number;
}

function isMediaKind(kind: unknown): kind is number {
  return typeof kind === 'number' && Number.isInteger(kind) && kind >= 1 && kind <= 3;
}

function isMediaFlags(flags: unknown): flags is number {
  return typeof flags === 'number' && Number.isInteger(flags) && flags >= 0 && (flags & ~MEDIA_FLAGS_KNOWN) === 0;
}

function parseMediaMeta(header: object): { kind: number; flags: number; epoch: number } | null {
  const kind = ownProp(header, 'kind');
  const flags = ownProp(header, 'flags');
  const epoch = ownProp(header, 'epoch');
  if (!isMediaKind(kind) || !isMediaFlags(flags) || !isValidEpoch(epoch)) return null;
  return { kind, flags, epoch };
}

function parseMediaCounters(header: object): { seq: number; mediaTs: number } | null {
  const seq = ownProp(header, 'seq');
  const mediaTs = ownProp(header, 'mediaTs');
  if (!isU32(seq) || !isU32(mediaTs)) return null;
  return { seq, mediaTs };
}

function parseMediaHeader(header: unknown): MediaHeader | null {
  if (!isPlainObject(header)) return null;
  const meta = parseMediaMeta(header);
  const counters = parseMediaCounters(header);
  return meta === null || counters === null ? null : { ...meta, ...counters };
}

/** One datagram; null when the packet is empty or over 1,275 bytes. */
export function encodeMediaFrame(header: MediaHeader, packet: Uint8Array): Bytes | null {
  const valid = parseMediaHeader(header);
  if (valid === null || !isBoundedBytes(packet, 1, MEDIA_PACKET_MAX)) return null;
  const out = new Uint8Array(MEDIA_HEADER_LEN + packet.length);
  const view = new DataView(out.buffer);
  out[0] = valid.kind;
  out[1] = valid.flags;
  view.setUint16(2, valid.epoch);
  view.setUint32(4, valid.seq);
  view.setUint32(8, valid.mediaTs);
  out.set(packet, MEDIA_HEADER_LEN);
  return out;
}

function isMediaDatagramShape(datagram: unknown): datagram is Uint8Array {
  return isBoundedBytes(datagram, MEDIA_HEADER_LEN + 1, MEDIA_HEADER_LEN + MEDIA_PACKET_MAX);
}

/** A datagram as a media frame; null for anything that breaks the frame's rules (it is dropped as if lost). */
export function decodeMediaFrame(datagram: Uint8Array): { header: MediaHeader; packet: Bytes } | null {
  if (!isMediaDatagramShape(datagram)) return null;
  const kind = datagram[0]!;
  const flags = datagram[1]!;
  if (!isMediaKind(kind) || !isMediaFlags(flags)) return null;
  const view = new DataView(datagram.buffer, datagram.byteOffset, datagram.byteLength);
  const header = { kind, flags, epoch: view.getUint16(2), seq: view.getUint32(4), mediaTs: view.getUint32(8) };
  return { header, packet: datagram.slice(MEDIA_HEADER_LEN) };
}

function isValidEpoch(epoch: unknown): epoch is number {
  return typeof epoch === 'number' && Number.isInteger(epoch) && epoch >= 0 && epoch <= 0xffff;
}

/** Whether epoch `a` is after `b` in serial arithmetic (RFC 1982): epochs wrap after 65,535. */
export function epochAfter(a: number, b: number): boolean {
  if (!isValidEpoch(a) || !isValidEpoch(b)) return false;
  return a !== b && ((a - b) & 0xffff) < 0x8000;
}

/**
 * The reply's epoch fence: a frame of an older epoch than the fence is dropped on arrival, and a newer one raises
 * it (the first frame of a new epoch may beat the control frame that announces it).
 */
export class ReplyFence {
  private fence: number | null = null;
  /** Frames dropped for being of an older epoch. */
  stale = 0;

  /** The fence's epoch; null before the first frame or reset. */
  get epoch(): number | null {
    return this.fence;
  }

  private isStale(epoch: number): boolean {
    return this.fence !== null && epoch !== this.fence && !epochAfter(epoch, this.fence);
  }

  /** Raise the fence to `epoch` (learned on the control stream); never lowers it. */
  advance(epoch: number): void {
    if (!isValidEpoch(epoch)) return;
    if (this.fence === null || epochAfter(epoch, this.fence)) this.fence = epoch;
  }

  /** Whether a frame of `epoch` is fresh. */
  admit(epoch: number): boolean {
    if (!isValidEpoch(epoch) || this.isStale(epoch)) {
      this.stale += 1;
      return false;
    }
    this.fence = epoch;
    return true;
  }
}
