import { afterEach, beforeEach, describe, expect, test } from 'bun:test'

import type { VoiceClientEvent } from '../src/index'
import {
  classifyTool,
  initialToolActivity,
  readToolActivity,
  reduceToolActivity,
  TOOL_ERROR_HOLD_MS,
  TOOL_SUCCESS_SHOW_MS,
  type ToolActivityState,
} from '../src/presentation'
import {
  createBoundClient,
  flushHarnessTick,
  installHarnessGlobals,
  restoreHarnessGlobals,
} from './clientHarness'

// the client half: what the brain is doing with its tools, as a
// small closed vocabulary a face can show. The brain's tool calls reach the
// client as presence transitions (reason brain_tool_started / _ended), with
// an optional brain_tool name; older gateways name it only in snapshots.
// The frontend's own tool-door calls come back as tool_receipt with an outcome.

const presence = (reason: string, brainTool?: string, outcome?: 'ok' | 'error'): VoiceClientEvent => JSON.parse(JSON.stringify({
  type: 'presence',
  presence: {
    bound: true, phase: 'thinking', radio_mode: 'cancel_assistant', idle_s: 0, anchor: null,
    last_activity_at_ms: 0, turn_id: 't1', source: 'operator', reason, seq: 1,
    ...(brainTool ? { brain_tool: brainTool } : {}),
    ...(outcome ? { brain_tool_outcome: outcome } : {}),
  },
}))

const snapshot = (tool: string | null): VoiceClientEvent => JSON.parse(JSON.stringify({
  type: 'state',
  state: { presence: { phase: 'thinking', brain_tool: tool }, chips: [], mood_current: null, features: [], seq: 1, at_ms: 1 },
}))

const receipt = (tool: string, ok: boolean): VoiceClientEvent => ({ type: 'tool_receipt', requestId: 'r1', tool, ok, ms: 12 })

function run(events: Array<[number, VoiceClientEvent]>, state: ToolActivityState = initialToolActivity) {
  for (const [at, event] of events) state = reduceToolActivity(state, event, at)
  return state
}

const boundClient = () =>
  createBoundClient({
    clientId: 'tool-activity-test',
    features: ['presence'],
    clientOptions: { model: 'm' },
  })

describe('classifyTool', () => {
  test('the closed vocabulary', () => {
    expect(classifyTool('pi_write_selection')).toBe('editing')
    expect(classifyTool('brain_herdr_start_agent')).toBe('running')
    expect(classifyTool('pi_herdr_dispatch')).toBe('running')
    expect(classifyTool('pi_herdr_report')).toBe('testing')
    expect(classifyTool('pi_internet_search')).toBe('searching')
    expect(classifyTool('moraine_search_sessions')).toBe('searching')
    expect(classifyTool('pi_home_act')).toBe('home')
    expect(classifyTool('pi_ask_operator')).toBe('asking')
    expect(classifyTool('approval_wait')).toBe('approval_wait')
    expect(classifyTool('read')).toBe('working')
    expect(classifyTool('')).toBe('working')
  })
})

describe('VoiceGatewayClient wire-to-event presence and tool activity integration', () => {
  beforeEach(installHarnessGlobals)
  afterEach(restoreHarnessGlobals)

  test('forwards named and legacy presence payloads verbatim without emitting spurious phase transitions', async () => {
    const { socket, events } = await boundClient()
    const namedInput = presence('brain_tool_started', 'pi_home_act')
    const legacyInput = presence('brain_tool_started')
    const endedInput = presence('brain_tool_ended', undefined, 'error')
    if (namedInput.type !== 'presence' || legacyInput.type !== 'presence' || endedInput.type !== 'presence') {
      throw new Error('invalid fixture')
    }

    socket.receive({ type: 'presence', ...namedInput.presence })
    socket.receive({ type: 'presence', ...legacyInput.presence })
    socket.receive({ type: 'presence', ...endedInput.presence })
    await flushHarnessTick()

    const emittedPresence = events.filter((e) => e.type === 'presence')
    expect(emittedPresence).toEqual([namedInput, legacyInput, endedInput])
    expect(events.filter((e) => e.type === 'phase')).toEqual([])
  })

  test('legacy unnamed tool start pairs with requestState() snapshot while named starts resolve immediately', async () => {
    const { client, socket } = await boundClient()
    let activity = initialToolActivity
    let stateRequests = 0
    let nowMs = 1000
    client.onEvent((event) => {
      activity = reduceToolActivity(activity, event, nowMs)
      if (event.type === 'presence' && event.presence.reason === 'brain_tool_started' && !event.presence.brain_tool) {
        if (client.requestState()) stateRequests += 1
      }
    })

    // Named start: resolves activity immediately without asking for a snapshot.
    const named = presence('brain_tool_started', 'pi_home_act')
    if (named.type !== 'presence') throw new Error('invalid fixture')
    socket.receive({ type: 'presence', ...named.presence })
    await flushHarnessTick()
    expect(stateRequests).toBe(0)
    expect(readToolActivity(activity, nowMs)).toEqual({ activity: 'home', word: 'home', tone: 'running' })

    // Legacy unnamed start: shows generic working and triggers one state request; snapshot refines it.
    nowMs = 1200
    const legacy = presence('brain_tool_started')
    if (legacy.type !== 'presence') throw new Error('invalid fixture')
    socket.receive({ type: 'presence', ...legacy.presence })
    await flushHarnessTick()
    expect(stateRequests).toBe(1)
    expect(socket.sentJson().filter((f) => typeof f === 'object' && f !== null && Reflect.get(f, 'type') === 'get_state')).toHaveLength(1)
    expect(readToolActivity(activity, nowMs)).toEqual({ activity: 'working', word: 'working', tone: 'running' })

    nowMs = 1300
    socket.receive({
      type: 'state',
      presence: { phase: 'thinking', brain_tool: 'pi_internet_search' },
      chips: [],
      mood_current: null,
      features: ['presence'],
      seq: 2,
      at_ms: 1300,
    })
    await flushHarnessTick()
    expect(readToolActivity(activity, nowMs)).toEqual({ activity: 'searching', word: 'searching', tone: 'running' })
  })
})

