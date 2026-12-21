import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { CONTROL_CLASSES, OFFERED_CONTROLS } from '../src/offeredControls';
import { MEDIA_ROUTE_REPORT_FEATURE, mediaRouteReportControl, type MediaRouteHealth } from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  harnessSockets,
  harnessWindowTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// each media route's generation and lifecycle state reaches the session's Admin row as the
// `media_route_report` control, behind the hello feature `media_route_report`: the Glyph declares it, and the Core
// sends the frame only to a gateway whose hello offered it, the latest per route, again after every bind. These fakes
// are a socket, not a gateway.

const active: MediaRouteHealth = { route: 'microphone', generation: 3, state: 'active', selection: 'chosen' };

describe('mediaRouteReportControl', () => {
  test('a health becomes the frame; out of bounds is no frame', () => {
    expect(mediaRouteReportControl(active)).toEqual({
      type: 'media_route_report', route: 'microphone', generation: 3, state: 'active', selection: 'chosen',
    });
    const bad = (patch: object) => Reflect.apply(mediaRouteReportControl, undefined, [{ ...active, ...patch }]);
    expect(bad({ route: 'camera' })).toBeNull();
    expect(bad({ state: 'muted' })).toBeNull();
    expect(bad({ selection: 'Built-in Microphone' })).toBeNull();
    expect(bad({ generation: 0 })).toBeNull();
    expect(bad({ generation: 1.5 })).toBeNull();
    expect(bad({ generation: 2 ** 32 })).toBeNull();
    expect(mediaRouteReportControl(null)).toBeNull();
  });

  test('the control is additive behind its own feature', () => {
    expect(OFFERED_CONTROLS.media_route_report).toBe(MEDIA_ROUTE_REPORT_FEATURE);
    expect(CONTROL_CLASSES.media_route_report).toBe('additive');
  });
});

const MEDIA_ROUTE_FEATURES = ['presence', 'media_route_report'];
const OLDER_FEATURES = ['presence', 'sidecar_report'];

function openMediaRouteClient(mediaRouteReport: boolean, sidecarReport = false) {
  return createOpenedClient({
    clientId: 'media-route',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, mediaRouteReport, sidecarReport },
  });
}

async function bindMediaRouteClient(mediaRouteReport: boolean, sidecarReport = false, features: string[] = MEDIA_ROUTE_FEATURES) {
  const opened = openMediaRouteClient(mediaRouteReport, sidecarReport);
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

const reports = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'media_route_report',
);
const declared = (sent: unknown[]): string[] => {
  const helloFrame = sent.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  const features: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
  return Array.isArray(features) ? features.filter((item): item is string => typeof item === 'string') : [];
};

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core reports its media routes', () => {
  test('the Glyph declares the feature; a report held before the bind goes once admitted, after start_session', async () => {
    const { client: voice, socket } = openMediaRouteClient(true);
    expect(voice.reportMediaRoute(active)).toBe(true);
    await completeHarnessHandshake(socket, { features: MEDIA_ROUTE_FEATURES });
    const sent = socket.sentJson();
    expect(declared(sent)).toContain('media_route_report');
    const types = sent.map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));
    expect(types.indexOf('media_route_report')).toBeGreaterThan(types.indexOf('start_session'));
    expect(reports(sent)).toHaveLength(1);
  });

  test('both report features are declared together, in a fixed order', async () => {
    const { socket } = await bindMediaRouteClient(true, true);
    const features = declared(socket.sentJson());
    expect(features.indexOf('sidecar_report')).toBeLessThan(features.indexOf('media_route_report'));
  });

  test('each change goes once per route; an unchanged report is not sent again; out of bounds is refused', async () => {
    const { client: voice, socket } = await bindMediaRouteClient(true);
    expect(voice.reportMediaRoute({ ...active, generation: 4, state: 'probing' })).toBe(true);
    expect(voice.reportMediaRoute({ ...active, generation: 4 })).toBe(true);
    expect(voice.reportMediaRoute({ ...active, generation: 4 })).toBe(true);
    expect(voice.reportMediaRoute({ route: 'speaker', generation: 1, state: 'active', selection: 'default' })).toBe(true);
    expect(voice.reportMediaRoute({ ...active, generation: 0 })).toBe(false);
    expect(reports(socket.sentJson()).map((frame) => `${Reflect.get(frame, 'route')}:${Reflect.get(frame, 'generation')}:${Reflect.get(frame, 'state')}`)).toEqual([
      'microphone:4:probing', 'microphone:4:active', 'speaker:1:active',
    ]);
  });

  test('every bind sends each route again (the gateway clears the row at bind)', async () => {
    const { client: voice, socket: first } = await bindMediaRouteClient(true);
    voice.reportMediaRoute(active);
    expect(reports(first.sentJson())).toHaveLength(1);
    first.readyState = 3;
    first.onclose?.();
    for (const fire of [...harnessWindowTimers().values()]) fire();
    const second = harnessSockets().at(-1)!;
    expect(second).not.toBe(first);
    second.onopen?.();
    await completeHarnessHandshake(second, { features: MEDIA_ROUTE_FEATURES });
    expect(reports(second.sentJson())).toEqual([{ type: 'media_route_report', route: 'microphone', generation: 3, state: 'active', selection: 'chosen' }]);
  });

  test('a gateway whose hello does not offer media_route_report is never sent one', async () => {
    const { client: voice, socket } = await bindMediaRouteClient(true, false, OLDER_FEATURES);
    expect(voice.reportMediaRoute(active)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });

  test('a client that did not declare the feature never sends it (the gateway would drop it)', async () => {
    const { client: voice, socket } = await bindMediaRouteClient(false);
    expect(declared(socket.sentJson())).not.toContain('media_route_report');
    expect(voice.reportMediaRoute(active)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });
});
