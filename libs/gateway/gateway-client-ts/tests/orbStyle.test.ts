import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { ORB_STYLE_FEATURE, ORB_STYLE_LABS_FEATURE, orbStyleEvent } from '../src/index';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// "change the orb to phosphor" — the gateway's orb_style verb sends the registry id to a skin whose
// hello declared `orb_style` (the Glyph); the Core emits it as one `orb_style` event, and only for a skin that asked.
// These fakes are a socket, not a gateway.

describe('orbStyleEvent', () => {
  test('a registry id passes; anything else is dropped', () => {
    expect(orbStyleEvent({ type: 'orb_style', style: 'phosphor' })).toEqual({ type: 'orb_style', style: 'phosphor' });
    expect(orbStyleEvent({ type: 'orb_style', style: 'classic' })).toEqual({ type: 'orb_style', style: 'classic' });
    for (const style of ['', 'Phosphor', 'shdr 23', 'a/b', 'x'.repeat(33), 23, null]) {
      expect(orbStyleEvent({ type: 'orb_style', style })).toBeNull();
    }
    expect(orbStyleEvent(null)).toBeNull();
  });
});

function openOrbClient(orbStyle: boolean, orbStyleLabs?: boolean) {
  return createOpenedClient({
    clientId: 'orb-style',
    clientOptions: {
      model: 'm',
      reconnectInitialDelayMs: 0,
      reconnectJitter: () => 0,
      orbStyle,
      ...(orbStyleLabs === undefined ? {} : { orbStyleLabs }),
    },
  });
}

async function bindOrbClient(orbStyle: boolean, orbStyleLabs?: boolean) {
  const opened = openOrbClient(orbStyle, orbStyleLabs);
  await completeHarnessHandshake(opened.socket, { features: ['presence', 'orb_style'] });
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

describe('the Client Core passes the voice verb\'s orb style to the skin', () => {
  test('a skin that declared the feature gets the registry id as one event', async () => {
    const { socket, events } = await bindOrbClient(true);
    expect(declared(socket.sentJson())).toContain(ORB_STYLE_FEATURE);
    socket.receive({ type: 'orb_style', style: 'phosphor' }); await flushHarnessTick();
    socket.receive({ type: 'orb_style', style: 'not an id' }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'orb_style')).toEqual([{ type: 'orb_style', style: 'phosphor' }]);
  });

  test('a skin that did not declare it neither declares nor hears it', async () => {
    const { socket, events } = await bindOrbClient(false);
    expect(declared(socket.sentJson())).not.toContain(ORB_STYLE_FEATURE);
    socket.receive({ type: 'orb_style', style: 'dither' }); await flushHarnessTick();
    expect(events.filter((event) => event.type === 'orb_style')).toEqual([]);
  });
});

// the Glyph's Labs switch reaches the gateway's verb as `orb_style_labs` in the hello.
describe('the hello says the skin\'s Labs switch beside the orb', () => {
  test('Labs on declares orb_style_labs; off, or no orb, does not', async () => {
    expect(declared((await bindOrbClient(true, true)).socket.sentJson())).toEqual(expect.arrayContaining([ORB_STYLE_FEATURE, ORB_STYLE_LABS_FEATURE]));
    expect(declared((await bindOrbClient(true)).socket.sentJson())).not.toContain(ORB_STYLE_LABS_FEATURE);
    expect(declared((await bindOrbClient(false, true)).socket.sentJson())).not.toContain(ORB_STYLE_LABS_FEATURE);
  });

  test('a switch before the hello is the hello\'s', async () => {
    const on = openOrbClient(true, false);
    on.client.setOrbStyleLabs(true);
    await completeHarnessHandshake(on.socket, { features: ['presence', 'orb_style'] });
    expect(declared(on.socket.sentJson())).toContain(ORB_STYLE_LABS_FEATURE);

    const off = openOrbClient(true, true);
    off.client.setOrbStyleLabs(false);
    await completeHarnessHandshake(off.socket, { features: ['presence', 'orb_style'] });
    expect(declared(off.socket.sentJson())).not.toContain(ORB_STYLE_LABS_FEATURE);
  });
});
