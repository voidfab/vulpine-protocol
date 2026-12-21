import { describe, expect, test } from 'bun:test'

import type { PresenceState, VoiceClientEvent } from '../src/index'
import {
  initialPanelPending,
  nextPanelPendingChange,
  PANEL_FAILED_SHOW_MS,
  PANEL_LOAD_TIMEOUT_MS,
  PANEL_SKELETON_DELAY_MS,
  readPanelPending,
  reducePanelPending,
  type PanelPendingState,
} from '../src/presentation'

//
// the gateway names, on a brain tool's start, the shape of the panel that call may put up (`brain_tool_panel`). The
// panel shows that shape's skeleton while it loads, the render replaces it in place, a call that ends with no panel
// takes it away, and a panel that never comes times out into the panel's error words.

const presence = (reason: string, extra: Partial<PresenceState> = {}): VoiceClientEvent => ({
  type: 'presence',
  presence: {
    bound: true, phase: 'thinking', radio_mode: 'cancel_assistant', idle_s: 0, anchor: null,
    last_activity_at_ms: 0, turn_id: 't1', source: 'operator', reason, seq: 1, ...extra,
  },
})

const started = (tool: string, panel?: 'card' | 'chart' | 'page') =>
  presence('brain_tool_started', { brain_tool: tool, ...(panel ? { brain_tool_panel: panel } : {}) })
const ended = presence('brain_tool_ended', { brain_tool_outcome: 'ok' })
const render: VoiceClientEvent = {
  type: 'render',
  render: { renderId: 'render-1', kind: 'card.v1', data: /* SAFETY: test fixture narrows runtime value to asserted type */ {} as never, status: 'complete', ttlMs: null, turnId: 't1' },
}

function run(events: Array<[number, VoiceClientEvent]>, state: PanelPendingState = initialPanelPending) {
  for (const [at, event] of events) state = reducePanelPending(state, event, at)
  return state
}

describe('a panel that is on its way', () => {
  test('a call that may put a card up shows the card skeleton after a short grace, until the render lands', () => {
    const waiting = run([[1_000, started('pi_utility', 'card')]])
    // no flash for a call that answers at once
    expect(readPanelPending(waiting, 1_000 + PANEL_SKELETON_DELAY_MS - 1)).toEqual({ show: 'none' })
    expect(readPanelPending(waiting, 1_000 + PANEL_SKELETON_DELAY_MS)).toEqual({ show: 'skeleton', shape: 'card' })
    const landed = reducePanelPending(waiting, render, 1_900)
    expect(readPanelPending(landed, 1_900)).toEqual({ show: 'none' })
  })

  test('the skeleton takes the shape the gateway named: a chart, a page', () => {
    expect(readPanelPending(run([[0, started('pi_show_render', 'chart')]]), 500)).toEqual({ show: 'skeleton', shape: 'chart' })
    expect(readPanelPending(run([[0, started('pi_show_page', 'page')]]), 500)).toEqual({ show: 'skeleton', shape: 'page' })
  })

  test('a call that puts no panel up shows nothing, and an older gateway that names none shows nothing', () => {
    expect(readPanelPending(run([[0, started('pi_home_act')]]), 5_000)).toEqual({ show: 'none' })
    expect(readPanelPending(run([[0, presence('brain_tool_started')]]), 5_000)).toEqual({ show: 'none' })
  })

  test('a call that ends with no panel takes the skeleton away', () => {
    const state = run([[0, started('pi_utility', 'card')], [600, ended]])
    expect(readPanelPending(state, 700)).toEqual({ show: 'none' })
    expect(run([[0, started('pi_utility', 'card')], [600, /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'disconnected' } as VoiceClientEvent]])).toEqual(initialPanelPending)
  })

  test('a panel that never comes times out into the panel\'s error words, held a while, then gone', () => {
    let state = run([[0, started('pi_show_page', 'page')]])
    expect(readPanelPending(state, PANEL_LOAD_TIMEOUT_MS - 1).show).toBe('skeleton')
    expect(readPanelPending(state, PANEL_LOAD_TIMEOUT_MS)).toEqual({ show: 'failed', shape: 'page', words: 'The page did not load.' })
    // the call ending after the time out does not take the words away early
    state = reducePanelPending(state, ended, PANEL_LOAD_TIMEOUT_MS + 100)
    expect(readPanelPending(state, PANEL_LOAD_TIMEOUT_MS + 200).show).toBe('failed')
    expect(readPanelPending(state, PANEL_LOAD_TIMEOUT_MS + PANEL_FAILED_SHOW_MS)).toEqual({ show: 'none' })
    // a render that comes late replaces the words
    const late = run([[0, started('pi_utility', 'chart')], [PANEL_LOAD_TIMEOUT_MS + 50, render]])
    expect(readPanelPending(late, PANEL_LOAD_TIMEOUT_MS + 60)).toEqual({ show: 'none' })
    expect(readPanelPending(run([[0, started('x', 'card')]]), PANEL_LOAD_TIMEOUT_MS)).toEqual({ show: 'failed', shape: 'card', words: 'The card did not load.' })
    expect(readPanelPending(run([[0, started('x', 'chart')]]), PANEL_LOAD_TIMEOUT_MS)).toEqual({ show: 'failed', shape: 'chart', words: 'The chart did not load.' })
  })

  test('one timer: the next moment the reading changes, or null at rest', () => {
    expect(nextPanelPendingChange(initialPanelPending, 0)).toBeNull()
    const state = run([[1_000, started('pi_utility', 'card')]])
    expect(nextPanelPendingChange(state, 1_000)).toBe(1_000 + PANEL_SKELETON_DELAY_MS)
    expect(nextPanelPendingChange(state, 1_000 + PANEL_SKELETON_DELAY_MS)).toBe(1_000 + PANEL_LOAD_TIMEOUT_MS)
    expect(nextPanelPendingChange(state, 1_000 + PANEL_LOAD_TIMEOUT_MS)).toBe(1_000 + PANEL_LOAD_TIMEOUT_MS + PANEL_FAILED_SHOW_MS)
    expect(nextPanelPendingChange(state, 1_000 + PANEL_LOAD_TIMEOUT_MS + PANEL_FAILED_SHOW_MS)).toBeNull()
  })
})
