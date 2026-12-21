import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { liveSessionRow } from '../src/liveSessions';
import { CONTROL_CLASSES, OFFERED_CONTROLS } from '../src/offeredControls';
import { SIDECAR_REPORT_FEATURE, sidecarHealthFrom, sidecarReportControl } from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  harnessSockets,
  harnessWindowTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the Glyph's conversation window's health reaches the session's Admin row as the
// `sidecar_report` control, behind the hello feature `sidecar_report`: the Glyph declares it, and the Core sends the
// frame only to a gateway whose hello offered it, again after every bind. These fakes are a socket, not a gateway.

const restarting = { name: 'convo-gpui', state: 'restarting', restarts: 1, restartLimit: 2 };

describe('sidecarReportControl', () => {
  test('a health becomes the frame; out of bounds is no frame', () => {
    expect(sidecarReportControl(restarting)).toEqual({
      type: 'sidecar_report', name: 'convo-gpui', state: 'restarting', restarts: 1, restart_limit: 2,
    });
    expect(sidecarReportControl({ ...restarting, name: 'Convo GPUI' })).toBeNull();
    expect(sidecarReportControl({ ...restarting, state: 'paused' })).toBeNull();
    expect(sidecarReportControl({ ...restarting, restarts: 3 })).toBeNull();
    expect(sidecarReportControl({ ...restarting, restarts: 1.5 })).toBeNull();
    expect(sidecarReportControl({ ...restarting, restartLimit: 17, restarts: 0 })).toBeNull();
    expect(sidecarReportControl(null)).toBeNull();
  });

  test("the shell's event payload (snake case) reads as a health", () => {
    expect(sidecarHealthFrom({ name: 'convo-gpui', state: 'gave_up', restarts: 2, restart_limit: 2 }))
      .toEqual({ name: 'convo-gpui', state: 'gave_up', restarts: 2, restartLimit: 2 });
    expect(sidecarHealthFrom({ name: 'convo-gpui', state: 'gave_up' })).toBeNull();
    expect(sidecarHealthFrom('gave_up')).toBeNull();
  });

  test('a live_sessions row keeps its room and its sidecar window (vulpine-glyphctl sessions prints both)', () => {
    const row = liveSessionRow({
      session_id: 's-glyph', phase: 'listening', observable: true, client: 'glyph', room: 'office',
      sidecar: { name: 'convo-gpui', state: 'gave_up', restarts: 2, restart_limit: 2, reported_at_ms: 7 },
    });
    expect(row?.room).toBe('office');
    expect(row?.sidecar).toEqual({ name: 'convo-gpui', state: 'gave_up', restarts: 2, restartLimit: 2 });
    const older = liveSessionRow({ session_id: 's-glyph', phase: 'idle', observable: true });
    expect(older && 'room' in older).toBe(false);
    expect(older && 'sidecar' in older).toBe(false);
    const newer = liveSessionRow({ session_id: 's', phase: 'idle', sidecar: { name: 'convo-gpui', state: 'paused', restarts: 0, restart_limit: 2 } });
    expect(newer?.sidecar).toBeUndefined();
  });

  test('the control is additive behind its own feature', () => {
    expect(OFFERED_CONTROLS.sidecar_report).toBe(SIDECAR_REPORT_FEATURE);
    expect(CONTROL_CLASSES.sidecar_report).toBe('additive');
  });
});

const SIDECAR_FEATURES = ['presence', 'sidecar_report'];
const OLDER_FEATURES = ['presence', 'footprint_report'];

function openSidecarClient(sidecarReport: boolean) {
  return createOpenedClient({
    clientId: 'sidecar',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, sidecarReport },
  });
}

async function bindSidecarClient(sidecarReport: boolean, features: string[] = SIDECAR_FEATURES) {
  const opened = openSidecarClient(sidecarReport);
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

const reports = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'sidecar_report',
);
const declared = (sent: unknown[]): string[] => {
  const helloFrame = sent.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  const features: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
  return Array.isArray(features) ? features.filter((item): item is string => typeof item === 'string') : [];
};

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core reports the sidecar window', () => {
  test('the Glyph declares the feature; a health held before the bind goes once admitted, after start_session', async () => {
    const { client: voice, socket } = openSidecarClient(true);
    expect(voice.reportSidecar(restarting)).toBe(true);
    await completeHarnessHandshake(socket, { features: SIDECAR_FEATURES });
    const sent = socket.sentJson();
    expect(declared(sent)).toContain('sidecar_report');
    const types = sent.map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));
    expect(types.indexOf('sidecar_report')).toBeGreaterThan(types.indexOf('start_session'));
    expect(reports(sent)).toHaveLength(1);
  });

  test('each change goes once; an unchanged health is not sent again; out of bounds is refused', async () => {
    const { client: voice, socket } = await bindSidecarClient(true);
    expect(voice.reportSidecar({ ...restarting, state: 'running', restarts: 0 })).toBe(true);
    expect(voice.reportSidecar(restarting)).toBe(true);
    expect(voice.reportSidecar(restarting)).toBe(true);
    expect(voice.reportSidecar({ ...restarting, state: 'gave_up', restarts: 2 })).toBe(true);
    expect(voice.reportSidecar({ ...restarting, restarts: 9 })).toBe(false);
    expect(reports(socket.sentJson()).map((frame) => Reflect.get(frame, 'state'))).toEqual(['running', 'restarting', 'gave_up']);
  });

  test('every bind sends the latest again (the gateway clears the row at bind)', async () => {
    const { client: voice, socket: first } = await bindSidecarClient(true);
    voice.reportSidecar(restarting);
    expect(reports(first.sentJson())).toHaveLength(1);
    // The socket drops; the redial binds afresh and the kept health goes again.
    first.readyState = 3;
    first.onclose?.();
    for (const fire of [...harnessWindowTimers().values()]) fire();
    const second = harnessSockets().at(-1)!;
    expect(second).not.toBe(first);
    second.onopen?.();
    await completeHarnessHandshake(second, { features: SIDECAR_FEATURES });
    expect(reports(second.sentJson())).toEqual([{ type: 'sidecar_report', name: 'convo-gpui', state: 'restarting', restarts: 1, restart_limit: 2 }]);
  });

  test('a gateway whose hello does not offer sidecar_report is never sent one', async () => {
    const { client: voice, socket } = await bindSidecarClient(true, OLDER_FEATURES);
    expect(voice.reportSidecar(restarting)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });

  test('a client that did not declare the feature never sends it (the gateway would drop it)', async () => {
    const { client: voice, socket } = await bindSidecarClient(false);
    expect(declared(socket.sentJson())).not.toContain('sidecar_report');
    expect(voice.reportSidecar(restarting)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });
});
