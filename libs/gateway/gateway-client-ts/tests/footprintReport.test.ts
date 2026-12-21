import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { FOOTPRINT_MAX_TENTHS, footprintReportControl } from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the Glyph's own footprint (native read
// on its host) reaches the gateway's Performance snapshot as a
// `footprint_report` client control, in tenths of a MiB, so the Admin on
// another host sees this Glyph. The Client Core sends a read to a bound
// gateway that offers the feature, or holds the latest until the next bind.
// These fakes are a socket, not a gateway qualification.

const read = { mainMb: 120.5, webkitMb: 61.2, helpersMb: 4, totalMb: 185.7, lifetimeMaxMb: 199, processes: 5 };

describe('footprintReportControl', () => {
  test('a read becomes tenths of a MiB; absent parts stay absent', () => {
    expect(footprintReportControl(read)).toEqual({
      type: 'footprint_report', main_mb_tenths: 1205, webkit_mb_tenths: 612, helpers_mb_tenths: 40,
      total_mb_tenths: 1857, max_mb_tenths: 1990, processes: 5,
    });
    expect(footprintReportControl({ mainMb: 90, totalMb: 90 })).toEqual({ type: 'footprint_report', main_mb_tenths: 900, total_mb_tenths: 900 });
  });

  test('a read outside the gateway bounds is no report', () => {
    expect(footprintReportControl({ mainMb: 0, totalMb: 0 })).toBeNull();
    expect(footprintReportControl({ mainMb: 200, totalMb: 100 })).toBeNull();
    expect(footprintReportControl({ ...read, webkitMb: 500 })).toBeNull();
    expect(footprintReportControl({ ...read, totalMb: FOOTPRINT_MAX_TENTHS / 10 + 1 })).toBeNull();
    expect(footprintReportControl({ ...read, mainMb: Number.NaN })).toBeNull();
    expect(footprintReportControl({ ...read, helpersMb: -1 })).toBeNull();
    expect(footprintReportControl({ ...read, processes: 0 })).toBeNull();
    expect(footprintReportControl({ ...read, processes: 65 })).toBeNull();
    expect(footprintReportControl({ ...read, processes: 2.5 })).toBeNull();
  });
});

const FOOTPRINT_FEATURES = ['presence', 'footprint_report'];
const OLDER_FEATURES = ['presence', 'rig_report'];

function openFootprintClient() {
  return createOpenedClient({
    clientId: 'footprint',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0 },
  });
}

async function bindFootprintClient(features: string[] = FOOTPRINT_FEATURES) {
  const opened = openFootprintClient();
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

const reports = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'footprint_report',
);

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core reports the Glyph footprint', () => {
  test('a read before the bind is held and sent once admitted, after start_session', async () => {
    const { client: voice, socket } = openFootprintClient();
    expect(voice.reportFootprint(read)).toBe(true);
    await completeHarnessHandshake(socket, { features: FOOTPRINT_FEATURES });
    const sent = socket.sentJson();
    const types = sent.map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));
    expect(types.indexOf('footprint_report')).toBeGreaterThan(types.indexOf('start_session'));
    expect(reports(sent)).toHaveLength(1);
  });

  test('every read goes while bound (sizes move); a read outside the bounds is refused', async () => {
    const { client: voice, socket } = await bindFootprintClient();
    expect(voice.reportFootprint(read)).toBe(true);
    expect(voice.reportFootprint({ ...read, totalMb: 190 })).toBe(true);
    expect(voice.reportFootprint({ mainMb: 0, totalMb: 0 })).toBe(false);
    expect(reports(socket.sentJson()).map((frame) => Reflect.get(frame, 'total_mb_tenths'))).toEqual([1857, 1900]);
  });

  test('a gateway whose hello does not offer footprint_report is never sent one (it would answer invalid_json)', async () => {
    const { client: voice, socket } = await bindFootprintClient(OLDER_FEATURES);
    expect(voice.reportFootprint(read)).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });
});
