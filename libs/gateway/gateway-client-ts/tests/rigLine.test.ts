// the one rig line. The Admin's avatar card (the Mac apps PresentationPanel) and Vigil's
// Diagnostics → Presentation Rig row both print `avatarRigLine` from @voidfab/vulpine-voice-client/presentation
// word-for-word test of Vigil's copy against the Admin's (the web frontend) is now a test of
// the one function: a report a skin sends reads, through the wire, the line the Admin row prints.
import { describe, expect, test } from 'bun:test';
import type { AdminAvatarRig } from '@voidfab/vulpine-protocol';
import { avatarRigLine, RIG_DECODE_WORDS, rigMemory, rigReportControl, rigReportLine, type RigReport } from '../src/presentation';

/** The Admin row the gateway keeps for a report (`at_ms` is the gateway's own). */
function adminRow(report: RigReport): AdminAvatarRig {
  const control = rigReportControl(report);
  if (control?.type !== 'rig_report') throw new Error('not a rig report');
  const { type: _type, ...fields } = control;
  return { ...fields, at_ms: 1 };
}

describe('the one rig line (891)', () => {
  const thinking: RigReport = { kind: 'clip', manifestId: 'vulpi v4', state: 'thinking', decode: 'snapshots', decodeMs: 569, heldBytes: 4_900_000, scalePct: 25 };

  test('BK5\'s five reports: the line a skin\'s report reads is the Admin row\'s line, word for word', () => {
    const cases: [RigReport, string][] = [
      [thinking, 'rig: vulpi v4 · clip · thinking · snapshots decoded in 569 ms · 4.9 MB held at 25%'],
      [{ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'img_under_pass', decodeMs: 12 }, 'rig: vulpi v4 · clip · idle · img under the pass (frames decoding)'],
      [{ kind: 'clip', manifestId: 'vulpi v4', state: 'idle', decode: 'still', decodeMs: null }, 'rig: vulpi v4 · clip · idle · still (reduced motion)'],
      [{ kind: 'portrait', manifestId: null, state: null, decode: null, decodeMs: null }, 'rig: portrait'],
      [{ kind: 'clip', manifestId: 'vulpi v4', state: 'roam', decode: 'image_decoder', decodeMs: 31, heldBytes: 12_400_000, scalePct: 50 }, 'rig: vulpi v4 · clip · roam · image_decoder decoded in 31 ms · 12 MB held at 50%'],
    ];
    for (const [report, line] of cases) {
      expect(rigReportLine(report)).toBe(line);
      expect(avatarRigLine(adminRow(report))).toBe(line);
    }
  });

  test('a face rig\'s fold and its table/text words', () => {
    const face: RigReport = { kind: 'face', manifestId: 'stackchan-demo', state: 'sleepy', drawnAs: 'sad', decode: 'text', decodeMs: null };
    expect(rigReportLine(face)).toBe('rig: stackchan-demo · face · sleepy drawn as sad · text');
    expect(rigReportLine({ ...face, drawnAs: 'sleepy' })).toBe('rig: stackchan-demo · face · sleepy · text');
    expect(avatarRigLine({ ...adminRow(face), drawn_as: 'sad\n' })).toBe('rig: stackchan-demo · face · sleepy · text');
  });

  test('no rig, a kind outside the set, a report outside the wire: no line; a bad word or decode is left out', () => {
    expect(avatarRigLine(null)).toBeNull();
    expect(avatarRigLine(undefined)).toBeNull();
    expect(avatarRigLine({ kind: /* SAFETY: test fixture narrows runtime value to asserted type */ 'sheet' as never })).toBeNull();
    expect(rigReportLine(null)).toBeNull();
    expect(rigReportLine({ kind: 'clip', state: 'x'.repeat(65) })).toBeNull();
    expect(avatarRigLine({ kind: 'clip', manifest_id: '\n', state: 'thinking', decode: /* SAFETY: test fixture narrows runtime value to asserted type */ 'webp' as never })).toBe('rig: clip · thinking');
    for (const ch of ['\u200b', '\u200c', '\u200d', '\ufeff', '\u2060', '\u00ad']) {
      expect(avatarRigLine({ kind: 'face', manifest_id: `vulpi${ch}`, state: `idle${ch}`, drawn_as: `sad${ch}` })).toBe('rig: face');
    }
    expect(avatarRigLine({ kind: 'clip', state: 'idle', decode: 'img', decode_ms: 40 })).toBe('rig: clip · idle · img (the browser plays the clip)');
    expect(Object.keys(RIG_DECODE_WORDS)).toEqual(['table', 'text', 'img', 'img_under_pass', 'still', 'image_decoder', 'snapshots', 'atlas']);
  });

  test('the decoded memory: rounded past 10 MB, the scale only in 1..100 %', () => {
    expect(rigMemory(19_700_000, 50)).toBe('20 MB held at 50%');
    expect(rigMemory(52_600_000, null)).toBe('53 MB held');
    expect(rigMemory(4_900_000, 400)).toBe('4.9 MB held');
    expect(rigMemory(0, 25)).toBeNull();
    expect(rigMemory(-1, 25)).toBeNull();
    expect(rigMemory('5', 25)).toBeNull();
  });
});
