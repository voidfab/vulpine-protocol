import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import { encodeDictationHold, parseDictationPartial } from '../src/dictation';
import {
  createBoundClient,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// /: the optional protocol-5 control
// `dictation_hold { state: pressed | released, literal: true }` and the
// `dictation_partial` frame the gateway streams back while the key is held.

describe('dictation_hold frame encoding', () => {
  test('a pressed edge is the exact wire shape', () => {
    expect(JSON.stringify(encodeDictationHold('pressed', { literal: true })))
      .toBe('{"type":"dictation_hold","state":"pressed","literal":true}');
  });

  test('a released edge is the exact wire shape', () => {
    expect(JSON.stringify(encodeDictationHold('released', { literal: true })))
      .toBe('{"type":"dictation_hold","state":"released","literal":true}');
  });

  test('literal defaults to true: raw means literal', () => {
    expect(encodeDictationHold('pressed').literal).toBe(true);
  });

  test('a focus identity rides as an optional field and is absent when not given', () => {
    const control = encodeDictationHold('released', {
      literal: true,
      focus: { pid: 4242, bundle_id: 'com.apple.TextEdit', captured_at_ms: 1_000 },
    });
    expect(control.focus).toEqual({ pid: 4242, bundle_id: 'com.apple.TextEdit', captured_at_ms: 1_000 });
    expect('focus' in encodeDictationHold('released')).toBe(false);
  });

  test(': a fed hold names source remote on the press only', () => {
    expect(encodeDictationHold('pressed', { source: 'remote' }).source).toBe('remote');
    expect('source' in encodeDictationHold('released', { source: 'remote' })).toBe(false);
    expect('source' in encodeDictationHold('pressed', { source: 'mic' })).toBe(false);
    expect('source' in encodeDictationHold('pressed')).toBe(false);
  });

  test(': delivery and always_llm_tidy ride on pressed only', () => {
    expect(encodeDictationHold('pressed', { delivery: 'clean_paste', alwaysLlmTidy: true })).toEqual({
      type: 'dictation_hold',
      state: 'pressed',
      literal: true,
      delivery: 'clean_paste',
      always_llm_tidy: true,
    });
    expect('delivery' in encodeDictationHold('released', { delivery: 'clean_paste' })).toBe(false);
    expect('always_llm_tidy' in encodeDictationHold('released', { alwaysLlmTidy: true })).toBe(false);
  });
});

describe('VoiceGatewayClient.sendDictationHold', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('a pressed/released pair sends exactly one of each and nothing else', async () => {
    const { client, socket } = await createBoundClient({ clientId: 'dictation-hold' });
    expect(client.sendDictationHold('pressed')).toBe(true);
    expect(client.sendDictationHold('released')).toBe(true);
    expect(socket.sentRaw).toEqual([
      '{"type":"dictation_hold","state":"pressed","literal":true}',
      '{"type":"dictation_hold","state":"released","literal":true}',
    ]);
  });

  test('refuses to send before the handshake is accepted', () => {
    const { client, socket } = createOpenedClient({ clientId: 'dictation-hold-unaccepted' });
    expect(client.sendDictationHold('pressed')).toBe(false);
    expect(socket.sentRaw).toEqual([]);
  });
});

describe('dictation_partial consumption', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('parses the gateway partial and refuses other frames', () => {
    expect(parseDictationPartial({ type: 'dictation_partial', text: 'turn off the' }))
      .toEqual({ text: 'turn off the', sessionId: null });
    expect(parseDictationPartial({ type: 'dictation_partial', text: 'lights', session_id: 's-1' }))
      .toEqual({ text: 'lights', sessionId: 's-1' });
    expect(parseDictationPartial({ type: 'user_transcript', text: 'x', final: false })).toBeNull();
    expect(parseDictationPartial({ type: 'dictation_partial' })).toBeNull();
    // a streamed hold carries stable_chars; absent otherwise.
    expect(parseDictationPartial({ type: 'dictation_partial', text: 'turn off', stable_chars: 4 }))
      .toEqual({ text: 'turn off', sessionId: null, stableChars: 4 });
    expect(parseDictationPartial({ type: 'dictation_partial', text: 'turn off', stable_chars: -1 })?.stableChars)
      .toBeUndefined();
    expect(parseDictationPartial(null)).toBeNull();
  });

  test('the client emits a dictation_partial event for the frame', async () => {
    const { socket, events } = await createBoundClient({ clientId: 'dictation-partial', bindSession: true });
    socket.receive({ type: 'dictation_partial', text: 'turn off the', session_id: 'session-1' });
    await flushHarnessTick();

    expect(events).toEqual([{ type: 'dictation_partial', text: 'turn off the', sessionId: 'session-1' }]);
  });
});
