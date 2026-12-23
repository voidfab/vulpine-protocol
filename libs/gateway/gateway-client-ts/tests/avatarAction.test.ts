import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// See docs/contracts/avatar-action.v1.md: the Client Core hands the
// skin each routed `avatar_action` its own declaration applies (an
// unsupported one is traced only), and sends the operator's one action
// (`vulpine-glyphctl avatar`) as an `avatar_action` control. A fake socket, not a
// gateway qualification.

// the gateway offers `avatar_action` in its hello (GATEWAY_FEATURES).
const AVATAR_FEATURES = ['avatar_action'];

async function bindAvatarClient() {
  const traces: Array<{ event: string; data?: object }> = [];
  const opened = createOpenedClient({
    clientId: 'avatar',
    clientOptions: {
      model: 'm',
      onTrace: (event, data) => { traces.push({ event, data }); },
      avatarActions: ['set_state', 'play_animation', 'clear'],
      avatarVocabulary: { play_animation: ['idle', 'error', 'affection'] },
    },
  });
  await completeHarnessHandshake(opened.socket, { features: AVATAR_FEATURES });
  return { ...opened, traces };
}

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core and avatar actions', () => {
  test('the hello publishes the vocabulary beside the verbs', async () => {
    const { socket } = await bindAvatarClient();
    const helloFrame = socket.sentJson().find(
      (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello',
    );
    const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
    expect(typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'avatar_actions') : undefined)
      .toEqual(['set_state', 'play_animation', 'clear']);
    expect(typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'avatar_vocabulary') : undefined)
      .toEqual({ play_animation: ['idle', 'error', 'affection'] });
  });

  test('an applied action reaches the skin; an unsupported one is traced only', async () => {
    const { socket, events, traces } = await bindAvatarClient();
    const routed = { type: 'play_animation', animation: 'error', intensity: 1, queue: 'replace', source: 'contextual_fallback' };
    socket.receive({ type: 'avatar_action', action: routed }); await flushHarnessTick();
    socket.receive({ type: 'avatar_action', action: { type: 'play_animation', animation: 'dance' } }); await flushHarnessTick();
    socket.receive({ type: 'avatar_action', action: { type: 'set_expression', expression: 'happy' } }); await flushHarnessTick();
    const drawn = events.filter((event) => event.type === 'avatar_action');
    expect(drawn).toEqual([{ type: 'avatar_action', action: routed, receipt: { outcome: 'applied', verb: 'play_animation', argument: 'error' } }]);
    expect(traces.filter((row) => row.event === 'avatar_action_received')).toHaveLength(3);
  });

  test('the operator action goes out as one control; a non-object is never sent', async () => {
    const { client, socket } = await bindAvatarClient();
    expect(client.sendAvatarAction({ type: 'set_state', state: 'thinking' })).toBe(true);
    const actions = () => socket.sentJson().filter(
      (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'avatar_action',
    );
    expect(actions()).toEqual([
      { type: 'avatar_action', action: { type: 'set_state', state: 'thinking' } },
    ]);
    expect(Reflect.apply(client.sendAvatarAction, client, [['clear']])).toBe(false);
    expect(Reflect.apply(client.sendAvatarAction, client, [null])).toBe(false);
    expect(actions()).toHaveLength(1);
  });
});
