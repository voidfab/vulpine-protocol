import { describe, expect, test } from 'bun:test';
import {
  faceRigReport,
  RIG_FACE_FEATURE,
  RIG_HELD_BYTES_MAX,
  rigReportControl,
  rigReportForGateway,
  STACKCHAN_DEMO_FOLD,
} from '../src/presentation';

// the rig report carries the decoded frames' bytes and
// their scale (the Admin's reliable memory number), and a face rig reports its
// kind, its table or text decode and its fold ("sleepy drawn as sad"); a face
// report goes only to a gateway that offers `rig_face`.

describe('the rig report memory', () => {
  test('held bytes and the scale ride on the control; out of bounds they are left off', () => {
    expect(rigReportControl({ kind: 'clip', manifestId: 'vulpi v4', state: 'thinking', decode: 'snapshots', decodeMs: 913, heldBytes: 19_700_000, scalePct: 50 })).toEqual({
      type: 'rig_report', kind: 'clip', manifest_id: 'vulpi v4', state: 'thinking', decode: 'snapshots', decode_ms: 913, held_bytes: 19_700_000, scale_pct: 50,
    });
    const control = rigReportControl({ kind: 'clip', heldBytes: RIG_HELD_BYTES_MAX + 1, scalePct: 25 });
    expect(control).toEqual({ type: 'rig_report', kind: 'clip' });
    expect(rigReportControl({ kind: 'clip', heldBytes: 4_900_000, scalePct: 400 })).toEqual({ type: 'rig_report', kind: 'clip', held_bytes: 4_900_000 });
    expect(rigReportControl({ kind: 'clip', scalePct: 25 })).toEqual({ type: 'rig_report', kind: 'clip' });
  });
});

describe('a face rig report', () => {
  test('the fold names the drawing only when it differs', () => {
    expect(faceRigReport(STACKCHAN_DEMO_FOLD, 'sleepy')).toEqual({ kind: 'face', manifestId: 'stackchan-demo', state: 'sleepy', decode: 'table', drawnAs: 'sad' });
    expect(faceRigReport(STACKCHAN_DEMO_FOLD, 'happy', 'text')).toEqual({ kind: 'face', manifestId: 'stackchan-demo', state: 'happy', decode: 'text' });
    expect(rigReportControl(faceRigReport(STACKCHAN_DEMO_FOLD, 'sleepy'))).toEqual({
      type: 'rig_report', kind: 'face', manifest_id: 'stackchan-demo', state: 'sleepy', decode: 'table', drawn_as: 'sad',
    });
    expect(rigReportControl({ kind: 'face', drawnAs: 'sad\u0007' })).toBeNull();
  });

  test('a face report reaches only a gateway that offers rig_face', () => {
    const control = rigReportControl(faceRigReport(STACKCHAN_DEMO_FOLD, 'cold', 'text'));
    expect(rigReportForGateway(control, new Set(['rig_report']))).toBeNull();
    expect(rigReportForGateway(control, new Set(['rig_report', RIG_FACE_FEATURE]))).toEqual(control);
    const clip = rigReportControl({ kind: 'clip', decode: 'img' });
    expect(rigReportForGateway(clip, new Set(['rig_report']))).toEqual(clip);
  });
});
