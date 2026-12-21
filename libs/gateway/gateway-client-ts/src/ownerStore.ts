import type { ClientOwnerReceipt } from '@voidfab/vulpine-protocol';
import { hasUnsafeControlOrInvisible } from '#textBoundary';

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

/** One logical Client Core owner. Failure must reject, never mean “fresh”. */
export interface OwnerReceiptStore {
  load(canonicalGatewayUrl: string): ClientOwnerReceipt | null | Promise<ClientOwnerReceipt | null>;
  save(canonicalGatewayUrl: string, receipt: ClientOwnerReceipt): void | Promise<void>;
  /** Discard the receipt for one gateway (the gateway refused to resume it).
   * A store without `clear` cannot fall back to fresh ownership: it holds. */
  clear?(canonicalGatewayUrl: string): void | Promise<void>;
}

export function isClientOwnerReceipt(value: unknown): value is ClientOwnerReceipt {
  try {
    validateOwnerReceipt(value);
    return true;
    } catch {
      // REASON: unavailable or quota-blocked Web Storage reports false for fallback store
      return false;
    }
}

export function validateOwnerReceipt(value: unknown): ClientOwnerReceipt {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) {
    throw new Error('owner_receipt_invalid');
  }
  const fields = {
    owner_id: (entry: unknown) => typeof entry === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(entry),
    resume_token: (entry: unknown) => typeof entry === 'string' && /^[0-9a-f]{64}$/.test(entry),
    lease_generation: (entry: unknown) => typeof entry === 'number' && Number.isInteger(entry) && entry > 0 && entry <= 0xffffffff,
  } satisfies { [K in keyof ClientOwnerReceipt]-?: (entry: unknown) => boolean };
  const record = /* SAFETY: object keys come from typed record definition */ value as JsonRecord;
  if (Object.keys(record).length !== Object.keys(fields).length
    || !Object.entries(fields).every(([key, validate]) => Object.hasOwn(record, key) && validate(record[key]))) {
    throw new Error('owner_receipt_invalid');
  }
  return /* SAFETY: runtime contract guarantees narrowed type at this boundary */ { owner_id: record.owner_id, resume_token: record.resume_token, lease_generation: record.lease_generation } as ClientOwnerReceipt;
}

/** Preserve the full route/query; never scope ownership to the origin alone. */
export function canonicalOwnerGatewayUrl(value: string): string {
  if (typeof value !== 'string' || value.length === 0 || hasUnsafeControlOrInvisible(value)) {
    throw new Error('owner_gateway_url_invalid');
  }
  try {
    const url = new URL(value);
    if (!['ws:', 'wss:'].includes(url.protocol) || url.username || url.password || url.hash) throw new Error('owner_gateway_url_invalid');
    return url.href;
  } catch {
    /* REASON: any malformed or disallowed URL scheme/credentials/fragment fails closed with one closed code */
    throw new Error('owner_gateway_url_invalid');
  }
}

/**
 * A shell-owned single voice-connection slot, not a display/client label.
 * Separate simultaneous instances must select distinct stable scopes. Session
 * storage promises reconnect and same-tab reload, NOT native-app restart.
 * Opener/duplicated tabs may copy credentials: the Gateway must refuse busy
 * ownership, never take it over. No arbitrary duplicated-tab independence.
 */
export function createSessionOwnerStore(instanceScope: string): OwnerReceiptStore {
  return createWebStorageOwnerStore(() => window.sessionStorage, instanceScope);
}

export function createWebStorageOwnerStore(
  storage: () => Pick<Storage, 'getItem' | 'setItem'> & Partial<Pick<Storage, 'removeItem'>>,
  instanceScope: string,
): OwnerReceiptStore {
  if (typeof instanceScope !== 'string' || instanceScope.trim().length === 0 || instanceScope.length > 200 || hasUnsafeControlOrInvisible(instanceScope)) {
    throw new Error('owner_store_scope_invalid');
  }
  const key = (gateway: string) => `fox9.owner.v1:${encodeURIComponent(instanceScope)}:${encodeURIComponent(canonicalOwnerGatewayUrl(gateway))}`;
  return {
    load(gateway) {
      try {
        const encoded = storage().getItem(key(gateway));
        return encoded === null ? null : validateOwnerReceipt(JSON.parse(encoded));
      } catch {
        throw new Error('owner_store_load_failed');
      }
    },
    save(gateway, receipt) {
      try {
        storage().setItem(key(gateway), JSON.stringify(validateOwnerReceipt(receipt)));
      } catch {
        throw new Error('owner_store_save_failed');
      }
    },
    clear(gateway) {
      try {
        const target = storage();
        if (typeof target.removeItem !== 'function') throw new Error();
        target.removeItem(key(gateway));
      } catch {
        throw new Error('owner_store_clear_failed');
      }
    },
  };
}
