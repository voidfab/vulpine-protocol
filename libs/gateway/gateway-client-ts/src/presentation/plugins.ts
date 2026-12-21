import type { VoiceClientEvent } from '../index'
import {
  initialBackgroundWorkReceipts,
  reduceBackgroundWorkReceipts,
  type BackgroundWorkReceipt,
  type BackgroundWorkReceiptState,
} from './backgroundWorkReceipts'
import {
  initialHerdrAttention,
  reduceHerdrAttention,
  type HerdrAttentionEntry,
  type HerdrAttentionState,
} from './herdrAttention'

/**
 * Layer 4, shared by every Frontend Skin: a Voice Plugin consumes
 * protocol events through a pure reducer, and every frame its state is read
 * once into a `PluginReading` — plain data a chassis or frame renders at the
 * density it has room for. Plugins are bundled in-tree and registered at
 * build time; no runtime code loading (open call 3).
 */
export const PLUGIN_DENSITIES = ['glance', 'peek', 'panel'] as const

/**
 * `glance`: a lamp or a number for the tightest slot. `peek`: one line (a
 * bud, a chip, a subtitle). `panel`: the full list, for a surface with room
 * (Operations, a rail).
 */
export type PluginDensity = (typeof PLUGIN_DENSITIES)[number]

/**
 * A peek is written two ways: `line`, a short sentence, and `tag`, a
 * chip-length form led by the plugin's mark.
 */
export type PeekForm = 'line' | 'tag'

export const VOICE_PLUGIN_IDS = ['herdr', 'receipts'] as const

export type VoicePluginId = (typeof VOICE_PLUGIN_IDS)[number]

/** The slot a plugin contributes to. */
export type PluginSlot = 'attention' | 'receipts'

export type PluginItemTone = 'attention' | 'done' | 'cancelled' | 'failed'

/** One row of the panel density. */
export interface PluginItem {
  key: string
  title: string
  detail: string
  /** A secondary line: the pane id, where a receipt's payload went. */
  note?: string
  tone: PluginItemTone
  atMs: number
}

/** The panel density's card copy: Operations draws it around the rows. */
export interface PluginPanelCopy {
  /** The card heading. */
  title: string
  /** The heading's right-hand summary, such as "2 fresh". */
  summary: string
  /** The line shown instead of the rows when there are none. */
  empty: string
  /** The privacy caption under the rows: what the plugin keeps and what it never shows. */
  caption: string
}

/** A plugin's state as a chassis sees it, computed once per frame. */
export interface PluginReading {
  id: VoicePluginId
  label: string
  /** The glance: what the lamp or counter shows. Lit when above zero. */
  count: number
  /** The peek as a sentence; empty when there is nothing to say. */
  line: string
  /** The peek as a chip, without its mark; empty when there is nothing to say. */
  tag: string
  /** The chip's leading mark. */
  mark: string
  /** The panel rows, newest or most urgent first. */
  items: readonly PluginItem[]
  /** The panel density's card copy. */
  panel: PluginPanelCopy
}

export interface VoicePlugin<State> {
  id: VoicePluginId
  label: string
  slot: PluginSlot
  /** The event types the reducer reacts to, besides session and disconnect resets. */
  consumes: readonly VoiceClientEvent['type'][]
  initial: State
  reduce(state: State, event: VoiceClientEvent): State
  read(state: State): PluginReading
}

/** Every plugin's reading, keyed by id: a frame's `plugins`. */
export type PluginReadings = Record<VoicePluginId, PluginReading>

/**
 * Herdr attention: panes waiting on the operator. The glance is the number of
 * blocked panes; the panel lists every fresh pane, blocked first.
 */
export function herdrAttentionReading(
  entries: readonly HerdrAttentionEntry[],
  blocked = entries.filter((entry) => entry.status === 'blocked').length,
): PluginReading {
  return {
    id: 'herdr',
    label: 'Herdr attention',
    count: blocked,
    line: blocked <= 0 ? '' : blocked === 1 ? 'A pane is waiting' : `${blocked} panes waiting`,
    tag: blocked <= 0 ? '' : blocked === 1 ? 'pane waiting' : `${blocked} panes waiting`,
    mark: '▲',
    items: entries.map((entry) => ({
      key: `${entry.target}:${entry.paneId}`,
      title: entry.target,
      detail: entry.status === 'blocked' ? 'Needs attention' : 'Finished',
      note: entry.paneId,
      tone: entry.status === 'blocked' ? 'attention' : 'done',
      atMs: entry.observedAtMs,
    })),
    panel: {
      title: 'Agent attention',
      summary: `${entries.length} fresh`,
      empty: 'No fresh agent attention.',
      caption: 'Lifecycle attention only. No transcript or terminal content is shown.',
    },
  }
}

