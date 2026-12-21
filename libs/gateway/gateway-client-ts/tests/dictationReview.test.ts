import { afterEach, beforeEach, describe, expect, test } from 'bun:test';

import {
  encodeDictationErased,
  insertProofFrom,
  parseDictationReview,
  parseDictationText,
  parseDictationTidy,
  parseEraseLastInsert,
} from '../src/dictation';
import {
  createBoundClient,
  createOpenedClient,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// / /: the settle, the review frames and
// the insert / erase round trip, all optional protocol-5 frames.

describe('server frames by shape', () => {
  test('dictation_text: the hold is the client\'s to type; a verb is not', () => {
    expect(parseDictationText({ type: 'dictation_text', request_id: 'd1', text: 'hi', literal: true, source: 'hold' }))
      .toEqual({ requestId: 'd1', text: 'hi', literal: true, source: 'hold' });
    expect(parseDictationText({ type: 'dictation_text', request_id: 'd1', text: 'hi', literal: false, source: 'verb' })?.source)
      .toBe('verb');
    expect(parseDictationText({ type: 'dictation_text', request_id: 'd1', text: 'hi', source: 'other' })).toBeNull();
    expect(parseDictationText({
      type: 'dictation_text', request_id: 'd1', text: 'hi', literal: true, source: 'hold',
      stream: { typed_chars: 2, kind: 'append' },
    })?.streamed).toBe(true);
    expect(parseDictationText({
      type: 'dictation_text',
      request_id: 'd2',
      text: 'Settled text.',
      literal: false,
      source: 'hold',
      delivery: 'clean_paste',
      focus_lost: true,
      expected_bundle_id: 'com.apple.TextEdit',
      actual_bundle_id: 'com.brave.Browser',
    })).toEqual({
      requestId: 'd2',
      text: 'Settled text.',
      literal: false,
      source: 'hold',
      delivery: 'clean_paste',
      focusLost: true,
      expectedBundleId: 'com.apple.TextEdit',
      actualBundleId: 'com.brave.Browser',
    });
    expect(parseDictationText({ type: 'dictation_partial', request_id: 'd1', text: 'hi' })).toBeNull();
  });

  test('dictation_tidy carries the guard verdict', () => {
    expect(parseDictationTidy({
      type: 'dictation_tidy', request_id: 'd1', text: 'Hi.',
      guard: { kept_word_ratio: 1, deletions_only: true, passed: true, source: 'rules' },
    })).toEqual({
      requestId: 'd1', text: 'Hi.',
      guard: { keptWordRatio: 1, deletionsOnly: true, passed: true, reason: null, source: 'rules' },
    });
    expect(parseDictationTidy({ type: 'dictation_tidy', request_id: 'd1', text: 'x' })).toBeNull();
    // the applied style rides along when the gateway says.
    expect(parseDictationTidy({
      type: 'dictation_tidy', request_id: 'd1', text: 'Hi.', style: 'coding',
      guard: { kept_word_ratio: 1, deletions_only: true, passed: true },
    })?.style).toBe('coding');
  });

  test('dictation_review and erase_last_insert', () => {
    expect(parseDictationReview({ type: 'dictation_review', request_id: 'd1', choice: 'plain' }))
      .toEqual({ requestId: 'd1', choice: 'plain' });
    expect(parseDictationReview({ type: 'dictation_review', request_id: 'd1', choice: 'maybe' })).toBeNull();
    expect(parseEraseLastInsert({ type: 'erase_last_insert', request_id: 'd1', receipt_id: 'r-1', allow_backspace: false }))
      .toEqual({ requestId: 'd1', receiptId: 'r-1' });
  });
});

describe('the agent receipts', () => {
  test('a whole proof is relayed; a partial one is not', () => {
    const proof = { receipt_id: 'r-1', location: 0, length: 2, chars: 2, text_provable: true, binding: 'range' as const };
    expect(insertProofFrom({ ok: true, proof })).toEqual(proof);
    expect(insertProofFrom({ ok: true, proof: { ...proof, binding: 'other' } })).toBeNull();
    expect(insertProofFrom({ ok: false, reason: 'secure_field' })).toBeNull();
  });

  test('the erase receipt becomes dictation_erased; garbage is failed', () => {
    expect(encodeDictationErased('d1', {
      ok: true, outcome: 'erased', method: 'delete_range', chars: 2, binding_intact: true, ms: 4,
    })).toEqual({
      type: 'dictation_erased', request_id: 'd1', outcome: 'erased', method: 'delete_range', chars: 2, binding_intact: true,
    });
    expect(encodeDictationErased('d1', { ok: false, reason: 'agent_unreachable' }))
      .toEqual({ type: 'dictation_erased', request_id: 'd1', outcome: 'failed', reason: 'agent_unreachable' });
  });
});

describe('the review controls', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('exact wire shapes', async () => {
    const { client, socket } = await createBoundClient({ clientId: 'dictation-review' });
    expect(client.sendDictationTidyRequest('d1', 'um hi')).toBe(true);
    expect(client.sendDictationTidyRequest('d1', 'um hi', null)).toBe(true);
    expect(client.sendDictationTidyRequest('d1', 'um hi', 'email')).toBe(true);
    expect(client.sendDictationReview('d1', 'timeout')).toBe(true);
    expect(client.sendDictationInserted('d1', {
      receipt_id: 'r-1', location: 0, length: 2, chars: 2, text_provable: true, binding: 'range',
    })).toBe(true);
    expect(socket.sentRaw).toEqual([
      '{"type":"dictation_tidy_request","request_id":"d1","text":"um hi"}',
      '{"type":"dictation_tidy_request","request_id":"d1","text":"um hi"}',
      '{"type":"dictation_tidy_request","request_id":"d1","text":"um hi","style":"email"}',
      '{"type":"dictation_review","request_id":"d1","choice":"timeout"}',
      '{"type":"dictation_inserted","request_id":"d1","proof":{"receipt_id":"r-1","location":0,"length":2,"chars":2,"text_provable":true,"binding":"range"}}',
    ]);
  });

  test('nothing is sent before the handshake', () => {
    const { client, socket } = createOpenedClient({ clientId: 'dictation-review-unaccepted' });
    expect(client.sendDictationTidyRequest('d1', 'x')).toBe(false);
    expect(client.sendDictationReview('d1', 'send')).toBe(false);
    expect(socket.sentRaw).toEqual([]);
  });
});
