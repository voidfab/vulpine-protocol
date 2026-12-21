import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import type { VoiceGatewayClientOptions } from '../src/index';
import {
  completeHarnessHandshake,
  createOpenedClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the text-only frontend contract on the
// Client Core. A skin declares `kind`, `role` and `audio: null`; the Core
// binds it on a receipt with no binary audio, tags a typed line with the
// skin's id and relays the echoed id, and publishes the brain's ask-back
// frames as `brain_ui_request` / `brain_ui_answered` events. These fakes are
// a socket, not a gateway qualification.

const TEXT_ONLY: Partial<VoiceGatewayClientOptions> = { kind: 'vigil', role: 'ui', audio: null };

async function opened(options: Partial<VoiceGatewayClientOptions>, binaryAudio: boolean) {
  const { client, socket, events } = createOpenedClient({
    clientId: 'tui',
    clientOptions: { model: 'm', url: 'ws://127.0.0.1:8780', ...options },
  });
  await completeHarnessHandshake(socket, { binaryAudio });
  return { client, socket, events };
}

function helloCapabilities(frames: unknown[]): object {
  const helloFrame = frames.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const capabilities = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  if (typeof capabilities !== 'object' || capabilities === null || Array.isArray(capabilities)) {
    throw new Error('no hello capabilities sent');
  }
  return capabilities;
}

const hasFrameType = (frames: unknown[], type: string) =>
  frames.some((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === type);

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core as a text-only frontend', () => {
  test('the hello declares the kind, the role and no audio, and binds without binary audio', async () => {
    const { socket } = await opened(TEXT_ONLY, false);
    const sent = socket.sentJson();
    const capabilities = helloCapabilities(sent);
    expect(Reflect.get(capabilities, 'kind')).toBe('vigil');
    expect(Reflect.get(capabilities, 'role')).toBe('ui');
    expect(Reflect.get(capabilities, 'audio')).toBeNull();
    expect(hasFrameType(sent, 'start_session')).toBe(true);
    expect(socket.closes).toEqual([]);
  });

  test('a receipt that offers binary audio to a text-only skin is refused', async () => {
    const { socket, events } = await opened(TEXT_ONLY, true);
    expect(hasFrameType(socket.sentJson(), 'start_session')).toBe(false);
    expect(events.some((event) => event.type === 'error' && event.message.includes('incompatible capability receipt'))).toBe(true);
  });

  test('the default hello is still the overlay Glyph with PCM', async () => {
    const { socket } = await opened({}, true);
    const sent = socket.sentJson();
    const capabilities = helloCapabilities(sent);
    expect(Reflect.get(capabilities, 'kind')).toBe('overlay');
    expect(Reflect.get(capabilities, 'role')).toBe('full');
    expect(Reflect.get(capabilities, 'audio')).toMatchObject({ input_pcm: true, output_pcm: true, sample_rates_hz: [24000] });
    expect(hasFrameType(sent, 'start_session')).toBe(true);
  });

  test('a typed line carries the skin id and the echoed transcript relays it', async () => {
    const { client, socket, events } = await opened(TEXT_ONLY, false);
    expect(client.sendUtterance('what time is it', { utteranceId: 'tui-1' })).toBe(true);
    expect(socket.sentJson().at(-1)).toEqual({ type: 'text_utterance', text: 'what time is it', utterance_id: 'tui-1' });
    expect(client.sendUtterance('plain')).toBe(true);
    expect(socket.sentJson().at(-1)).toEqual({ type: 'text_utterance', text: 'plain' });
    const before = socket.sentRaw.length;
    expect(client.sendUtterance('bad id', { utteranceId: 'has space' })).toBe(false);
    expect(socket.sentRaw.length).toBe(before);

    socket.receive({ type: 'user_transcript', session_id: 's1', text: 'what time is it', final: true, confidence: 1, utterance_id: 'tui-1' });
    socket.receive({ type: 'user_transcript', session_id: 's1', text: 'spoken', final: true, confidence: null });
    await flushHarnessTick();
    const transcripts = events.filter((event) => event.type === 'user_transcript');
    expect(transcripts[0]).toMatchObject({ text: 'what time is it', utteranceId: 'tui-1' });
    expect('utteranceId' in transcripts[1]!).toBe(false);
  });

  test("the brain's ask-back frames are Core events", async () => {
    const { socket, events } = await opened(TEXT_ONLY, false);
    socket.receive({ type: 'brain_ui_request', method: 'confirm', title: 'Delete the draft?', options: ['yes', 'no'], timeout_ms: 30000 });
    socket.receive({ type: 'brain_ui_answered', method: 'confirm', outcome: 'confirmed', answered_by: 'text' });
    await flushHarnessTick();
    expect(events.filter((event) => event.type.startsWith('brain_ui'))).toEqual([
      { type: 'brain_ui_request', method: 'confirm', title: 'Delete the draft?', options: ['yes', 'no'], timeoutMs: 30000 },
      { type: 'brain_ui_answered', method: 'confirm', outcome: 'confirmed', answeredBy: 'text' },
    ]);
  });
});
