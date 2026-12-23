import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import type { ClientOwnerReceipt } from '@voidfab/vulpine-protocol';
import { subscribeWebPush, unsubscribeWebPush, webPushMissing, type PushRegistration, type VoiceGatewayClient } from '../src/index';
import { webPushKeyBytes, webPushKeyEvent } from '../src/webPush';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  harnessSockets,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// See docs/contracts/reach-web-push.v1.md: a skin that sets `webPush` declares the three
// features, is handed the gateway's key, registers its subscription, says when a reply arrived whole, and asks a
// cut-off reply back when it returns as the same owner. These fakes are a socket and a push manager.

// SAFETY: the committed hello fixture; libs/gateway/gateway-protocol/tests/hello_fixture.rs holds its shape.
const fixture = JSON.parse(
  readFileSync(new URL('./fixtures/hello-capability.v1.json', import.meta.url), 'utf8'),
) as { server_hello: { features: string[] } };

const receipt = (generation: number): ClientOwnerReceipt => ({
  owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101', resume_token: '01'.repeat(32), lease_generation: generation,
});
/** An uncompressed P-256 point's shape: 0x04 and 64 bytes, base64url. */
const KEY = Buffer.from([4, ...Array.from({ length: 64 }, (_, at) => at)]).toString('base64url');

type HarnessSock = ReturnType<typeof harnessSockets>[number];

let saved: ClientOwnerReceipt | null;

function start(options: { webPush?: boolean; resumeReplies?: boolean } = { webPush: true, resumeReplies: true }) {
  const { client: voice, events } = createOpenedClient({
    clientId: 'web-push',
    clientOptions: {
      model: 'm',
      url: 'ws://127.0.0.1:8780',
      ownerStore: { load: () => saved, save: (_gateway, value) => { saved = value; }, clear: () => { saved = null; } },
      reconnectJitter: () => 1,
      ...options,
    },
  });
  return { voice, events };
}

/** Open the newest socket and admit it as lease `generation`. */
async function admit(generation: number, features: string[] = fixture.server_hello.features) {
  const socket = harnessSockets().at(-1)!;
  socket.onopen?.();
  await completeHarnessHandshake(socket, { owner: receipt(generation), features });
  return socket;
}

/** The socket goes with no close frame, and the client dials again. */
async function dropAndReturn(voice: VoiceGatewayClient, socket: HarnessSock, generation: number, features?: string[]) {
  socket.close();
  socket.onclose?.();
  voice.connect();
  return admit(generation, features);
}

function receiveChunk(socket: HarnessSock, turnId: string, index: number) {
  const pcm = new Uint8Array([1, 0, 2, 0]);
  socket.receive({ type: 'audio_chunk', turn_id: turnId, index: String(index), byte_len: pcm.byteLength, sample_rate_hz: 24000, channels: 1 });
  socket.receiveRaw(pcm.buffer);
}

const framesOf = (socket: HarnessSock, type: string) =>
  socket.sentJson().filter((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === type);

const frameTypes = (socket: HarnessSock) =>
  socket.sentJson().map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));

beforeEach(() => {
  installHarnessGlobals();
  saved = null;
});
afterEach(restoreHarnessGlobals);

