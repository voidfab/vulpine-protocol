// a face rig's mood layer on `rig_report` — the mood the
// face took and the emotion it folds onto — for the Admin's avatar card. A
// face with no fold names its manifest `table`; a mood outside the rig word
// rule is left off the wire, not the report.
import { describe, expect, test } from 'bun:test';

import { faceRigReport, STACKCHAN_DEMO_FOLD } from '../src/presentation/faceState';
import { rigReportControl } from '../src/presentation/rigReport';

describe('the face rig report carries its mood layer', () => {
  test('the mood and its fold, beside the drawing a fold shows', () => {
    expect(faceRigReport(null, 'doubtful', 'text', { mood: 'wry', emotion: 'doubtful' })).toEqual({
      kind: 'face', manifestId: 'table', state: 'doubtful', decode: 'text', mood: { name: 'wry', foldsTo: 'doubtful' },
    });
    expect(faceRigReport(STACKCHAN_DEMO_FOLD, 'sleepy', 'table', { mood: 'hushed', emotion: 'sleepy' })).toEqual({
      kind: 'face', manifestId: 'stackchan-demo', state: 'sleepy', decode: 'table', drawnAs: 'sad', mood: { name: 'hushed', foldsTo: 'sleepy' },
    });
    expect(faceRigReport(null, 'neutral', 'text')).toEqual({ kind: 'face', manifestId: 'table', state: 'neutral', decode: 'text' });
  });

  test('on the wire: mood { name, folds_to } at the end; a bad word leaves the mood off', () => {
    const wire = rigReportControl(faceRigReport(null, 'doubtful', 'text', { mood: 'wry', emotion: 'doubtful' }));
    expect(wire).toEqual({ type: 'rig_report', kind: 'face', manifest_id: 'table', state: 'doubtful', decode: 'text', mood: { name: 'wry', folds_to: 'doubtful' } });
    expect(Object.keys(wire!).at(-1)).toBe('mood');
    for (const mood of [{ name: ' ', foldsTo: 'doubtful' }, { name: 'wry', foldsTo: 'a\u0085b' }, { name: 'x'.repeat(65), foldsTo: 'doubtful' }]) {
      expect(rigReportControl({ kind: 'face', state: 'happy', mood })).toEqual({ type: 'rig_report', kind: 'face', state: 'happy' });
    }
    expect(rigReportControl({ kind: 'clip', state: 'idle', mood: null })).toEqual({ type: 'rig_report', kind: 'clip', state: 'idle' });
  });
});
