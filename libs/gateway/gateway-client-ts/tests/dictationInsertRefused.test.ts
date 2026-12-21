import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';

import {
  DICTATION_INSERT_REFUSED_FEATURE,
  encodeDictationInsertRefused,
  insertRefusalFrom,
} from '../src/dictation';
import { createBoundClient, installHarnessGlobals, restoreHarnessGlobals } from './clientHarness';

// (the delivery race, 2026-10-04): the screen agent refuses the
// hold's insert at the moment of typing; the client relays the refusal as
// `dictation_inserted { refused }` only to a gateway that offers to read it.

describe('the agent refusal', () => {
  test('a typed receipt is not a refusal', () => {
    expect(insertRefusalFrom({ ok: true })).toBeNull();
    expect(insertRefusalFrom({
      ok: false,
      proof: { receipt_id: 'r', location: 0, length: 2, chars: 2, text_provable: true, binding: 'range' },
    })).toBeNull();
  });

  test('target_changed_app carries the key-down and the frontmost bundle ids', () => {
    expect(insertRefusalFrom({ ok: false, reason: 'target_changed_app', bundle_id: 'com.apple.Safari' }, 'com.apple.TextEdit'))
      .toEqual({ reason: 'target_changed_app', expected: 'com.apple.TextEdit', actual: 'com.apple.Safari' });
    // The Swift lane's {expected, actual} wins over the request's pin.
    expect(insertRefusalFrom({
      ok: false,
      reason: 'target_changed_app',
      expected: { bundle_id: 'com.apple.Notes', pid: 4 },
      actual: 'com.apple.Safari',
    }, 'com.apple.TextEdit')).toEqual({ reason: 'target_changed_app', expected: 'com.apple.Notes', actual: 'com.apple.Safari' });
  });

  test('another refusal keeps its word and no actual app; junk is insert_failed', () => {
    expect(insertRefusalFrom({ ok: false, reason: 'secure_field', bundle_id: 'com.apple.Safari' }))
      .toEqual({ reason: 'secure_field' });
    expect(insertRefusalFrom({ ok: false, reason: 'not a word' })).toEqual({ reason: 'insert_failed' });
    expect(insertRefusalFrom(null)).toEqual({ reason: 'insert_failed' });
    expect(insertRefusalFrom({ ok: false, reason: 'target_changed_app', bundle_id: 'bad id/../x' }, 'also bad'))
      .toEqual({ reason: 'target_changed_app' });
  });

  test('the wire frame is dictation_inserted with refused and no proof', () => {
    expect(encodeDictationInsertRefused('d1', { reason: 'target_changed_app', expected: 'a.b', actual: 'c.d' }))
      .toEqual({ type: 'dictation_inserted', request_id: 'd1', refused: { reason: 'target_changed_app', expected: 'a.b', actual: 'c.d' } });
    expect(encodeDictationInsertRefused('d2', { reason: 'no_focus' }))
      .toEqual({ type: 'dictation_inserted', request_id: 'd2', refused: { reason: 'no_focus' } });
  });
});

describe('sendDictationInsertRefused', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('is sent only to a gateway that offered the feature', async () => {
    const quiet = await createBoundClient({ clientId: 'refuse-quiet', features: ['presence'] });
    expect(quiet.client.sendDictationInsertRefused('d1', { reason: 'target_changed_app' })).toBe(false);
    expect(quiet.socket.sentRaw).toEqual([]);

    const offered = await createBoundClient({ clientId: 'refuse-offered', features: [DICTATION_INSERT_REFUSED_FEATURE] });
    expect(offered.client.sendDictationInsertRefused('d1', {
      reason: 'target_changed_app', expected: 'com.apple.TextEdit', actual: 'com.apple.Safari',
    })).toBe(true);
    expect(offered.socket.sentJson()).toEqual([{
      type: 'dictation_inserted',
      request_id: 'd1',
      refused: { reason: 'target_changed_app', expected: 'com.apple.TextEdit', actual: 'com.apple.Safari' },
    }]);
  });
});

// 2026-10-04: the real gateway offers the feature. The
// committed hello fixture's `server_hello` (the gateway's GATEWAY_FEATURES,
// pinned by `libs/gateway/gateway-protocol/tests/hello_fixture.rs`) is fed through the
// client's real handshake — no hand-set feature list — and the refusal
// then goes on the wire; the same hello without the word keeps it local.
describe('against the gateway hello', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  type ServerHelloFixture = {
    type: string;
    protocol_version: number;
    binary_audio: boolean;
    features: string[];
  };

  const fixture: { server_hello: ServerHelloFixture } = JSON.parse(
    readFileSync(new URL('./fixtures/hello-capability.v1.json', import.meta.url), 'utf8'),
  );

  test('the fixture gateway offers dictation_insert_refused', () => {
    expect(fixture.server_hello.features).toContain(DICTATION_INSERT_REFUSED_FEATURE);
  });

  test('after the real gateway hello the refusal is sent', async () => {
    const { client, socket } = await createBoundClient({ clientId: 'glyph', serverHello: fixture.server_hello });
    expect(client.sendDictationInsertRefused('d9', { reason: 'target_changed_app', expected: 'com.apple.TextEdit', actual: 'com.apple.Safari' }))
      .toBe(true);
    expect(socket.sentJson()).toEqual([{
      type: 'dictation_inserted',
      request_id: 'd9',
      refused: { reason: 'target_changed_app', expected: 'com.apple.TextEdit', actual: 'com.apple.Safari' },
    }]);
  });

  test('an older gateway hello without the word keeps it local', async () => {
    const older = { ...fixture.server_hello, features: fixture.server_hello.features.filter((name) => name !== DICTATION_INSERT_REFUSED_FEATURE) };
    const { client, socket } = await createBoundClient({ clientId: 'glyph', serverHello: older });
    expect(client.sendDictationInsertRefused('d9', { reason: 'secure_field' })).toBe(false);
    expect(socket.sentJson()).toEqual([]);
  });
});
