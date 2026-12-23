import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import type { CaptureAttachment } from '@voidfab/vulpine-protocol';
import { OFFERED_FIELDS } from '../src/index';
import { createBoundClient, installHarnessGlobals, restoreHarnessGlobals } from './clientHarness';

// See docs/contracts/capture.v1.md: a capture rides the typed turn as
// `text_utterance { capture }`, and only to a gateway whose hello offers
// `capture_attachment` (an older one would drop the member and run the words
// alone). These fakes are a socket, not a gateway.

const fixture = /* SAFETY: test fixture JSON matches target schema */ JSON.parse(
  readFileSync(new URL('./fixtures/hello-capability.v1.json', import.meta.url), 'utf8'),
) as { server_hello: { features: string[] } };

const capture: CaptureAttachment = {
  manifest: {
    version: 1, id: 'cap-1-1', created_at_ms: 1, duration_ms: 0, target: { mode: 'region' },
    keyframes: [{ index: 1, t_ms: 0, file: 'frames/keyframe-01.png', width: 3136, height: 1960, ocr_text: 'make check failed', send: 'send/keyframe-01.jpg' }],
    marks: [{ kind: 'pin', t_ms: 0, keyframe: 1, points: [[10, 10]], label: '1' }],
    transcript: [],
    note: 'why is this red',
  },
  images: [{ keyframe: 1, mime_type: 'image/jpeg', width: 1568, height: 980, data: '/9j/' }],
};

const typed = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'text_utterance',
);

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('a capture on a typed turn (capture.v1)', () => {
  test('to a gateway that offers it: one text_utterance with the words and the capture', async () => {
    const { client: voice, socket } = await createBoundClient({
      clientId: 'capture-send',
      clientOptions: { model: 'm' },
      features: fixture.server_hello.features,
    });
    expect(voice.sendCapture('  why is this red ', capture)).toBe('sent');
    expect(typed(socket.sentJson())).toEqual([{ type: 'text_utterance', text: 'why is this red', capture }]);
    expect(voice.sendCapture('   ', capture)).toBe('sent');
    expect(Reflect.get(typed(socket.sentJson())[1]!, 'text')).toBe('Look at this.');
  });

  test('to an older gateway: nothing is sent and the caller is told why', async () => {
    const { client: voice, socket } = await createBoundClient({
      clientId: 'capture-send',
      clientOptions: { model: 'm' },
      features: fixture.server_hello.features.filter((f) => f !== 'capture_attachment'),
    });
    expect(voice.sendCapture('why is this red', capture)).toBe('not_offered');
    expect(typed(socket.sentJson())).toEqual([]);
  });

  test('the member is in the offered-fields table under the gateway feature', () => {
    expect(OFFERED_FIELDS['text_utterance.capture']).toBe('capture_attachment');
    expect(fixture.server_hello.features).toContain('capture_attachment');
  });
});
