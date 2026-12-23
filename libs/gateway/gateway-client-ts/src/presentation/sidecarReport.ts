/**
 * The health of the window a skin
 * runs beside it (the Glyph's conversation window), carried to the gateway
 * as the `sidecar_report` client control so the Admin's Live sessions row
 * reads "conversation window restarting (1 of 2)" or "conversation window
 * stopped". Behind the hello feature `sidecar_report`: the skin declares it
 * (`sidecarReport: true` on the client) and sends the frame only to a
 * gateway whose hello offered it.
 */
import type { ClientControl } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '#textBoundary';

/** The window's health as the Glyph's shell says it (src-tauri convo_sidecar.rs `SidecarHealth`). */
export type SidecarHealth = {
  /** The window's client word: `convo-gpui`, `convo-freya`, `convo`. */
  name: string;
  /** One of {@link SIDECAR_STATES}. */
  state: string;
  /** The restart it is on while `restarting` (1 = the first), else the restarts used. */
  restarts: number;
  /** The restarts allowed before it is given up. */
  restartLimit: number;
};

/** The hello feature both sides name. */
export const SIDECAR_REPORT_FEATURE = 'sidecar_report';

/** The frame's closed state words (protocol `AdminSidecarState`). */
export const SIDECAR_STATES = ['running', 'restarting', 'gave_up', 'exited', 'failed', 'off'] as const;

/** The gateway's bound on the restarts (admin_markers `MAX_SIDECAR_RESTARTS`). */
export const SIDECAR_MAX_RESTARTS = 16;

const WORD = /^[a-z0-9_-]{1,32}$/;
const count = (value: unknown): value is number => typeof value === 'number' && Number.isInteger(value) && value >= 0;
const isSidecarState = (value: unknown): value is (typeof SIDECAR_STATES)[number] =>
  SIDECAR_STATES.some((candidate) => candidate === value);

/** The `sidecar_report` control for `health`, or null when it is outside the gateway's bounds (a name that is not a
 * word, a state it does not know, restarts past the limit or a limit over 16). */
export function sidecarReportControl(health: SidecarHealth | null | undefined): ClientControl | null {
  if (!isPlainObject(health)) return null;
  const name = ownProp(health, 'name');
  const state = ownProp(health, 'state');
  const restarts = ownProp(health, 'restarts');
  const restartLimit = ownProp(health, 'restartLimit');
  if (typeof name !== 'string' || !WORD.test(name) || !isSidecarState(state)) return null;
  if (!count(restarts) || !count(restartLimit) || restartLimit > SIDECAR_MAX_RESTARTS || restarts > restartLimit) return null;
  return { type: 'sidecar_report', name, state, restarts, restart_limit: restartLimit };
}

/** The shell's event payload (snake case) as a health, or null when it is not one. */
export function sidecarHealthFrom(value: unknown): SidecarHealth | null {
  if (!isPlainObject(value)) return null;
  const name = ownProp(value, 'name');
  const state = ownProp(value, 'state');
  const restarts = ownProp(value, 'restarts');
  const restartLimit = ownProp(value, 'restart_limit');
  if (typeof name !== 'string' || typeof state !== 'string' || typeof restarts !== 'number' || typeof restartLimit !== 'number') {
    return null;
  }
  const health: SidecarHealth = { name, state, restarts, restartLimit };
  return sidecarReportControl(health) ? health : null;
}
