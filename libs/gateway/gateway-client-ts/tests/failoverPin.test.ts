// (epic): a provider failover moves the session, not the pin. The gateway marks its
// `model_changed` `sticky: false`; Client Core then keeps the model it would have sent, so a reconnect binds the
// loadout's primary (luna) again instead of the failover target (sonnet).
import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol';
import { VoiceGatewayClient, type VoiceClientEvent } from '../src/index';
import {
  flushHarnessTick as flush,
  harnessSockets,
  installHarnessGlobals,
  registerHarnessClient,
  restoreHarnessGlobals,
  type HarnessSocket,
} from './clientHarness';

const receipt = { owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101', resume_token: '01'.repeat(32), lease_generation: 1 };
const hello = { type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true };
const accepted = (lease_generation: number) => ({
  type: 'capabilities_accepted', input_sample_rate_hz: 24000, input_channels: 1, binary_audio: true,
  owner: { ...receipt, lease_generation },
});
const mode = {
  requested: null, effective: 'radio', live: 'radio', schema_version: 1,
  policy_digest: 'ab'.repeat(32), source: 'builtin_default', apply_class: 'session_rebind', generation: 1,
} as const;
/** A session's start; each new session id is the receipt's next generation, as the gateway sends it. */
const started = (session_id: string, model: string | null, generation = 1) => ({
  type: 'session_started', session_id, continuity_id: `${session_id}-continuity`, model,
  interaction_mode: { ...mode, generation },
});
const LUNA = 'openai-codex/gpt-6-luna';
const SONNET = 'anthropic/claude-sonnet-5-5';
let saved: typeof receipt | null;

function client(model?: string) {
  const store = { load: () => saved, save: (_gateway: string, value: typeof receipt) => { saved = { ...value }; } };
  const instance = registerHarnessClient(new VoiceGatewayClient({
    clientId: 'fov2', agent: 'operator', url: 'ws://127.0.0.1:8780', ownerStore: store, reconnectJitter: () => 1,
    ...(model ? { model } : {}),
  }));
  instance.connect();
  harnessSockets().at(-1)!.onopen?.();
  return instance;
}
async function admit(socket: HarnessSocket, lease_generation: number) {
  socket.receive(hello); await flush();
  socket.receive(accepted(lease_generation)); await flush();
}
function startSession(socket: HarnessSocket) {
  return socket.sent.filter((frame) => frame.type === 'start_session').at(-1);
}
async function reconnect(instance: VoiceGatewayClient, lease_generation: number) {
  instance.disconnect(); instance.connect();
  const socket = harnessSockets().at(-1)!;
  await admit(socket, lease_generation);
  return startSession(socket);
}
/** The gateway's failover: the successor's session_started, then its model_changed. */
async function failover(socket: HarnessSocket, sticky: boolean | undefined) {
  socket.receive(started('fov2-two', SONNET, 2));
  socket.receive({ type: 'model_changed', model: SONNET, ...(sticky === undefined ? {} : { sticky }) });
  await flush();
}

beforeEach(() => {
  saved = null;
  installHarnessGlobals();
});
afterEach(restoreHarnessGlobals);

describe('a failover model_changed is not pinned', () => {
  test('a reconnect after a failover asks for the model it asked for before', async () => {
    const instance = client();
    const events: VoiceClientEvent[] = [];
    instance.onEvent((event) => { events.push(event); });
    const socket = harnessSockets()[0]!;
    await admit(socket, 1);
    expect(startSession(socket)).toMatchObject({ model: null });
    socket.receive(started('fov2-one', LUNA)); await flush();
    await failover(socket, false);
    // The frontend still hears where the brain is now.
    expect(events.filter((event) => event.type === 'model_changed')).toEqual([{ type: 'model_changed', model: SONNET, sticky: false }]);
    expect(events.filter((event) => event.type === 'session').at(-1)).toMatchObject({ model: SONNET });
    // A later frame naming the failover target does not pin it either (a rotation keeps the bound model).
    socket.receive(started('fov2-three', SONNET, 3)); await flush();
    expect(await reconnect(instance, 2)).toMatchObject({ type: 'start_session', model: LUNA });
  });

  test('an explicit pin survives the failover', async () => {
    const instance = client('xai/grok-4.6');
    const socket = harnessSockets()[0]!;
    await admit(socket, 1);
    expect(startSession(socket)).toMatchObject({ model: 'xai/grok-4.6' });
    socket.receive(started('fov2-one', 'xai/grok-4.6')); await flush();
    await failover(socket, false);
    expect(await reconnect(instance, 2)).toMatchObject({ model: 'xai/grok-4.6' });
  });

  test('a chosen switch still pins, as an older gateway frame without the field does', async () => {
    for (const sticky of [true, undefined]) {
      saved = null;
      const instance = client();
      const socket = harnessSockets().at(-1)!;
      await admit(socket, 1);
      socket.receive(started('fov2-one', LUNA)); await flush();
      await failover(socket, sticky);
      expect(await reconnect(instance, 2)).toMatchObject({ model: SONNET });
      instance.dispose();
    }
  });

  test('a chosen switch to the failover target after it pins it', async () => {
    const instance = client();
    const socket = harnessSockets()[0]!;
    await admit(socket, 1);
    socket.receive(started('fov2-one', LUNA)); await flush();
    await failover(socket, false);
    socket.receive({ type: 'model_changed', model: SONNET }); await flush();
    expect(await reconnect(instance, 2)).toMatchObject({ model: SONNET });
  });
});
