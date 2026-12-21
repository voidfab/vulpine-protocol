import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { CONTROL_CLASSES, OFFERED_CONTROLS } from '../src/offeredControls';
import {
  SCREEN_CONTEXT_MAX_IDLE_S,
  SCREEN_CONTEXT_REPORT_FEATURE,
  screenContextReportControl,
  type ScreenContextSample,
} from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  harnessSockets,
  harnessWindowTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// the ScreenContext presence feed (the front app's bundle id, a coarse category and the idle
// seconds) reaches the gateway as the `screen_context_report` control, behind the hello feature
// `screen_context_report`: the Glyph declares it, and the Core sends the frame only to a gateway whose hello offered
// it, the latest sample on change and again after every bind; `null` is the switch turned off. These fakes are a
// socket, not a gateway.

const terminal: ScreenContextSample = { bundleId: 'com.mitchellh.ghostty', category: 'terminal', idleS: 4 };

describe('screenContextReportControl', () => {
  test('a sample becomes the frame; null is the clearing frame; out of bounds is no frame', () => {
    expect(screenContextReportControl(terminal)).toEqual({
      type: 'screen_context_report',
      context: { bundle_id: 'com.mitchellh.ghostty', category: 'terminal', idle_s: 4 },
    });
    expect(screenContextReportControl(null)).toEqual({ type: 'screen_context_report' });
    const bad = (patch: JsonRecord) => screenContextReportControl(/* SAFETY: test fixture narrows runtime value to asserted type */ { ...terminal, ...patch } as ScreenContextSample);
    expect(bad({ category: 'design' })).toBeNull();
    expect(bad({ idleS: -1 })).toBeNull();
    expect(bad({ idleS: Number.NaN })).toBeNull();
    // A bundle id outside its shape (never a title) rides as no name; the category still goes.
    expect(bad({ bundleId: 'Inbox — Mail' })).toEqual({
      type: 'screen_context_report', context: { category: 'terminal', idle_s: 4 },
    });
    expect(bad({ bundleId: null })).toEqual({ type: 'screen_context_report', context: { category: 'terminal', idle_s: 4 } });
    // Fractions floor; a very long idle is held at the gateway's bound.
    expect(bad({ idleS: 4.9 })?.context).toEqual({ bundle_id: 'com.mitchellh.ghostty', category: 'terminal', idle_s: 4 });
    expect(bad({ idleS: SCREEN_CONTEXT_MAX_IDLE_S * 2 })?.context).toMatchObject({ idle_s: SCREEN_CONTEXT_MAX_IDLE_S });
  });

  test('the control is additive behind its own feature', () => {
    expect(OFFERED_CONTROLS.screen_context_report).toBe(SCREEN_CONTEXT_REPORT_FEATURE);
    expect(CONTROL_CLASSES.screen_context_report).toBe('additive');
  });
});

const SCREEN_CONTEXT_FEATURES = ['presence', 'screen_context_report'];
const OLDER_FEATURES = ['presence', 'sidecar_report'];

function openScreenContextClient(screenContextReport: boolean) {
  return createOpenedClient({
    clientId: 'screen-context',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0, screenContextReport },
  });
}

async function bindScreenContextClient(screenContextReport: boolean, features: string[] = SCREEN_CONTEXT_FEATURES) {
  const opened = openScreenContextClient(screenContextReport);
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

const reports = (sent: unknown[]) => sent.filter(
  (frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'screen_context_report',
);
const declared = (sent: unknown[]): string[] => {
  const helloFrame = sent.find((frame) => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'hello');
  const caps: unknown = typeof helloFrame === 'object' && helloFrame !== null ? Reflect.get(helloFrame, 'capabilities') : null;
  const features: unknown = typeof caps === 'object' && caps !== null ? Reflect.get(caps, 'features') : null;
  return Array.isArray(features) ? features.filter((item): item is string => typeof item === 'string') : [];
};

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core reports the front app', () => {
  test('the Glyph declares the feature; a sample held before the bind goes once admitted, after start_session', async () => {
    const { client: voice, socket } = openScreenContextClient(true);
    expect(voice.reportScreenContext(terminal)).toBe(true);
    await completeHarnessHandshake(socket, { features: SCREEN_CONTEXT_FEATURES });
    const sent = socket.sentJson();
    expect(declared(sent)).toContain('screen_context_report');
    const types = sent.map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));
    expect(types.indexOf('screen_context_report')).toBeGreaterThan(types.indexOf('start_session'));
    expect(reports(sent)).toHaveLength(1);
  });

  test('each change goes once; an unchanged sample is not sent again; off sends the clearing frame once', async () => {
    const { client: voice, socket } = await bindScreenContextClient(true);
    expect(voice.reportScreenContext(terminal)).toBe(true);
    expect(voice.reportScreenContext(terminal)).toBe(true);
    expect(voice.reportScreenContext({ bundleId: 'com.apple.Safari', category: 'browser', idleS: 0 })).toBe(true);
    expect(voice.reportScreenContext({ ...terminal, category: /* SAFETY: test fixture narrows runtime value to asserted type */ 'design' as never })).toBe(false);
    expect(voice.reportScreenContext(null)).toBe(true);
    expect(voice.reportScreenContext(null)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([
      { type: 'screen_context_report', context: { bundle_id: 'com.mitchellh.ghostty', category: 'terminal', idle_s: 4 } },
      { type: 'screen_context_report', context: { bundle_id: 'com.apple.Safari', category: 'browser', idle_s: 0 } },
      { type: 'screen_context_report' },
    ]);
  });

  test('every bind sends the latest sample again; a switched-off feed sends nothing at bind', async () => {
    const { client: voice, socket: first } = await bindScreenContextClient(true);
    voice.reportScreenContext(terminal);
    expect(reports(first.sentJson())).toHaveLength(1);
    first.readyState = 3;
    first.onclose?.();
    for (const fire of [...harnessWindowTimers().values()]) fire();
    const second = harnessSockets().at(-1)!;
    expect(second).not.toBe(first);
    second.onopen?.();
    await completeHarnessHandshake(second, { features: SCREEN_CONTEXT_FEATURES });
    expect(reports(second.sentJson())).toEqual([
      { type: 'screen_context_report', context: { bundle_id: 'com.mitchellh.ghostty', category: 'terminal', idle_s: 4 } },
    ]);

    const off = await bindScreenContextClient(true);
    expect(reports(off.socket.sentJson())).toEqual([]);
  });

  test('a gateway whose hello does not offer screen_context_report is never sent one', async () => {
    const { client: voice, socket } = await bindScreenContextClient(true, OLDER_FEATURES);
    expect(voice.reportScreenContext(terminal)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });

  test('a client that did not declare the feature never sends it (the gateway would drop it)', async () => {
    const { client: voice, socket } = await bindScreenContextClient(false);
    expect(declared(socket.sentJson())).not.toContain('screen_context_report');
    expect(voice.reportScreenContext(terminal)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });
});