describe('a skin that asked for Web Push (R7)', () => {
  test('each switch declares its own features, and a skin that set neither declares none of them', async () => {
    const ours = ['web_push', 'resume_playback', 'playback_received'];
    const declared = async (options: { webPush?: boolean; resumeReplies?: boolean }) => {
      start(options);
      const socket = await admit(1);
      const hello = framesOf(socket, 'hello')[0];
      const caps = typeof hello === 'object' && hello !== null ? Reflect.get(hello, 'capabilities') : null;
      const features = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
      return Array.isArray(features) ? features.filter((name) => typeof name === 'string' && ours.includes(name)) : [];
    };
    expect(await declared({ webPush: true, resumeReplies: true })).toEqual(ours);
    expect(await declared({ webPush: true })).toEqual(['web_push']);
    expect(await declared({ resumeReplies: true })).toEqual(['resume_playback', 'playback_received']);
    expect(await declared({})).toEqual([]);
  });

  test('a skin that only registers never tracks a reply or asks one back', async () => {
    const { voice } = start({ webPush: true });
    const first = await admit(1);
    receiveChunk(first, 'turn-1', 0);
    await flushHarnessTick();
    first.receive({ type: 'turn_audio_completed', turn_id: 'turn-1', asked_question: false });
    await flushHarnessTick();
    expect(framesOf(first, 'playback_received')).toEqual([]);
    const second = await dropAndReturn(voice, first, 2);
    expect(frameTypes(second)).toEqual(['hello', 'start_session']);
  });

  test('is handed the key, and registers or clears its subscription as a webpush wake token', async () => {
    const { voice, events } = start();
    const socket = await admit(1);
    socket.receive({ type: 'web_push_key', key: KEY });
    socket.receive({ type: 'web_push_key', key: 'not-a-key' });
    await flushHarnessTick();
    expect(events.filter((event) => event.type === 'web_push_key')).toEqual([{ type: 'web_push_key', key: KEY }]);

    expect(voice.registerWebPush('https://fcm.googleapis.com/fcm/send/abc')).toBe(true);
    expect(voice.registerWebPush(null)).toBe(true);
    expect(framesOf(socket, 'wake_token')).toEqual([
      { type: 'wake_token', kind: 'webpush', token: 'https://fcm.googleapis.com/fcm/send/abc' },
      { type: 'wake_token', kind: 'webpush', token: null },
    ]);
  });

  test('sends nothing to a gateway that does not offer it, and nothing from a skin that did not ask', async () => {
    const { voice, events } = start();
    const older = await admit(1, fixture.server_hello.features.filter((name) => name !== 'web_push'));
    expect(voice.registerWebPush('https://fcm.googleapis.com/fcm/send/abc')).toBe(false);
    expect(framesOf(older, 'wake_token')).toEqual([]);

    const plain = start({});
    const socket = await admit(1);
    socket.receive({ type: 'web_push_key', key: KEY });
    await flushHarnessTick();
    expect(plain.voice.registerWebPush('https://fcm.googleapis.com/fcm/send/abc')).toBe(false);
    expect(framesOf(socket, 'wake_token')).toEqual([]);
    expect([...events, ...plain.events].some((event) => event.type === 'web_push_key')).toBe(false);
  });

  test('says a reply arrived whole once, with one past its last chunk', async () => {
    start();
    const socket = await admit(1);
    receiveChunk(socket, 'turn-1', 0);
    receiveChunk(socket, 'turn-1', 1);
    receiveChunk(socket, 'turn-1', 2);
    await flushHarnessTick();
    socket.receive({ type: 'turn_audio_completed', turn_id: 'turn-1', asked_question: false });
    socket.receive({ type: 'turn_audio_completed', turn_id: 'turn-1', asked_question: false });
    socket.receive({ type: 'turn_audio_completed', turn_id: 'another', asked_question: false });
    await flushHarnessTick();
    expect(framesOf(socket, 'playback_received')).toEqual([{ type: 'playback_received', turn_id: 'turn-1', next_seq: 3 }]);
  });

  test('asks a cut-off reply back from its cursor on the return, before the session starts', async () => {
    const { voice, events } = start();
    const first = await admit(1);
    receiveChunk(first, 'turn-1', 0);
    receiveChunk(first, 'turn-1', 1);
    await flushHarnessTick();
    const second = await dropAndReturn(voice, first, 2);
    expect(frameTypes(second)).toEqual(['hello', 'resume_playback', 'start_session']);
    expect(framesOf(second, 'resume_playback')).toEqual([{ type: 'resume_playback', turn_id: 'turn-1', next_seq: 2 }]);
    expect(events.at(-1)).toEqual({ type: 'playback_resume', state: 'started', turnId: 'turn-1' });

    // The rest arrives as audio of the same turn, then the gateway's closing answer.
    receiveChunk(second, 'turn-1', 2);
    second.receive({ type: 'playback_resumed', turn_id: 'turn-1', next_seq: 2, through_seq: 2, replayed: 1 });
    await flushHarnessTick();
    const audio = events.filter((event) => event.type === 'audio_pcm');
    expect(audio.map((event) => event.index)).toEqual([0, 1, 2]);
    expect(events.at(-1)).toEqual({ type: 'playback_resume', state: 'finished', turnId: 'turn-1', replayed: 1 });

    // Asked once: the replayed turn leaves no cursor behind for the next return.
    const third = await dropAndReturn(voice, second, 3);
    expect(framesOf(third, 'resume_playback')).toEqual([]);
  });

  test('a refusal is said with its reason and nothing more is asked', async () => {
    const { voice, events } = start();
    const first = await admit(1);
    receiveChunk(first, 'turn-1', 0);
    await flushHarnessTick();
    const second = await dropAndReturn(voice, first, 2);
    second.receive({ type: 'playback_resume_refused', turn_id: 'turn-1', reason: 'ring_expired' });
    await flushHarnessTick();
    expect(events.at(-1)).toEqual({ type: 'playback_resume', state: 'refused', turnId: 'turn-1', reason: 'ring_expired' });
  });

  test('a whole reply, a cut one and a fresh owner ask nothing back', async () => {
    const whole = start();
    const first = await admit(1);
    receiveChunk(first, 'turn-1', 0);
    await flushHarnessTick();
    first.receive({ type: 'turn_audio_completed', turn_id: 'turn-1', asked_question: false });
    await flushHarnessTick();
    expect(framesOf(await dropAndReturn(whole.voice, first, 2), 'resume_playback')).toEqual([]);

    saved = null;
    const cut = start();
    const playing = await admit(1);
    receiveChunk(playing, 'turn-2', 0);
    await flushHarnessTick();
    playing.receive({ type: 'audio_reset', reason: 'barge_in' });
    await flushHarnessTick();
    expect(framesOf(await dropAndReturn(cut.voice, playing, 2), 'resume_playback')).toEqual([]);

    // The owner's receipt is gone (a gateway restart quarantined it): the hello is fresh, so nothing is held.
    saved = null;
    const fresh = start();
    const before = await admit(1);
    receiveChunk(before, 'turn-3', 0);
    await flushHarnessTick();
    saved = null;
    const after = await dropAndReturn(fresh.voice, before, 1);
    const hello = framesOf(after, 'hello')[0];
    const owner = typeof hello === 'object' && hello !== null ? Reflect.get(hello, 'owner') : null;
    expect(typeof owner === 'object' && owner !== null ? Reflect.get(owner, 'mode') : undefined).toBe('fresh');
    expect(framesOf(after, 'resume_playback')).toEqual([]);
  });
});

