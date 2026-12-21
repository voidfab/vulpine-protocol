import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PANEL_CONTROL_FEATURE, panelControlEvent, voiceEventDiagnosticData } from '../src/index';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the gateway's `panel_control {panel, op}` goes to a skin whose hello declared `panel_control`
// (the Glyph moves its conversation window, Vigil its transcript drawer); the Core emits it as one event, and only for
// a skin that asked. These fakes are a socket, not a gateway.

async function bindPanelClient(panelControl: boolean) {
  const opened = createOpenedClient({
    clientId: 'panel-control',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, panelControl },
  });
  await completeHarnessHandshake(opened.socket, { features: ['presence', 'panel_control'] });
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

describe('panelControlEvent', () => {
  test('the closed words pass; anything else is dropped', () => {
    for (const op of ['show', 'hide', 'close']) {
      const word = { type: 'panel_control', panel: 'conversation', op };
      expect(panelControlEvent({ ...word, extra: 'ignored' })).toEqual(word);
    }
    for (const bad of [
      { type: 'panel_control', panel: 'conversation', op: 'toggle' },
      { type: 'panel_control', panel: 'settings', op: 'show' },
      { type: 'panel_control', panel: 'conversation' },
      { type: 'panel_control', op: 'show' },
      { type: 'other', panel: 'conversation', op: 'show' },
      null,
      'panel_control',
    ]) {
      expect(panelControlEvent(bad)).toBeNull();
    }
    // SAFETY: a literal panel_control event; `never` only skips naming the voice-event union in the test.
    expect(voiceEventDiagnosticData({ type: 'panel_control', panel: 'conversation', op: 'hide' } as never)).toEqual({
      panel: 'conversation', op: 'hide',
    });
  });
});

describe('the Client Core passes the panel word to the skin', () => {
  test('DIRECTOR07: ordinary panel control never opts a skin into native Admin guidance', async () => {
    const { socket, events } = await bindPanelClient(true);
    expect(declared(socket.sentJson())).not.toContain('reply_guide');
    const guide = { type: 'panel_control', panel: 'reply_guide', op: 'show' };
    expect(panelControlEvent(guide)).toBeNull();
    socket.receive(guide);
    await flushHarnessTick();
    expect(events.filter((event) => event.type === 'panel_control')).toEqual([]);
  });

  test('a skin that declared the feature gets each word as one event', async () => {
    const { socket, events } = await bindPanelClient(true);
    expect(declared(socket.sentJson())).toContain(PANEL_CONTROL_FEATURE);
    const word = { type: 'panel_control', panel: 'conversation', op: 'hide' };
    socket.receive(word); await flushHarnessTick();
    socket.receive({ ...word, op: 'toggle' }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'panel_control')).toEqual([word]);
  });

  test('a skin that did not declare it neither declares nor hears it', async () => {
    const { socket, events } = await bindPanelClient(false);
    expect(declared(socket.sentJson())).not.toContain(PANEL_CONTROL_FEATURE);
    socket.receive({ type: 'panel_control', panel: 'conversation', op: 'show' }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'panel_control')).toEqual([]);
  });
});