describe('reduceToolActivity', () => {
  test('a brain tool start shows working until the snapshot names it, then its activity', () => {
    const started = run([[1000, presence('brain_tool_started')]])
    expect(readToolActivity(started, 1000)).toEqual({ activity: 'working', word: 'working', tone: 'running' })
    const named = run([[1100, snapshot('pi_internet_search')]], started)
    expect(readToolActivity(named, 1100)).toEqual({ activity: 'searching', word: 'searching', tone: 'running' })
    const ended = run([[3000, presence('brain_tool_ended')]], named)
    expect(readToolActivity(ended, 3000)).toEqual({ activity: null, word: null, tone: null })
  })

  test('a start that names its tool shows the activity at once (gateway since 2026-09-25)', () => {
    const started = run([[1000, presence('brain_tool_started', 'pi_home_act')]])
    expect(readToolActivity(started, 1000)).toEqual({ activity: 'home', word: 'home', tone: 'running' })
  })

  test('an error receipt holds for 5 s; a success inside the hold does not clear it', () => {
    const failed = run([[1000, receipt('pi_home_act', false)]])
    expect(readToolActivity(failed, 1000)).toMatchObject({ activity: 'home', tone: 'error' })
    const after = run([[2000, receipt('pi_internet_search', true)], [2500, presence('brain_tool_started')], [2600, snapshot('pi_code_search')]], failed)
    expect(readToolActivity(after, 2600)).toMatchObject({ activity: 'home', tone: 'error' })
    expect(readToolActivity(after, 1000 + TOOL_ERROR_HOLD_MS - 1)).toMatchObject({ tone: 'error' })
    // after the hold the error is gone
    expect(readToolActivity(after, 1000 + TOOL_ERROR_HOLD_MS)).toEqual({ activity: null, word: null, tone: null })
  })

  test('a success shows briefly, then clears', () => {
    const ok = run([[1000, receipt('pi_write_selection', true)]])
    expect(readToolActivity(ok, 1200)).toEqual({ activity: 'editing', word: 'editing', tone: 'success' })
    expect(readToolActivity(ok, 4000)).toEqual({ activity: null, word: null, tone: null })
  })

  test('an empty snapshot clears a running tool; a disconnect clears everything', () => {
    const running = run([[1000, presence('brain_tool_started')], [1050, snapshot('pi_herdr_dispatch')]])
    expect(readToolActivity(run([[1200, snapshot(null)]], running), 1200).activity).toBeNull()
    const failed = run([[1000, receipt('pi_home_act', false)]])
    expect(readToolActivity(run([[1100, { type: 'disconnected' }]], failed), 1100).activity).toBeNull()
  })

  test("a brain tool's end shows its real outcome: error holds 5 s, ok shows briefly (gateway since 2026-09-26)", () => {
    const failed = run([[1000, presence('brain_tool_started', 'pi_home_act')], [2000, presence('brain_tool_ended', undefined, 'error')]])
    expect(readToolActivity(failed, 2000)).toEqual({ activity: 'home', word: 'home', tone: 'error' })
    const held = run([[2500, presence('brain_tool_started', 'pi_internet_search')]], failed)
    expect(readToolActivity(held, 2500)).toMatchObject({ activity: 'home', tone: 'error' })
    expect(readToolActivity(held, 2000 + TOOL_ERROR_HOLD_MS - 1)).toMatchObject({ tone: 'error' })
    expect(readToolActivity(held, 2000 + TOOL_ERROR_HOLD_MS).activity).toBeNull()

    const ok = run([[1000, presence('brain_tool_started', 'pi_write_selection')], [2000, presence('brain_tool_ended', undefined, 'ok')]])
    expect(readToolActivity(ok, 2000)).toEqual({ activity: 'editing', word: 'editing', tone: 'success' })
    expect(readToolActivity(ok, 2000 + TOOL_SUCCESS_SHOW_MS).activity).toBeNull()
  })

  test('an end without an outcome (an older gateway) just clears the running tool', () => {
    const ended = run([[1000, presence('brain_tool_started', 'pi_home_act')], [2000, presence('brain_tool_ended')]])
    expect(readToolActivity(ended, 2000)).toEqual({ activity: null, word: null, tone: null })
  })

  test('the reducer is pure: it never mutates its input', () => {
    const before = run([[1000, receipt('pi_home_act', false)]])
    const frozen = JSON.stringify(before)
    reduceToolActivity(before, receipt('pi_code_search', true), 1500)
    reduceToolActivity(before, presence('brain_tool_started'), 1600)
    expect(JSON.stringify(before)).toBe(frozen)
    expect(reduceToolActivity(before, { type: 'phase', phase: 'thinking' }, 1700)).toBe(before)
  })
})
