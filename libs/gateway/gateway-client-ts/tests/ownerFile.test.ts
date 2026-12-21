import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFile } from 'node:fs/promises';
import path from 'node:path';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import {
  canonicalOwnerGatewayUrl,
  MAX_OBSERVED_ANSWER_CHARS,
  observedAnswerChars,
  OWNER_FILE_MALFORMED,
  OWNER_FILE_MAX_BYTES,
  OWNER_FILE_VERSION,
  OwnerFileError,
  ownerFileReceiptFor,
  parseOwnerFile,
  validateOwnerReceipt,
  VoiceGatewayClient,
} from '../src/index';

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// (ledgers 717 and 720): the Rust `OwnerStore` file format
// read in TypeScript (the TUI's `--observe-owner` reads the Glyph's export
// with it), and the Core's `offersControl` read the TUI's `/answer` asks
// before it sends. The fixture is the one the Glyph's Rust
// export test writes byte for byte (benchmarks/fixtures/README.md).

const FIXTURE = path.join(import.meta.dir, 'fixtures', 'owner-store-file.v1.json');
const fixtureText = await readFile(FIXTURE, 'utf8');
const fixture = /* SAFETY: test fixture JSON matches target schema */ JSON.parse(fixtureText) as { version: number; gateway_url: string; owner: JsonRecord };
const TOKEN = /* SAFETY: test fixture narrows runtime value to asserted type */ fixture.owner.resume_token as string;

/** The one-line refusal `parseOwnerFile` gives `text` (null when it parses). */
function refusal(text: string): string | null {
  try {
    parseOwnerFile(text);
    return null;
  } catch (error) {
    expect(error).toBeInstanceOf(OwnerFileError);
    return (/* SAFETY: test fixture narrows runtime value to asserted type */ error as Error).message;
  }
}

describe('parseOwnerFile reads the Rust OwnerStore format', () => {
  test('the committed fixture is a receipt for its gateway', () => {
    expect(fixture.version).toBe(OWNER_FILE_VERSION);
    const file = parseOwnerFile(fixtureText);
    expect(file.gatewayUrl).toBe('ws://127.0.0.1:8780/');
    expect(file.owner).toEqual(validateOwnerReceipt(fixture.owner));
    expect(file.owner.lease_generation).toBe(3);
  });

  test('anything else is refused with one line that never carries the file', () => {
    const variants: JsonRecord = {
      'not JSON': '{"version":1,',
      'an array': '[]',
      'another version': JSON.stringify({ ...fixture, version: 2 }),
      'a missing member': JSON.stringify({ version: 1, owner: fixture.owner }),
      'an extra member': JSON.stringify({ ...fixture, note: 'x' }),
      'a gateway that is not a string': JSON.stringify({ ...fixture, gateway_url: 8780 }),
      'an extra owner member': JSON.stringify({ ...fixture, owner: { ...fixture.owner, scope: 'x' } }),
      'a short token': JSON.stringify({ ...fixture, owner: { ...fixture.owner, resume_token: 'ab' } }),
      'an owner id that is not v4': JSON.stringify({ ...fixture, owner: { ...fixture.owner, owner_id: 'glyph-owner' } }),
      'generation zero': JSON.stringify({ ...fixture, owner: { ...fixture.owner, lease_generation: 0 } }),
      'over the size bound': JSON.stringify({ ...fixture, gateway_url: `ws://127.0.0.1:8780/${'x'.repeat(OWNER_FILE_MAX_BYTES)}` }),
    };
    for (const [why, text] of Object.entries(variants)) {
      const message = refusal(/* SAFETY: test fixture narrows runtime value to asserted type */ text as string);
      expect([why, message]).toEqual([why, OWNER_FILE_MALFORMED]);
      expect(message).not.toContain(TOKEN);
      expect(message?.includes('\n')).toBe(false);
    }
  });
});

