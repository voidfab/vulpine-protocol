/**
 * What a skin's avatar rig draws now, as the gateway's
 * `rig_report` client control carries it to the session's Admin row: the
 * rig kind, its manifest id, the state drawn, the decode path and the drawn
 * clip's decode time. The Admin shows it so the owner sees why the fox shows a
 * still (a reduced-motion still, an `<img>`, or a frame decoder and how long
 * it took).
 */
import type { AvatarRigDecode, AvatarRigKind, ClientControl } from '@voidfab/vulpine-protocol';
import { isBoundedSingleLineWord, isPlainObject, ownProp } from '#textBoundary';

/** The rig as a skin reports it (Vigil's `rigReport`). */
export type RigReport = {
  kind: AvatarRigKind;
  manifestId?: string | null;
  state?: string | null;
  decode?: AvatarRigDecode | null;
  decodeMs?: number | null;
  /** The bytes the drawn clip's decoded frames hold. */
  heldBytes?: number | null;
  /** The snapshot scale in percent (25, 50, 100). */
  scalePct?: number | null;
  /** What a face rig painted for the state when its art folds it (`sleepy` drawn as `sad`). */
  drawnAs?: string | null;
  /** A face rig's mood layer: the gateway's mood and the emotion the rig folds it onto. */
  mood?: { name: string; foldsTo: string } | null;
};

/** The gateway feature that says it reads `rig_report` (in its hello's
 * `features`, offered only). A gateway whose hello lacks it would refuse the
 * frame as an invalid control frame (an `error` the skin would show), so to
 * it the report is never sent. */
export const RIG_REPORT_FEATURE = 'rig_report';

const RIG_KINDS: readonly AvatarRigKind[] = ['portrait', 'clip', 'face'];
const RIG_DECODES: readonly AvatarRigDecode[] = ['img', 'still', 'image_decoder', 'snapshots', 'atlas', 'img_under_pass', 'table', 'text'];

/**
 * The gateway feature that says it reads the `face` rig
 * kind and its `table` / `text` decode words. To a gateway that offers
 * `rig_report` but not this, a face report is not sent at all (it would
 * refuse the words).
 */
export const RIG_FACE_FEATURE = 'rig_face';

/** The gateway's bound on the held bytes (4 GiB). */
export const RIG_HELD_BYTES_MAX = 2 ** 32;

/**
 * The gateway feature that says it reads the
 * `img_under_pass` decode word (the `<img>` still showing under the
 * effects pass while its frames decode). A gateway that offers
 * `rig_report` but not this would refuse the word, so to it the report
 * says `img`.
 */
export const RIG_DECODE_UNDER_PASS_FEATURE = 'rig_decode_under_pass';

/** The report as this gateway reads it: `img_under_pass` is `img` to a gateway that does not offer the word. */
export function rigReportForGateway(control: ClientControl | null, features: ReadonlySet<string>): ClientControl | null {
  if (!control || control.type !== 'rig_report') return control;
  // a face report goes only to a gateway that reads the face words.
  const face = control.kind === 'face' || control.decode === 'table' || control.decode === 'text';
  if (face && !features.has(RIG_FACE_FEATURE)) return null;
  if (control.decode !== 'img_under_pass' || features.has(RIG_DECODE_UNDER_PASS_FEATURE)) return control;
  return { ...control, decode: 'img' };
}
/** The gateway's bound on a manifest id or a state (chars). */
export const RIG_WORD_MAX_CHARS = 64;
/** The gateway's bound on a decode time (ms). */
export const RIG_DECODE_MAX_MS = 600_000;

function rigWord(word: unknown): string | null | false {
  if (word === null || word === undefined) return null;
  return isBoundedSingleLineWord(word, RIG_WORD_MAX_CHARS) ? word : false;
}

/** The decoded memory and its scale; outside the gateway's bounds they are left off, not the report. */
function rigMemoryWire(report: object): { held_bytes?: number; scale_pct?: number } {
  const heldBytes = ownProp(report, 'heldBytes');
  if (typeof heldBytes !== 'number' || !Number.isSafeInteger(heldBytes) || heldBytes <= 0 || heldBytes > RIG_HELD_BYTES_MAX) return {};
  const scalePct = ownProp(report, 'scalePct');
  const scaled = typeof scalePct === 'number' && Number.isInteger(scalePct) && scalePct >= 1 && scalePct <= 100;
  return scaled ? { held_bytes: heldBytes, scale_pct: scalePct } : { held_bytes: heldBytes };
}

/** A face rig's mood layer; one outside the rig word rule is left off, not the report. */
function rigMoodWire(mood: unknown): { mood?: { name: string; folds_to: string } } {
  if (!isPlainObject(mood)) return {};
  const name = rigWord(ownProp(mood, 'name'));
  const foldsTo = rigWord(ownProp(mood, 'foldsTo'));
  return typeof name === 'string' && typeof foldsTo === 'string' ? { mood: { name, folds_to: foldsTo } } : {};
}

/** The decode time in whole ms (capped), null when absent, false when it is not a time. */
function rigDecodeMs(ms: unknown): number | null | false {
  if (ms === null || ms === undefined) return null;
  return typeof ms === 'number' && Number.isFinite(ms) && ms >= 0 ? Math.min(RIG_DECODE_MAX_MS, Math.round(ms)) : false;
}

function parseRigKind(value: unknown): AvatarRigKind | null {
  return RIG_KINDS.find((candidate) => candidate === value) ?? null;
}

function parseRigDecode(value: unknown): AvatarRigDecode | null | false {
  if (value === null || value === undefined) return null;
  return RIG_DECODES.find((candidate) => candidate === value) ?? false;
}

/** The `rig_report` control for `report`, or null when it is outside the wire's shape. */
export function rigReportControl(report: RigReport): ClientControl | null {
  if (!isPlainObject(report)) return null;
  const kind = parseRigKind(ownProp(report, 'kind'));
  if (kind === null) return null;
  const manifestId = rigWord(ownProp(report, 'manifestId'));
  const state = rigWord(ownProp(report, 'state'));
  const drawnAs = rigWord(ownProp(report, 'drawnAs'));
  if (manifestId === false || state === false || drawnAs === false) return null;
  const decode = parseRigDecode(ownProp(report, 'decode'));
  if (decode === false) return null;
  const decodeMs = rigDecodeMs(ownProp(report, 'decodeMs'));
  if (decodeMs === false) return null;
  return {
    type: 'rig_report',
    kind,
    ...(manifestId !== null ? { manifest_id: manifestId } : {}),
    ...(state !== null ? { state } : {}),
    ...(decode !== null ? { decode } : {}),
    ...(decodeMs !== null ? { decode_ms: decodeMs } : {}),
    ...rigMemoryWire(report),
    ...(drawnAs !== null ? { drawn_as: drawnAs } : {}),
    ...rigMoodWire(ownProp(report, 'mood')),
  };
}

/** One report's identity for deduplication (the same rig drawn the same way is sent once). */
export function rigReportKey(control: ClientControl | null): string {
  return control ? JSON.stringify(control) : '';
}
