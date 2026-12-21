import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import {
  helloClientVersion,
  parseUpdateNeeded,
  type VoiceGatewayClientOptions,
} from '../src/index';
import {
  createOpenedClient,
  flushHarnessTick,
  harnessSockets,
  harnessWindowTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the hello's two-sided version floors on the Client Core. A skin that passes `clientVersion`
// declares it in its hello; a gateway that answers `update_needed` is not redialled (every redial would meet the same
// answer) and the skin gets a typed event to draw its Update needed card from. A skin that passes none sends no
// version (no floor), so nothing changes for it. These fakes are a socket, not a gateway qualification.

const gatewayHello = {
  type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true,
  gateway_version: '0.1.0', min_client: { glyph: '0.1.4' },
};

async function helloed(options: Partial<VoiceGatewayClientOptions>) {
  const { client, socket, events } = createOpenedClient({
    clientId: 'classic-glyph',
    clientOptions: { model: 'm', url: 'ws://127.0.0.1:8780', ...options },
  });
  socket.receive(gatewayHello);
  await flushHarnessTick();
  return { client, socket, events };
}

function sentHelloCapabilities(frames: unknown[]): object {
  const hello = frames.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  if (!hello || typeof hello !== 'object') throw new Error('no hello was sent');
  const capabilities = Reflect.get(hello, 'capabilities');
  if (!capabilities || typeof capabilities !== 'object' || Array.isArray(capabilities)) {
    throw new Error('no hello capabilities sent');
  }
  return capabilities;
}

const GLYPH = { product: 'glyph', version: '0.1.2', min_gateway: '0.1.0', update_via: 'sparkle' } as const;

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the hello version floors', () => {
  test('a skin with a clientVersion declares it in its hello', async () => {
    const { socket } = await helloed({ clientVersion: GLYPH });
    expect(Reflect.get(sentHelloCapabilities(socket.sentJson()), 'client_version')).toEqual(GLYPH);
  });

  test('a skin without one sends no version, so no floor applies (as before)', async () => {
    const { socket } = await helloed({});
    expect('client_version' in sentHelloCapabilities(socket.sentJson())).toBe(false);
  });

  test('update_needed holds the client: a typed event, the socket closed, no redial until retryAfterUpdate', async () => {
    const { client, socket, events } = await helloed({ clientVersion: GLYPH });
    const update = { type: 'update_needed', side: 'client', product: 'glyph', version: '0.1.2', floor: '0.1.4', update_via: 'sparkle' };
    socket.receive(update);
    await flushHarnessTick();
    expect(events.find((event) => event.type === 'update_needed')).toEqual({
      type: 'update_needed',
      update: { side: 'client', product: 'glyph', version: '0.1.2', floor: '0.1.4', update_via: 'sparkle' },
    });
    expect(socket.closes).toHaveLength(1);
    expect(socket.closes[0]?.[0] ?? 1000).toBe(1000);
    expect(client.updateNeeded?.floor).toBe('0.1.4');
    expect(events.some((event) => event.type === 'error')).toBe(false);
    const dialled = harnessSockets().length;
    for (const timer of [...harnessWindowTimers().values()]) timer();
    client.connect();
    expect(harnessSockets().length).toBe(dialled);
    client.retryAfterUpdate();
    expect(client.updateNeeded).toBeNull();
    expect(harnessSockets().length).toBe(dialled + 1);
  });

  test('an update_needed outside the hello, or outside its shape, is a protocol fault, not a hold', async () => {
    const { client, socket, events } = await helloed({ clientVersion: GLYPH });
    socket.receive({ type: 'update_needed', side: 'sideways', product: 'glyph', version: '1', floor: '2' });
    await flushHarnessTick();
    expect(client.updateNeeded).toBeNull();
    expect(events.some((event) => event.type === 'update_needed')).toBe(false);
    expect(socket.closes).toHaveLength(1);
    expect(socket.closes[0]?.[0]).toBe(4002);
  });

  test('the wire shapes are bounded; an unknown route reads as other', () => {
    expect(parseUpdateNeeded({ side: 'gateway', product: 'gateway', version: '0.1.0', floor: '0.2.0', update_via: 'gateway_app' }))
      .toEqual({ side: 'gateway', product: 'gateway', version: '0.1.0', floor: '0.2.0', update_via: 'gateway_app' });
    expect(parseUpdateNeeded({ side: 'client', product: 'phone', version: '0.1.0', floor: '0.2.0', update_via: 'app_store' })?.update_via)
      .toBe('other');
    expect(parseUpdateNeeded({ side: 'client', product: 'x'.repeat(40), version: '0.1.0', floor: '0.2.0' })).toBeNull();
    expect(parseUpdateNeeded(null)).toBeNull();
    expect(helloClientVersion(undefined)).toBeNull();
    expect(helloClientVersion({ product: ' glyph ', version: '0.1.4', update_via: 'sparkle' }))
      .toEqual({ product: 'glyph', version: '0.1.4', update_via: 'sparkle' });
    expect(helloClientVersion({ product: '', version: '0.1.4', update_via: 'sparkle' })).toBeNull();
  });
});