describe('the browser side of a subscription', () => {
  test('the key is 65 bytes starting 0x04, and anything else is refused', () => {
    const bytes = webPushKeyBytes(KEY);
    expect([bytes.length, bytes[0], bytes[64]]).toEqual([65, 4, 63]);
    expect(webPushKeyEvent({ type: 'web_push_key', key: KEY })).toEqual({ type: 'web_push_key', key: KEY });
    for (const bad of ['', 'short', `${KEY}A`, KEY.replace('B', '+'), 42, null]) {
      expect(webPushKeyEvent({ key: bad })).toBeNull();
    }
    const compressed = Buffer.from([2, ...Array.from({ length: 64 }, () => 7)]).toString('base64url');
    expect(() => webPushKeyBytes(compressed)).toThrow('web_push_key_invalid');
  });

  test('a page says what it lacks', () => {
    const whole = { isSecureContext: true, navigator: { serviceWorker: {} }, PushManager() {}, Notification() {} };
    expect(webPushMissing(whole)).toBeNull();
    expect(webPushMissing({ ...whole, isSecureContext: false })).toBe('insecure');
    expect(webPushMissing({ ...whole, navigator: {} })).toBe('no_service_worker');
    expect(webPushMissing({ ...whole, PushManager: undefined })).toBe('no_push');
    expect(webPushMissing({ ...whole, Notification: undefined })).toBe('no_notifications');
  });

  test('a subscription under the same key is kept, and one under another key is replaced', async () => {
    const calls: string[] = [];
    const subscription = (endpoint: string, key: Uint8Array<ArrayBuffer>) => ({
      endpoint, options: { applicationServerKey: key.buffer },
      unsubscribe: async () => { calls.push(`unsubscribe ${endpoint}`); held = null; return true; },
    });
    let held: ReturnType<typeof subscription> | null = null;
    const registration: PushRegistration = { pushManager: {
      getSubscription: async () => held,
      subscribe: async (options) => {
        calls.push(`subscribe visible=${options.userVisibleOnly}`);
        held = subscription('https://push.example/new', options.applicationServerKey);
        return held;
      },
    } };

    expect(await subscribeWebPush(registration, KEY)).toBe('https://push.example/new');
    expect(await subscribeWebPush(registration, KEY)).toBe('https://push.example/new');
    expect(calls).toEqual(['subscribe visible=true']);

    held = subscription('https://push.example/old', new Uint8Array(65).fill(9));
    expect(await subscribeWebPush(registration, KEY)).toBe('https://push.example/new');
    expect(calls.slice(1)).toEqual(['unsubscribe https://push.example/old', 'subscribe visible=true']);

    expect(await unsubscribeWebPush(registration)).toBe(true);
    expect(await unsubscribeWebPush(registration)).toBe(false);
  });
});
