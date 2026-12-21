import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { LAUGHTER_FEATURE, laughterCueEvent, voiceEventDiagnosticData } from '../src/index';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the gateway's `laughter` event goes to a skin whose hello declared `laughter` (the Glyph, whose
// native orb plays a delight beat); the Core emits it as one event, and only for a skin that asked.
// These fakes are a socket, not a gateway.

describe('laughterCueEvent', () => {
  test('a well-formed event passes; anything else is dropped', () => {
    const laugh = { type: 'laughter', after_reply: true, since_reply_ms: 1200 };
    expect(laughterCueEvent(laugh)).toEqual(laugh);
    expect(laughterCueEvent({ ...laugh, after_reply: false, since_reply_ms: 0 })).toEqual({
      type: 'laughter', after_reply: false, since_reply_ms: 0,
    });
    for (const bad of [
      { ...laugh, after_reply: 'yes' },
      { ...laugh, since_reply_ms: -1 },
      { ...laugh, since_reply_ms: 1.5 },
      { ...laugh, since_reply_ms: Number.NaN },
      { ...laugh, since_reply_ms: 60_001 },
      { ...laugh, type: 'other' },
      { after_reply: true, since_reply_ms: 1200 },
      { type: 'laughter', after_reply: true },
      null,
      'laughter',
    ]) {
      expect(laughterCueEvent(bad)).toBeNull();
    }
    // Only the closed shape is emitted: a stray field the gateway never sends does not ride through.
    expect(laughterCueEvent({ ...laugh, transcript: 'ha' })).toEqual(laugh);
    expect(voiceEventDiagnosticData(/* SAFETY: test fixture narrows runtime value to asserted type */ { ...laugh, transcript: 'ha' } as never)).toEqual({
      afterReply: true, sinceReplyMs: 1200,
    });
  });
});

async function bindLaughterClient(laughter: boolean) {
  const opened = createOpenedClient({
    clientId: 'laughter',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, laughter },
  });
  await completeHarnessHandshake(opened.socket, { features: ['presence', 'laughter'] });
  return opened;
}

const declared = (sent: unknown[]): string[] => {
  const helloFrame = sent.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  const features: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
  return Array.isArray(features) ? features.filter((item): item is string => typeof item === 'string') : [];
};

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core passes laughter to the skin', () => {
  test('a skin that declared the feature gets each event once', async () => {
    const { socket, events } = await bindLaughterClient(true);
    expect(declared(socket.sentJson())).toContain(LAUGHTER_FEATURE);
    const laugh = { type: 'laughter', after_reply: true, since_reply_ms: 1200 };
    socket.receive(laugh); await flushHarnessTick();
    socket.receive({ ...laugh, since_reply_ms: -5 }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'laughter')).toEqual([laugh]);
  });

  test('a skin that did not declare it neither declares nor hears it', async () => {
    const { socket, events } = await bindLaughterClient(false);
    expect(declared(socket.sentJson())).not.toContain(LAUGHTER_FEATURE);
    socket.receive({ type: 'laughter', after_reply: true, since_reply_ms: 800 }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'laughter')).toEqual([]);
  });
});
