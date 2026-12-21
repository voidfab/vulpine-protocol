import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { ANNOUNCE_CUE_FEATURE, announceCueEvent, voiceEventDiagnosticData } from '../src/index';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the gateway's textless `announce_cue` goes to a skin whose hello declared `announce_cue` (the
// Glyph, whose native orb raises a hand); the Core emits it as one event, and only for a skin that asked.
// These fakes are a socket, not a gateway.

describe('announceCueEvent', () => {
  test('a well-formed cue passes with its closed words; anything else is dropped', () => {
    const cue = { type: 'announce_cue', id: 'ann-7', source: 'herdr_lifecycle', critical: false, here: true };
    expect(announceCueEvent(cue)).toEqual(cue);
    expect(announceCueEvent({ ...cue, source: 'other', critical: true, here: false })).toEqual({
      ...cue, source: 'other', critical: true, here: false,
    });
    for (const bad of [
      { ...cue, id: '' },
      { ...cue, id: 'x'.repeat(65) },
      { ...cue, source: 'Herdr Lifecycle' },
      { ...cue, source: '' },
      { ...cue, critical: 'no' },
      { ...cue, here: undefined },
      { ...cue, type: 'other' },
      { id: cue.id, source: cue.source, critical: cue.critical, here: cue.here },
      { type: 'announce_cue' },
      null,
      'announce_cue',
    ]) {
      expect(announceCueEvent(bad)).toBeNull();
    }
    expect(voiceEventDiagnosticData(/* SAFETY: test fixture narrows runtime value to asserted type */ { ...cue, extra: 'ignored' } as never)).toEqual({
      id: 'ann-7', source: 'herdr_lifecycle', critical: false, here: true,
    });
  });
});

const FEATURES = ['presence', 'announce_cue'];

const declared = (frames: unknown[]): string[] => {
  const helloFrame = frames.find(
    (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello',
  );
  if (typeof helloFrame !== 'object' || helloFrame === null) return [];
  const caps: unknown = Reflect.get(helloFrame, 'capabilities');
  if (typeof caps !== 'object' || caps === null) return [];
  const features: unknown = Reflect.get(caps, 'features');
  return Array.isArray(features) ? features.filter((f): f is string => typeof f === 'string') : [];
};

async function bindAnnounceClient(announceCue: boolean) {
  const opened = createOpenedClient({
    clientId: 'announce-cue',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, announceCue },
  });
  await completeHarnessHandshake(opened.socket, { features: FEATURES });
  return opened;
}

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core passes the announce cue to the skin', () => {
  test('a skin that declared the feature gets each cue as one event', async () => {
    const { socket, events } = await bindAnnounceClient(true);
    expect(declared(socket.sentJson())).toContain(ANNOUNCE_CUE_FEATURE);
    const cue = { type: 'announce_cue', id: 'ann-1', source: 'camera_event', critical: false, here: true };
    socket.receive(cue); await flushHarnessTick();
    socket.receive({ ...cue, source: 'not a word' }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'announce_cue')).toEqual([cue]);
  });

  test('a skin that did not declare it neither declares nor hears it', async () => {
    const { socket, events } = await bindAnnounceClient(false);
    expect(declared(socket.sentJson())).not.toContain(ANNOUNCE_CUE_FEATURE);
    socket.receive({ type: 'announce_cue', id: 'ann-2', source: 'alarm', critical: true, here: true }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'announce_cue')).toEqual([]);
  });
});
