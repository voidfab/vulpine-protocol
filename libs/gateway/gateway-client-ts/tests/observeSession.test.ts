import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { type VoiceGatewayClientOptions } from '../src/index';
import { createBoundClient, flushHarnessTick, installHarnessGlobals, restoreHarnessGlobals } from './clientHarness';

// the observe-session mode on the Client
// Core. A text-only `ui` skin asks to follow another session; the Core sends
// `observe_session` and publishes the observed session's forwarded frames as
// `observed` events wrapping a Core event of their own type, never as this
// client's own transcript or turn. The harness is textOnlyFrontend.test.ts's
// (a fake socket, not a gateway qualification).

// the gateway offers `observe_session` in its hello (GATEWAY_FEATURES).
const OBSERVE_FEATURES = ['observe_session'];
const TEXT_ONLY: Partial<VoiceGatewayClientOptions> = { kind: 'vigil', role: 'ui', audio: null };

function openObserveClient(options: Partial<VoiceGatewayClientOptions>, binaryAudio: boolean) {
  return createBoundClient({
    clientId: 'tui',
    clientOptions: { model: 'm', ...options },
    features: OBSERVE_FEATURES,
    binaryAudio,
  });
}

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core follows another session (observe_session)', () => {
  test('observeSession sends the control, with or without a session id', async () => {
    const { client, socket } = await openObserveClient(TEXT_ONLY, false);
    expect(client.observeSession()).toBe(true);
    expect(socket.sentJson().at(-1)).toEqual({ type: 'observe_session' });
    expect(client.observeSession('glyph-session')).toBe(true);
    expect(socket.sentJson().at(-1)).toEqual({ type: 'observe_session', session_id: 'glyph-session' });
    const before = socket.sentRaw.length;
    expect(client.observeSession('')).toBe(false);
    expect(client.observeSession('x'.repeat(65))).toBe(false);
    expect(socket.sentRaw.length).toBe(before);
  });

  test("observed frames are Core events of their own type, wrapped, never this client's turn", async () => {
    const { socket, events } = await openObserveClient(TEXT_ONLY, false);
    socket.receive({ type: 'observe_started', session_id: 'g1' });
    socket.receive({ type: 'observed', session_id: 'g1', event: { type: 'user_transcript', session_id: 'g1', text: 'what time is it', final: true, confidence: null } });
    socket.receive({ type: 'observed', session_id: 'g1', event: { type: 'assistant_delta', turn_id: 't1', delta: 'Ten past one.' } });
    socket.receive({ type: 'observed', session_id: 'g1', event: { type: 'brain_ui_request', method: 'confirm', title: 'Send it?', options: ['yes', 'no'], timeout_ms: 30000 } });
    socket.receive({ type: 'observed', session_id: 'g1', event: { type: 'turn_completed', turn_id: 't1' } });
    // Outside the forwarded set: dropped.
    socket.receive({ type: 'observed', session_id: 'g1', event: { type: 'audio_reset', reason: null } });
    socket.receive({ type: 'observe_ended', session_id: 'g1', reason: 'ended' });
    await flushHarnessTick();
    const seen = events.filter((event) => event.type.startsWith('observe'));
    expect(seen).toEqual([
      { type: 'observe_started', sessionId: 'g1' },
      { type: 'observed', sessionId: 'g1', event: { type: 'user_transcript', sessionId: 'g1', text: 'what time is it', final: true, confidence: null } },
      { type: 'observed', sessionId: 'g1', event: { type: 'assistant_delta', turnId: 't1', delta: 'Ten past one.' } },
      { type: 'observed', sessionId: 'g1', event: { type: 'brain_ui_request', method: 'confirm', title: 'Send it?', options: ['yes', 'no'], timeoutMs: 30000 } },
      { type: 'observed', sessionId: 'g1', event: { type: 'turn_completed', turnId: 't1' } },
      { type: 'observe_ended', sessionId: 'g1', reason: 'ended' },
    ]);
    // None of it is this client's own transcript or turn.
    expect(events.some((event) => event.type === 'user_transcript' || event.type === 'turn_completed' || event.type === 'brain_ui_request')).toBe(false);
  });

  // the gateway resyncs an observer that fell behind instead of leaving a silent hole.
  test('a lag is one observe_lagged event naming the skipped count; the observation carries on', async () => {
    const { socket, events } = await openObserveClient(TEXT_ONLY, false);
    socket.receive({ type: 'observe_started', session_id: 'g1' });
    socket.receive({ type: 'observe_lagged', session_id: 'g1', skipped: 300 });
    socket.receive({ type: 'observed', session_id: 'g1', event: { type: 'assistant_delta', turn_id: 't2', delta: 'Caught up.' } });
    // A malformed count is dropped, not shown as a lag.
    socket.receive({ type: 'observe_lagged', session_id: 'g1', skipped: -1 });
    await flushHarnessTick();
    const seen = events.filter((event) => event.type.startsWith('observe'));
    expect(seen).toEqual([
      { type: 'observe_started', sessionId: 'g1' },
      { type: 'observe_lagged', sessionId: 'g1', skipped: 300 },
      { type: 'observed', sessionId: 'g1', event: { type: 'assistant_delta', turnId: 't2', delta: 'Caught up.' } },
    ]);
  });
});