export const herdrAttentionPlugin: VoicePlugin<HerdrAttentionState> = {
  id: 'herdr',
  label: 'Herdr attention',
  slot: 'attention',
  consumes: ['herdr_agent_lifecycle'],
  initial: initialHerdrAttention,
  reduce: reduceHerdrAttention,
  read: (state) => herdrAttentionReading(state.entries),
}

/**
 * Background receipts: work vulpine settled this session. The glance is the
 * uncapped count of completed work; the panel lists the latest receipts of
 * every outcome.
 */
export function backgroundReceiptsReading(
  entries: readonly BackgroundWorkReceipt[],
  completed: number,
): PluginReading {
  return {
    id: 'receipts',
    label: 'Background receipts',
    count: completed,
    line: completed <= 0 ? '' : `Work settled · ${completed}`,
    tag: completed <= 0 ? '' : 'work settled',
    mark: '✓',
    items: entries.map((receipt) => ({
      key: receipt.eventId,
      title: receipt.workId,
      detail: receipt.state.charAt(0).toUpperCase() + receipt.state.slice(1),
      note: receipt.payloadRetained ? 'Payload retained upstream at settlement' : 'Metadata only',
      tone: receipt.state === 'completed' ? 'done' : receipt.state,
      atMs: receipt.settledAtMs,
    })),
    panel: {
      title: 'Background work',
      summary: `${entries.length} settled`,
      empty: 'No background work has settled in this continuity.',
      caption: 'Terminal metadata only. Result and failure content never reach this screen.',
    },
  }
}

export const backgroundReceiptsPlugin: VoicePlugin<BackgroundWorkReceiptState> = {
  id: 'receipts',
  label: 'Background receipts',
  slot: 'receipts',
  consumes: ['background_work_settled'],
  initial: initialBackgroundWorkReceipts,
  reduce: reduceBackgroundWorkReceipts,
  read: (state) => backgroundReceiptsReading(state.entries, state.completedCount),
}

/** Each plugin's reducer state, keyed by plugin id. */
export interface PluginStates {
  herdr: HerdrAttentionState
  receipts: BackgroundWorkReceiptState
}

type PluginTable = { [Id in VoicePluginId]: VoicePlugin<PluginStates[Id]> }

const PLUGINS: PluginTable = {
  herdr: herdrAttentionPlugin,
  receipts: backgroundReceiptsPlugin,
}

/** The bundled plugins, in slot order. The Admin's Glyph projection mirrors this list. */
export const VOICE_PLUGINS: readonly VoicePlugin<never>[] = VOICE_PLUGIN_IDS.map((id) => /* SAFETY: runtime contract guarantees narrowed type at this boundary */ PLUGINS[id] as VoicePlugin<never>)

export function pluginFor<Id extends VoicePluginId>(id: Id): VoicePlugin<PluginStates[Id]> {
  return PLUGINS[id]
}

export const initialPluginStates: PluginStates = {
  herdr: herdrAttentionPlugin.initial,
  receipts: backgroundReceiptsPlugin.initial,
}

/** Every plugin reduces every event; an unchanged plugin keeps its state object. */
export function reducePlugins(states: PluginStates, event: VoiceClientEvent): PluginStates {
  const herdr = herdrAttentionPlugin.reduce(states.herdr, event)
  const receipts = backgroundReceiptsPlugin.reduce(states.receipts, event)
  return herdr === states.herdr && receipts === states.receipts ? states : { herdr, receipts }
}

/** Read every plugin once for a frame. */
export function readPlugins(states: PluginStates): PluginReadings {
  return {
    herdr: herdrAttentionPlugin.read(states.herdr),
    receipts: backgroundReceiptsPlugin.read(states.receipts),
  }
}

/** Readings with only the glance counts set: showcase knobs and test frames. */
export function pluginReadingsFromCounts(counts: Partial<Record<VoicePluginId, number>> = {}): PluginReadings {
  return {
    herdr: herdrAttentionReading([], counts.herdr ?? 0),
    receipts: backgroundReceiptsReading([], counts.receipts ?? 0),
  }
}

/**
 * Readings from the entry lists alone, for a surface handed entries rather
 * than reducer state (Operations without a frame, the showcase, tests). The
 * receipts glance counts the completed entries it can see.
 */
export function pluginReadingsFromEntries(
  herdr: readonly HerdrAttentionEntry[],
  receipts: readonly BackgroundWorkReceipt[],
): PluginReadings {
  return {
    herdr: herdrAttentionReading(herdr),
    receipts: backgroundReceiptsReading(receipts, receipts.filter((receipt) => receipt.state === 'completed').length),
  }
}
