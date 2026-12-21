import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import type { VoiceGatewayClient } from '../src/index';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  harnessSockets,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// a read and a tool call ride a bound session, not an open socket. Right after a reconnect the
// new socket opens before the gateway's hello and its capabilities_accepted; `startRead`, `readingControl` and
// `invokeTool` used to send there (their guard was readyState OPEN alone), so the frame was lost and vulpine-glyphctl waited
// out its timeout ("the gateway did not answer the reading command in time") instead of hearing "gateway not
// connected" at once. Every other control already waits for the accepted handshake. These fakes are a socket.

const fixture = /* SAFETY: test fixture JSON matches target schema */ JSON.parse(
  readFileSync(new URL('./fixtures/hello-capability.v1.json', import.meta.url), 'utf8'),
) as { server_hello: { features: string[] } };

const controlsOf = (frames: unknown[]) =>
  frames
    .map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined))
    .filter((type): type is string => type === 'start_read' || type === 'reading_control' || type === 'invoke_tool');

function opened() {
  const { client: voice, socket } = createOpenedClient({
    clientId: 'controls-before-accept',
    clientOptions: { model: 'm', url: 'ws://127.0.0.1:8780' },
  });
  return { voice, socket };
}

const tryAll = (voice: VoiceGatewayClient) => [
  voice.startRead({ text: 'a testbed page', requestId: 'r1' }),
  voice.readingControl('where', 'r2'),
  voice.invokeTool('pi_recall_window', { from: '00:00', to: '00:01' }, 't1'),
];

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('reads and tool calls wait for the accepted handshake', () => {
  test('an open socket before the gateway hello refuses them and sends nothing', () => {
    const { voice, socket } = opened();
    expect(tryAll(voice)).toEqual([false, false, false]);
    expect(controlsOf(socket.sentJson())).toEqual([]);
  });

  test('after the hello but before capabilities_accepted they are still refused', async () => {
    const { voice, socket } = opened();
    socket.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true, features: fixture.server_hello.features });
    await flushHarnessTick();
    expect(tryAll(voice)).toEqual([false, false, false]);
    expect(controlsOf(socket.sentJson())).toEqual([]);
  });

  test('once the handshake is accepted they go out', async () => {
    const { voice, socket } = opened();
    await completeHarnessHandshake(socket, { features: fixture.server_hello.features });
    expect(tryAll(voice)).toEqual([true, true, true]);
    expect(controlsOf(socket.sentJson())).toEqual(['start_read', 'reading_control', 'invoke_tool']);
  });

  test('a reconnect retires the accepted handshake: the successor socket refuses until it is accepted', async () => {
    const { voice, socket } = opened();
    await completeHarnessHandshake(socket, { features: fixture.server_hello.features });
    voice.disconnect();
    voice.connect();
    const successor = harnessSockets().at(-1)!;
    expect(successor).not.toBe(socket);
    successor.onopen?.();
    expect(tryAll(voice)).toEqual([false, false, false]);
    expect(controlsOf(successor.sentJson())).toEqual([]);
  });
});
