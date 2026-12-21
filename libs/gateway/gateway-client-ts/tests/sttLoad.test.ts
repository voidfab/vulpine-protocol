import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { voiceEventDiagnosticData } from '../src/index';
import { createBoundClient, flushHarnessTick, installHarnessGlobals, restoreHarnessGlobals } from './clientHarness';

// `stt_loading` and `stt_ready` reach a listener as typed events; a client that is not listening
// for them loses nothing (the gateway sends them to every client; an older Client Core ignores the types).
describe('stt_loading and stt_ready', () => {
  beforeEach(installHarnessGlobals);
  afterEach(restoreHarnessGlobals);

  test('are passed through as typed events with an optional session id', async () => {
    const { socket, events } = await createBoundClient({ clientId: 'stt-load-test' });

    socket.receive({ type: 'stt_loading', session_id: 's-1' });
    socket.receive({ type: 'stt_ready' });
    socket.receive({ type: 'stt_ready', session_id: '' });
    await flushHarnessTick();

    expect(events).toEqual([
      { type: 'stt_loading', sttLoading: { session_id: 's-1' } },
      { type: 'stt_ready', sttReady: {} },
      { type: 'stt_ready', sttReady: {} },
    ]);
    expect(socket.closes).toEqual([]);
    expect(voiceEventDiagnosticData(events[0]!)).toEqual({ sessionId: 's-1' });
    expect(voiceEventDiagnosticData(events[1]!)).toEqual({ sessionId: null });
  });
});
