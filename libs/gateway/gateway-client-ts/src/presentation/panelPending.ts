/**
 * A panel on its way, for the render
 * panel's skeleton.
 *
 * The gateway decides which brain tool calls may put a panel up (its panel
 * producers and its render door) and names the panel's shape on the call's
 * start (`presence` `brain_tool_started` with `brain_tool_panel`: card,
 * chart or page). From that moment the panel is loading:
 * - after a short grace (no flash for a call that answers at once) the panel
 *   shows that shape's skeleton;
 * - the render replaces it in place;
 * - a call that ends with no render takes it away (it put no panel up);
 * - a panel that never comes times out into the panel's error words, which
 *   stay a while and then go (a render that comes after still replaces them).
 * An older gateway names no shape, so nothing changes for it.
 */
import type { PanelShape } from '@voidfab/vulpine-protocol'
import type { VoiceClientEvent } from '../index'

export type { PanelShape }

/** No skeleton for a call that answers sooner than this. */
export const PANEL_SKELETON_DELAY_MS = 200
/** A panel still not here this long after its call began did not load. */
export const PANEL_LOAD_TIMEOUT_MS = 12_000
/** How long the error words stay. */
export const PANEL_FAILED_SHOW_MS = 8_000

export type PanelPendingState =
  | { phase: 'idle' }
  | { phase: 'waiting'; shape: PanelShape; since: number }
  | { phase: 'failed'; shape: PanelShape; until: number }

export type PanelPendingReading =
  | { show: 'none' }
  | { show: 'skeleton'; shape: PanelShape }
  | { show: 'failed'; shape: PanelShape; words: string }

export const initialPanelPending: PanelPendingState = { phase: 'idle' }

/** The panel's error words, by its shape. */
export const PANEL_FAILED_WORDS: Readonly<Record<PanelShape, string>> = {
  card: 'The card did not load.',
  chart: 'The chart did not load.',
  page: 'The page did not load.',
}

const SHAPES: ReadonlySet<string> = new Set(['card', 'chart', 'page'])

/** A waiting panel whose time ran out is a failed one from then on. */
function settle(state: PanelPendingState, nowMs: number): PanelPendingState {
  if (!Number.isFinite(nowMs) || state.phase !== 'waiting' || !Number.isFinite(state.since)) return state
  if (nowMs < state.since + PANEL_LOAD_TIMEOUT_MS) return state
  return { phase: 'failed', shape: state.shape, until: state.since + PANEL_LOAD_TIMEOUT_MS + PANEL_FAILED_SHOW_MS }
}

export function reducePanelPending(state: PanelPendingState, event: VoiceClientEvent, nowMs: number): PanelPendingState {
  if (event.type === 'disconnected') return initialPanelPending
  // the panel landed (whatever it is): it takes the skeleton's or the words' place
  if (event.type === 'render') return initialPanelPending
  if (!Number.isFinite(nowMs)) return state
  const settled = settle(state, nowMs)
  // the brain's turn is over: a panel still waiting is not coming
  if (event.type === 'turn_completed') return settled.phase === 'waiting' ? initialPanelPending : settled
  if (event.type !== 'presence' || !event.presence || typeof event.presence !== 'object') return state
  const reason: unknown = Reflect.get(event.presence, 'reason')
  if (reason === 'brain_tool_started') {
    const shape: unknown = Reflect.get(event.presence, 'brain_tool_panel')
    // SAFETY: SHAPES contains exclusively PanelShape members.
    if (typeof shape === 'string' && SHAPES.has(shape)) return { phase: 'waiting', shape: /* SAFETY: runtime contract guarantees narrowed type at this boundary */ shape as PanelShape, since: nowMs }
    return settled
  }
  if (reason === 'brain_tool_ended') return settled.phase === 'waiting' ? initialPanelPending : settled
  return settled
}

/** What the panel shows now for a panel on its way. */
export function readPanelPending(state: PanelPendingState, nowMs: number): PanelPendingReading {
  if (!Number.isFinite(nowMs)) return { show: 'none' }
  const settled = settle(state, nowMs)
  if (settled.phase === 'failed') {
    if (!SHAPES.has(settled.shape) || !Number.isFinite(settled.until)) return { show: 'none' }
    return nowMs < settled.until ? { show: 'failed', shape: settled.shape, words: PANEL_FAILED_WORDS[settled.shape] } : { show: 'none' }
  }
  if (settled.phase === 'waiting' && SHAPES.has(settled.shape) && Number.isFinite(settled.since) && nowMs >= settled.since + PANEL_SKELETON_DELAY_MS) {
    return { show: 'skeleton', shape: settled.shape }
  }
  return { show: 'none' }
}

/** When the reading next changes (ms on the same clock), or null at rest: one timer, never a loop. */
export function nextPanelPendingChange(state: PanelPendingState, nowMs: number): number | null {
  if (!Number.isFinite(nowMs)) return null
  const settled = settle(state, nowMs)
  if (settled.phase === 'failed') return nowMs < settled.until ? settled.until : null
  if (settled.phase === 'waiting') {
    const grace = settled.since + PANEL_SKELETON_DELAY_MS
    return nowMs < grace ? grace : settled.since + PANEL_LOAD_TIMEOUT_MS
  }
  return null
}