describe('ownerFileReceiptFor offers a receipt only to the gateway that admitted it', () => {
  const file = parseOwnerFile(fixtureText);

  test('the same gateway, as the Core keys its own store (a bare host gains its slash)', () => {
    expect(canonicalOwnerGatewayUrl('ws://127.0.0.1:8780')).toBe(file.gatewayUrl);
    expect(ownerFileReceiptFor(file, 'ws://127.0.0.1:8780')).toEqual(file.owner);
    expect(ownerFileReceiptFor(file, 'ws://127.0.0.1:8780/')).toEqual(file.owner);
  });

  test('another gateway is refused, naming both without a query and never the token', () => {
    let message = '';
    try {
      ownerFileReceiptFor(file, 'ws://192.0.2.10:8780/voice?route=lan');
    } catch (error) {
      expect(error).toBeInstanceOf(OwnerFileError);
      message = (/* SAFETY: test fixture narrows runtime value to asserted type */ error as Error).message;
    }
    expect(message).toBe('the receipt was admitted by ws://127.0.0.1:8780/, not by ws://192.0.2.10:8780/voice');
    expect(message).not.toContain(TOKEN);
    expect(() => ownerFileReceiptFor({ ...file, gatewayUrl: 'http://127.0.0.1:8780/' }, 'ws://127.0.0.1:8780')).toThrow(OWNER_FILE_MALFORMED);
    expect(() => ownerFileReceiptFor(file, 'ws://127.0.0.1:8780/#frag')).toThrow('the gateway URL cannot be matched to a receipt');
  });
});

describe('the observer bound, counted as the gateway counts', () => {
  test('characters, not UTF-16 units; the bound is the gateway\'s 1000', () => {
    expect(MAX_OBSERVED_ANSWER_CHARS).toBe(1000);
    expect(observedAnswerChars('yes')).toBe(3);
    expect(observedAnswerChars('🦊'.repeat(1000))).toBe(1000);
    expect('🦊'.repeat(1000).length).toBe(2000);
  });
});

// The fake socket of observedAnswer.test.ts (not a gateway qualification).
class Socket {
  static readonly OPEN = 1;
  static readonly CONNECTING = 0;
  readyState = Socket.OPEN;
  binaryType = '';
  sent: Array<JsonRecord> = [];
  onopen?: () => void;
  onmessage?: (event: MessageEvent) => void;
  onclose?: () => void;
  constructor(readonly url: string) { sockets.push(this); }
  send(value: string) { this.sent.push(JSON.parse(value)); }
  close() { this.readyState = 3; }
  receive(value: unknown) { this.onmessage?.(/* SAFETY: test fixture narrows runtime value to asserted type */ { data: JSON.stringify(value) } as MessageEvent); }
}

let sockets: Socket[];
let clients: VoiceGatewayClient[];
let originals: Record<string, PropertyDescriptor | undefined>;
const flush = () => new Promise<void>((resolve) => setImmediate(resolve));

beforeEach(() => {
  originals = Object.fromEntries(['window', 'document', 'WebSocket'].map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)]));
  sockets = [];
  clients = [];
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {
    addEventListener() {}, removeEventListener() {},
    setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout,
  } });
  Object.defineProperty(globalThis, 'document', { configurable: true, value: {
    visibilityState: 'visible', addEventListener() {}, removeEventListener() {},
  } });
  Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: Socket });
});
afterEach(() => {
  for (const client of clients) client.dispose();
  for (const key of ['window', 'document', 'WebSocket']) {
    if (originals[key]) Object.defineProperty(globalThis, key, originals[key]);
    else Reflect.deleteProperty(globalThis, key);
  }
});

describe('offersControl: what the gateway hello offered', () => {
  function client() {
    const made = new VoiceGatewayClient({
      clientId: 'tui', agent: 'operator', model: 'm', url: 'ws://127.0.0.1:8780',
      kind: 'vigil', role: 'ui', audio: null,
      ownerStore: { load: () => null, save: () => {} },
      livenessProbeIdleMs: 0,
    });
    clients.push(made);
    return made;
  }

  test('an additive control only after a hello that offers it; a core control always', async () => {
    const offering = client();
    expect(offering.offersControl('observed_answer')).toBe(false);
    expect(offering.offersControl('text_utterance')).toBe(true);
    offering.connect();
    sockets.at(-1)!.onopen?.();
    sockets.at(-1)!.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['observe_session', 'observed_answer'] });
    await flush();
    expect(offering.offersControl('observed_answer')).toBe(true);
    expect(offering.offersControl('observe_session')).toBe(true);

    const older = client();
    older.connect();
    sockets.at(-1)!.onopen?.();
    sockets.at(-1)!.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: ['observe_session'] });
    await flush();
    expect(older.offersControl('observed_answer')).toBe(false);
    expect(older.offersControl('observe_session')).toBe(true);
  });
});
