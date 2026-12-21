import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import { RIG_DECODE_MAX_MS, rigReportControl } from '../src/presentation';
import {
  completeHarnessHandshake,
  createOpenedClient,
  harnessSockets,
  harnessWindowTimers,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness';

// the skin's avatar rig reaches the session's Admin row as
// a `rig_report` client control — kind, manifest id, state, decode path and
// decode time. The Client Core keeps the latest, sends it when it changes,
// and sends it again after every bind. These fakes are a socket, not a
// gateway qualification.

describe('rigReportControl', () => {
  test('a clip rig carries its manifest, state and decode; a portrait only its kind', () => {
    expect(rigReportControl({ kind: 'clip', manifestId: 'vulpi v4', state: 'thinking', decode: 'snapshots', decodeMs: 569.4 })).toEqual({
      type: 'rig_report', kind: 'clip', manifest_id: 'vulpi v4', state: 'thinking', decode: 'snapshots', decode_ms: 569,
    });
    expect(rigReportControl({ kind: 'portrait', manifestId: null, state: null })).toEqual({ type: 'rig_report', kind: 'portrait' });
    expect(rigReportControl({ kind: 'clip', decodeMs: 10 * RIG_DECODE_MAX_MS })).toMatchObject({ decode_ms: RIG_DECODE_MAX_MS });
  });

  test('a word or a number outside the wire shape is no report', () => {
    expect(rigReportControl({ kind: /* SAFETY: test fixture narrows runtime value to asserted type */ 'sheet' as never })).toBeNull();
    expect(rigReportControl({ kind: 'clip', decode: /* SAFETY: test fixture narrows runtime value to asserted type */ 'webp' as never })).toBeNull();
    expect(rigReportControl({ kind: 'clip', manifestId: 'x'.repeat(65) })).toBeNull();
    expect(rigReportControl({ kind: 'clip', state: '  ' })).toBeNull();
    expect(rigReportControl({ kind: 'clip', state: 'idle\n' })).toBeNull();
    for (const ch of ['\u200b', '\u200c', '\u200d', '\ufeff', '\u2060', '\u00ad']) {
      expect(rigReportControl({ kind: 'clip', manifestId: `vulpi${ch}` })).toBeNull();
      expect(rigReportControl({ kind: 'clip', state: `idle${ch}` })).toBeNull();
      expect(rigReportControl({ kind: 'face', drawnAs: `sad${ch}` })).toBeNull();
    }
    expect(rigReportControl({ kind: 'clip', decodeMs: -1 })).toBeNull();
    expect(rigReportControl({ kind: 'clip', decodeMs: Number.NaN })).toBeNull();
  });
});

const RIG_FEATURES = ['presence', 'rig_report'];
const OLDER_FEATURES = ['presence'];

function openRigClient() {
  return createOpenedClient({
    clientId: 'rig',
    clientOptions: { model: 'm', reconnectInitialDelayMs: 0, reconnectJitter: () => 0 },
  });
}

async function bindRigClient(features: string[] = RIG_FEATURES) {
  const opened = openRigClient();
  await completeHarnessHandshake(opened.socket, { features });
  return opened;
}

const reports = (sent: unknown[]): object[] => sent.filter(
  (frame): frame is object => typeof frame === 'object' && frame !== null && Reflect.get(frame, 'type') === 'rig_report',
);

beforeEach(installHarnessGlobals);
afterEach(restoreHarnessGlobals);

describe('the Client Core reports the rig', () => {
  test('a report before the bind is kept and sent once admitted, after start_session', async () => {
    const { client: voice, socket } = openRigClient();
    expect(voice.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img' })).toBe(true);
    await completeHarnessHandshake(socket, { features: RIG_FEATURES });
    const sent = socket.sentJson();
    const types = sent.map((frame) => (typeof frame === 'object' && frame !== null ? Reflect.get(frame, 'type') : undefined));
    expect(types.indexOf('rig_report')).toBeGreaterThan(types.indexOf('start_session'));
    expect(reports(sent)).toEqual([{ type: 'rig_report', kind: 'clip', manifest_id: 'vulpi v4', state: 'idle', decode: 'img' }]);
  });

  test('a repeat is not sent; a change is; a report outside the shape is refused and changes nothing', async () => {
    const { client: voice, socket } = await bindRigClient();
    expect(voice.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img' })).toBe(true);
    expect(voice.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img' })).toBe(true);
    expect(voice.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'thinking', decode: 'snapshots', decodeMs: 569 })).toBe(true);
    expect(voice.reportRig({ kind: 'clip', state: 'x'.repeat(65) })).toBe(false);
    expect(reports(socket.sentJson()).map((frame) => Reflect.get(frame, 'state'))).toEqual(['idle', 'thinking']);
  });

  test('a gateway whose hello does not offer rig_report is never sent one (it would answer invalid_json)', async () => {
    const { client: voice, socket } = await bindRigClient(OLDER_FEATURES);
    expect(voice.reportRig({ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img' })).toBe(true);
    expect(reports(socket.sentJson())).toEqual([]);
  });

  test('a new bind sends the kept report again (the gateway clears the row at bind)', async () => {
    const { client: voice, socket: first } = await bindRigClient();
    voice.reportRig({ kind: 'portrait' });
    expect(reports(first.sentJson())).toHaveLength(1);
    // The socket drops; the redial binds afresh and the kept report goes again.
    first.readyState = 3;
    first.onclose?.();
    for (const fire of [...harnessWindowTimers().values()]) fire();
    const second = harnessSockets().at(-1)!;
    expect(second).not.toBe(first);
    second.onopen?.();
    await completeHarnessHandshake(second, { features: RIG_FEATURES });
    expect(reports(second.sentJson())).toEqual([{ type: 'rig_report', kind: 'portrait' }]);
  });
});
