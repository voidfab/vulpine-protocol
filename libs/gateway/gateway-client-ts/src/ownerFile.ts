import type { ClientOwnerReceipt } from '@voidfab/vulpine-protocol';

import { isPlainObject, ownProp } from '#textBoundary';
import { canonicalOwnerGatewayUrl, validateOwnerReceipt } from './ownerStore';

/**
 * The owner file a Rust shell keeps (`OwnerStore`,
 * libs/gateway/gateway-client/src/owner_store.rs) and the Glyph
 * exports for an observer (`export_owner_receipt`):
 *
 *   {"version":1,"gateway_url":"<ws url>","owner":{"owner_id":…,"resume_token":…,"lease_generation":…}}
 *
 * One JSON object with exactly those three members (the Rust side denies
 * unknown fields), at most OWNER_FILE_MAX_BYTES. The file system half (no
 * symlink, mode 0600, the same inode) belongs to the reader that opens the
 * file (a frontend); this half is pure, so any shell can use
 * it. A refusal is one line and never carries the file's text: the resume
 * token is a credential.
 */

/** The format's version (`OwnerStore`'s `VERSION`). */
export const OWNER_FILE_VERSION = 1;
/** `OwnerStore`'s `MAX_FILE_BYTES`: a receipt is a few hundred bytes. */
export const OWNER_FILE_MAX_BYTES = 4096;
/** `OwnerStoreError::Malformed`'s words, shared so both readers refuse alike. */
export const OWNER_FILE_MALFORMED = 'the owner file is not a receipt';

export type OwnerFile = Readonly<{ gatewayUrl: string; owner: ClientOwnerReceipt }>;

/** An owner file refused: the message is the one line a shell prints. */
export class OwnerFileError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'OwnerFileError';
  }
}

const MEMBERS = ['version', 'gateway_url', 'owner'] as const;
const TEXT_ENCODER = new TextEncoder();

function malformed(): OwnerFileError {
  return new OwnerFileError(OWNER_FILE_MALFORMED);
}

function withinOwnerFileByteLimit(text: unknown): text is string {
  if (typeof text !== 'string' || text.length > OWNER_FILE_MAX_BYTES) return false;
  return TEXT_ENCODER.encode(text).length <= OWNER_FILE_MAX_BYTES;
}

function parseJsonObject(text: string): object {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    /* REASON: invalid JSON is mapped to the opaque malformed error without leaking file text */
    throw malformed();
  }
  if (!isPlainObject(value)) throw malformed();
  return value;
}

function hasExactMembers(value: object): boolean {
  return Object.keys(value).length === MEMBERS.length && MEMBERS.every((key) => Object.hasOwn(value, key));
}

function requireValidGatewayUrl(raw: unknown): string {
  if (typeof raw !== 'string') throw malformed();
  try {
    canonicalOwnerGatewayUrl(raw);
  } catch {
    /* REASON: malformed or disallowed gateway_url is mapped to the opaque malformed error */
    throw malformed();
  }
  return raw;
}

function parseOwnerField(raw: unknown): ClientOwnerReceipt {
  try {
    return validateOwnerReceipt(raw);
  } catch {
    /* REASON: invalid owner receipt is mapped to the opaque malformed error */
    throw malformed();
  }
}

/** The receipt and its gateway, or OWNER_FILE_MALFORMED for anything else
 * (not JSON, another version, a member missing or extra, an owner outside
 * the wire's shape: a v4 owner id, a 64-hex resume token, a generation of 1
 * or more). */
export function parseOwnerFile(text: string): OwnerFile {
  if (!withinOwnerFileByteLimit(text)) throw malformed();
  const value = parseJsonObject(text);
  if (!hasExactMembers(value) || ownProp(value, 'version') !== OWNER_FILE_VERSION) throw malformed();
  const gatewayUrl = requireValidGatewayUrl(ownProp(value, 'gateway_url'));
  const owner = parseOwnerField(ownProp(value, 'owner'));
  return { gatewayUrl, owner };
}

/** A gateway named in a refusal: its scheme, host and path (never a query). */
function named(canonical: string): string {
  const url = new URL(canonical);
  return `${url.protocol}//${url.host}${url.pathname}`;
}

function canonicalTargetGateway(gatewayUrl: unknown): string {
  try {
    if (typeof gatewayUrl !== 'string') throw new Error('invalid');
    return canonicalOwnerGatewayUrl(gatewayUrl);
  } catch {
    /* REASON: invalid caller gateway URL reports a distinct refusal without leaking secrets */
    throw new OwnerFileError('the gateway URL cannot be matched to a receipt');
  }
}

/** The receipt in `file` for the gateway at `gatewayUrl`. A token goes only
 * to the gateway that admitted it (`OwnerStore::load`'s rule), compared as
 * the Client Core keys its own store (`canonicalOwnerGatewayUrl`, so
 * `ws://host:8780` and `ws://host:8780/` are one gateway). */
export function ownerFileReceiptFor(file: OwnerFile, gatewayUrl: string): ClientOwnerReceipt {
  if (!isPlainObject(file)) throw malformed();
  const theirs = canonicalOwnerGatewayUrl(requireValidGatewayUrl(ownProp(file, 'gatewayUrl')));
  const owner = parseOwnerField(ownProp(file, 'owner'));
  const mine = canonicalTargetGateway(gatewayUrl);
  if (mine !== theirs) throw new OwnerFileError(`the receipt was admitted by ${named(theirs)}, not by ${named(mine)}`);
  return owner;
}
