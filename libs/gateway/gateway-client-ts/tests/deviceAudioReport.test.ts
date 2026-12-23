import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import type { DeviceAudioReport } from '@voidfab/vulpine-protocol';
import { deviceAudioReportControl } from '../src/presentation/deviceAudioReport';
import {
  completeHarnessHandshake,
  createOpenedClient,
  harnessSockets,
  harnessWindowTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// a skin's word on its audio device reaches the gateway as the `device_audio_report`
// control, behind the hello feature of the same name: the Glyph declares it, and the Core sends the frame only to a
// gateway whose hello offered it, the latest one, again after every bind. These fakes are a socket, not a gateway.

const report: DeviceAudioReport = { class: 'laptop', path: 'bluetooth', voice_processing: true, install: '7c1e09ab-5d2f' };
const DEVICE_AUDIO_FEATURES = ['presence', 'device_audio_report'];
const OLDER_FEATURES = ['presence', 'sidecar_report'];

function openDeviceAudioClient(deviceAudioReport: boolean) {
  return createOpenedClient({
    clientId: 'device-audio',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, deviceAudioReport },
  });
}

async function bindDeviceAudioClient(deviceAudioReport: boolean, features: string[] = DEVICE_AUDIO_FEATURES) {
  const opened = openDeviceAudioClient(deviceAudioReport);
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

const reports = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'device_audio_report',
);
const declared = (sent: unknown[]): string[] => {
  const helloFrame = sent.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  const features: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
  return Array.isArray(features) ? features.filter((item): item is string => typeof item === 'string') : [];
};

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core reports its audio device', () => {
  test('a report with no path, left out or null, is the built-in one; an unknown path is refused', () => {
    const control = { type: 'device_audio_report', class: 'laptop', path: 'builtin' };
    for (const text of ['{"class":"laptop"}', '{"class":"laptop","path":null}']) {
      expect(deviceAudioReportControl(JSON.parse(text))).toEqual(control);
    }
    expect(deviceAudioReportControl(JSON.parse('{"class":"laptop","path":"hdmi"}'))).toBeNull();
  });

  test('the Glyph declares the feature; a report held before the bind goes once admitted, after start_session', async () => {
    const { client: voice, socket } = openDeviceAudioClient(true);
    expect(voice.reportDeviceAudio(report)).toBe(true);
    await completeHarnessHandshake(socket, { features: DEVICE_AUDIO_FEATURES });
    const sent = socket.sentJson();
    expect(declared(sent)).toContain('device_audio_report');
    const types = sent.map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));
    expect(types.indexOf('device_audio_report')).toBeGreaterThan(types.indexOf('start_session'));
    expect(reports(sent)).toEqual([{ type: 'device_audio_report', ...report }]);
  });

  test('each change goes once; an unchanged report is not sent again; a bad install id or class is refused', async () => {
    const { client: voice, socket } = await bindDeviceAudioClient(true);
    expect(voice.reportDeviceAudio(report)).toBe(true);
    expect(voice.reportDeviceAudio({ ...report })).toBe(true);
    expect(voice.reportDeviceAudio({ ...report, path: 'builtin' })).toBe(true);
    expect(voice.reportDeviceAudio({ ...report, install: 'MacBook Pro of the maintainer' })).toBe(false);
    expect(voice.reportDeviceAudio({ ...report, install: 'abc' })).toBe(false);
    // @ts-expect-error a class outside the closed words is what the gateway's bounds refuse
    expect(voice.reportDeviceAudio({ ...report, class: 'glasses' })).toBe(false);
    expect(reports(socket.sentJson()).map((frame) => Reflect.get(frame, 'path'))).toEqual(['bluetooth', 'builtin']);
  });

  test('every bind sends the latest report again (the gateway keeps a profile per connection)', async () => {
    const { client: voice, socket: first } = await bindDeviceAudioClient(true);
    voice.reportDeviceAudio(report);
    expect(reports(first.sentJson())).toHaveLength(1);
    first.readyState = 3;
    first.onclose?.();
    for (const fire of [...harnessWindowTimers().values()]) fire();
    const second = harnessSockets().at(-1)!;
    expect(second).not.toBe(first);
    second.onopen?.();
    await completeHarnessHandshake(second, { features: DEVICE_AUDIO_FEATURES });
    expect(reports(second.sentJson())).toEqual([{ type: 'device_audio_report', ...report }]);
  });

  test('a gateway whose hello does not offer device_audio_report is never sent one', async () => {
    const { client: voice, socket } = await bindDeviceAudioClient(true, OLDER_FEATURES);
    expect(voice.reportDeviceAudio(report)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });

  test('a client that did not declare the feature never sends it (the gateway would drop it)', async () => {
    const { client: voice, socket } = await bindDeviceAudioClient(false);
    expect(declared(socket.sentJson())).not.toContain('device_audio_report');
    expect(voice.reportDeviceAudio(report)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });
});
