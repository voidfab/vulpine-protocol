/**
 * The one rig line — "rig: vulpi v4 · clip ·
 * thinking · snapshots decoded in 569 ms · 4.9 MB held at 25%" — that the
 * Admin's avatar card prints for a session's `avatar_rig` row and Vigil's
 * Diagnostics → Presentation Rig row prints for the report it sends. Both
 * read the same wire fields (the `rig_report` control and the Admin row
 * carry the same names), so both call this function; before Vigil kept a
 * pinned copy of the Admin's (rigLine.ts). Pure.
 */
import type { AdminAvatarRig } from '@voidfab/vulpine-protocol';
import { isBoundedSingleLineWord } from '#textBoundary';
import { RIG_WORD_MAX_CHARS, rigReportControl, type RigReport } from './rigReport';

/** The rig fields the line reads: the Admin row's `avatar_rig` and the `rig_report` control share them. */
export type RigLineFields = Pick<AdminAvatarRig, 'kind' | 'manifest_id' | 'state' | 'decode' | 'decode_ms' | 'held_bytes' | 'scale_pct' | 'drawn_as'>;

/** The rig kinds the line names; any other kind is no line. */
const RIG_LINE_KINDS: readonly string[] = ['portrait', 'clip', 'face'];

/** The decode words the line prints for each wire decode value. */
export const RIG_DECODE_WORDS: Readonly<Record<string, string>> = {
  // a face rig draws from its face-state table, or as text.
  table: 'table',
  text: 'text',
  img: 'img (the browser plays the clip)',
  // the `<img>` still shows under the effects pass while its frames decode.
  img_under_pass: 'img under the pass (frames decoding)',
  still: 'still (reduced motion)',
  image_decoder: 'image_decoder',
  snapshots: 'snapshots',
  atlas: 'atlas',
};

/** The decode paths that are not a frame decoder: the line prints no decode time for them. */
const NOT_A_DECODER: readonly string[] = ['img', 'still', 'img_under_pass', 'table', 'text'];

/**: the decoded frames' memory — "4.9 MB held at 25%" — the reliable number (the process's growth is noisy); null without a reading. */
export function rigMemory(heldBytes: unknown, scalePct: unknown): string | null {
  if (typeof heldBytes !== 'number' || !Number.isSafeInteger(heldBytes) || heldBytes <= 0) return null;
  const mb = heldBytes / 1_000_000;
  const size = mb >= 10 ? `${Math.round(mb)} MB` : `${mb.toFixed(1)} MB`;
  const scale = typeof scalePct === 'number' && Number.isInteger(scalePct) && scalePct >= 1 && scalePct <= 100 ? ` at ${scalePct}%` : '';
  return `${size} held${scale}`;
}

/**
 * The frontend's avatar rig as it last reported it, so the owner
 * sees why the fox shows a still (reduced motion, the `<img>` under the pass
 * while frames decode, or a slow decode); null for no rig, or a kind outside
 * the closed set. A word outside the rig word rule (a manifest id, a state,
 * a fold) or a decode word outside the closed set is left out of the line.
 */
export function avatarRigLine(rig: RigLineFields | null | undefined): string | null {
  if (!rig || typeof rig !== 'object' || !RIG_LINE_KINDS.includes(rig.kind)) return null;
  const parts: string[] = [];
  if (isBoundedSingleLineWord(rig.manifest_id, RIG_WORD_MAX_CHARS)) parts.push(rig.manifest_id);
  parts.push(rig.kind);
  if (isBoundedSingleLineWord(rig.state, RIG_WORD_MAX_CHARS)) {
    // a face's fold — "sleepy drawn as sad".
    const drawnAs = isBoundedSingleLineWord(rig.drawn_as, RIG_WORD_MAX_CHARS) && rig.drawn_as !== rig.state ? rig.drawn_as : null;
    parts.push(drawnAs ? `${rig.state} drawn as ${drawnAs}` : rig.state);
  }
  const decode = typeof rig.decode === 'string' && Object.hasOwn(RIG_DECODE_WORDS, rig.decode)
    ? RIG_DECODE_WORDS[rig.decode]
    : undefined;
  if (decode) {
    const ms = rig.decode_ms;
    const timed = !NOT_A_DECODER.includes(/* SAFETY: runtime contract guarantees narrowed type at this boundary */ rig.decode as string) && typeof ms === 'number' && Number.isSafeInteger(ms) && ms >= 0;
    parts.push(timed ? `${decode} decoded in ${ms} ms` : decode);
  }
  const held = rigMemory(rig.held_bytes, rig.scale_pct);
  if (held) parts.push(held);
  return `rig: ${parts.join(' · ')}`;
}

/**
 * The line the Admin prints for a report a skin sends: the report as the
 * wire carries it (`rigReportControl`), then `avatarRigLine`; null for no
 * report or one outside the wire's shape (the skin never sends it).
 */
export function rigReportLine(report: RigReport | null | undefined): string | null {
  const control = report ? rigReportControl(report) : null;
  return control?.type === 'rig_report' ? avatarRigLine(control) : null;
}
