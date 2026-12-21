import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// (the avatar round 3) through the Client Core: the
// per-action wire receipt, the re-declared vocabulary, `sendAvatarAction`'s
// other session, and `img_under_pass` only to a gateway that reads it. These
// fakes are a socket, not a gateway qualification.

const ROUND3 = ['presence', 'rig_report', 'avatar_action', 'avatar_receipt', 'avatar_redeclare', 'rig_decode_under_pass'];
const OLDER_FEATURES = ['presence', 'rig_report', 'avatar_action'];

const AVATAR_CLIENT_OPTIONS = {
  model: 'm',
  reconnectInitialDelayMs: 0,
  reconnectJitter: () => 0,
  avatarActions: ['play_animation', 'clear'],
  avatarVocabulary: { play_animation: ['idle', 'error'], presence_draws_tools: true },
};

const ofType = (frames: unknown[], type: string) => frames.filter(
  (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === type,
);

async function bindAvatarClient(features: string[] = ROUND3) {
  const opened = createOpenedClient({
    clientId: 'fox',
    clientOptions: AVATAR_CLIENT_OPTIONS,
  });
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the per-action avatar receipt', () => {
  test('each sent action is answered by its id: drawn, or refused with its reason', async () => {
    const { socket } = await bindAvatarClient();
    socket.receive({ type: 'avatar_action', action: { type: 'play_animation', animation: 'error' }, action_id: 'avatar-1' }); await flushHarnessTick();
    socket.receive({ type: 'avatar_action', action: { type: 'play_animation', animation: 'moonwalk' }, action_id: 'avatar-2' }); await flushHarnessTick();
    socket.receive({ type: 'avatar_action', action: { type: 'set_state', state: 'idle' }, action_id: 'avatar-3' }); await flushHarnessTick();
    expect(ofType(socket.sentJson(), 'avatar_receipt')).toEqual([
      { type: 'avatar_receipt', action_id: 'avatar-1', verb: 'play_animation', outcome: 'drawn' },
      { type: 'avatar_receipt', action_id: 'avatar-2', verb: 'play_animation', outcome: 'refused', reason: 'unknown_argument' },
      { type: 'avatar_receipt', action_id: 'avatar-3', verb: 'set_state', outcome: 'refused', reason: 'undeclared' },
    ]);
  });

  test('a skin with no rig on screen refuses an applied action as no_rig', async () => {
    const { client: voice, socket } = await bindAvatarClient();
    voice.setAvatarRigPresent(false);
    socket.receive({ type: 'avatar_action', action: { type: 'clear' }, action_id: 'avatar-9' }); await flushHarnessTick();
    expect(ofType(socket.sentJson(), 'avatar_receipt')).toEqual([
      { type: 'avatar_receipt', action_id: 'avatar-9', verb: 'clear', outcome: 'refused', reason: 'no_rig' },
    ]);
  });

  test('no id (an older gateway) or a gateway that does not offer it gets no receipt', async () => {
    const { socket } = await bindAvatarClient();
    socket.receive({ type: 'avatar_action', action: { type: 'clear' } }); await flushHarnessTick();
    expect(ofType(socket.sentJson(), 'avatar_receipt')).toEqual([]);
    const { socket: olderSocket } = await bindAvatarClient(OLDER_FEATURES);
    olderSocket.receive({ type: 'avatar_action', action: { type: 'clear' }, action_id: 'avatar-1' }); await flushHarnessTick();
    expect(ofType(olderSocket.sentJson(), 'avatar_receipt')).toEqual([]);
  });
});

describe('the re-declared vocabulary', () => {
  test('a changed vocabulary is sent once to a bound gateway, and the next hello declares it', async () => {
    const { client: voice, socket } = await bindAvatarClient();
    const pounce = { play_animation: ['idle', 'pounce'], presence_draws_tools: true };
    expect(voice.redeclareAvatarVocabulary(pounce)).toBe(true);
    expect(voice.redeclareAvatarVocabulary({ ...pounce, play_animation: [...pounce.play_animation] })).toBe(false);
    expect(ofType(socket.sentJson(), 'avatar_redeclare')).toEqual([{ type: 'avatar_redeclare', vocabulary: pounce }]);
    // The kept vocabulary judges the next action's receipt.
    socket.receive({ type: 'avatar_action', action: { type: 'play_animation', animation: 'pounce' }, action_id: 'avatar-4' }); await flushHarnessTick();
    expect(ofType(socket.sentJson(), 'avatar_receipt').at(-1)).toMatchObject({ action_id: 'avatar-4', outcome: 'drawn' });
  });

  test('a vocabulary changed before the bind is what the hello declares', async () => {
    const { client: voice, socket } = createOpenedClient({
      clientId: 'fox',
      clientOptions: AVATAR_CLIENT_OPTIONS,
    });
    const pounce = { play_animation: ['idle', 'pounce'], presence_draws_tools: true };
    expect(voice.redeclareAvatarVocabulary(pounce)).toBe(false);
    await completeHarnessHandshake(socket, { features: ROUND3 });
    const helloFrame = ofType(socket.sentJson(), 'hello')[0];
    const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
    const vocab: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'avatar_vocabulary') : null;
    expect(vocab).toEqual(pounce);
    expect(ofType(socket.sentJson(), 'avatar_redeclare')).toEqual([]);
  });

  test('to a gateway that does not offer it, nothing is sent', async () => {
    const { client: voice, socket } = await bindAvatarClient(OLDER_FEATURES);
    expect(voice.redeclareAvatarVocabulary({ play_animation: ['pounce'] })).toBe(false);
    expect(ofType(socket.sentJson(), 'avatar_redeclare')).toEqual([]);
  });
});

describe('sendAvatarAction to another session', () => {
  test('a valid session id rides the control; none is the session\'s own rig; an invalid id fails closed', async () => {
    const { client: voice, socket } = await bindAvatarClient();
    expect(voice.sendAvatarAction({ type: 'clear' }, 'vigil-session')).toBe(true);
    expect(voice.sendAvatarAction({ type: 'clear' })).toBe(true);
    expect(voice.sendAvatarAction({ type: 'clear' }, 'x'.repeat(65))).toBe(false);
    expect(voice.sendAvatarAction({ type: 'clear' }, 'vigil\u202esession')).toBe(false);
    expect(ofType(socket.sentJson(), 'avatar_action')).toEqual([
      { type: 'avatar_action', action: { type: 'clear' }, session_id: 'vigil-session' },
      { type: 'avatar_action', action: { type: 'clear' } },
    ]);
  });
});

describe('img_under_pass on the rig report', () => {
  test('a gateway that reads the word gets it; an older one reads img', async () => {
    const { client: voice, socket } = await bindAvatarClient();
    voice.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img_under_pass' });
    expect(ofType(socket.sentJson(), 'rig_report').at(-1)).toMatchObject({ decode: 'img_under_pass' });
    const { client: older, socket: olderSocket } = await bindAvatarClient(OLDER_FEATURES);
    older.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img_under_pass' });
    expect(ofType(olderSocket.sentJson(), 'rig_report').at(-1)).toMatchObject({ decode: 'img' });
  });
});
