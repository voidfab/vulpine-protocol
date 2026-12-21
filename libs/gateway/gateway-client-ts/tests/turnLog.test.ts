import { beforeAll, describe, expect, test } from 'bun:test'

import type { VoiceClientEvent } from '../src/index'
import {
  initialTurnLog, jobStateWord, jobsOfTurn, liveJobs, panelLive, readoutWord, reduceTurnLog, toolLabel, TURN_LOG_MAX, turnText,
  type LogTurn, type RenderFrame, type TurnLog, type TurnLogInput,
} from '../src/presentation'
import { fixtureLines, replayThroughCore, type Stamped } from './turnLogReplay'

// the conversation log's reducer over the events a skin really receives. The 30-turn fixture
// (tests/fixtures/conversation.jsonl, synthetic plan) is replayed through the REAL Client Core on a
// fake socket (tests/turnLogReplay.ts); every `out` line is the window's own act. The ordering traps the wire sets
// (turn_started after the tool calls, a transcript with no turn id, a panel that names its turn late, a readout that
// looks like a brain turn) are each pinned below.

function reduce(inputs: Array<Pick<Stamped, 'atMs' | 'input'>>, from: TurnLog = initialTurnLog): TurnLog {
  return inputs.reduce((log, { atMs, input }) => reduceTurnLog(log, input, atMs), from)
}

let replay: Stamped[] = []
let log: TurnLog = initialTurnLog
beforeAll(async () => {
  replay = (await replayThroughCore()).inputs
  log = reduce(replay)
})

type Expected = {
  kind?: LogTurn['kind']
  user?: string | null
  typed?: boolean
  readout?: string | null
  actions?: string[]
  jobs?: string[]
  panels?: string[]
  interrupted?: boolean
  error?: string
  ask?: string
  revised?: boolean
}

/** The plan's 30 rows (scout-repo "Fixture shapes" A), as the log must show them. */
const PLAN: Expected[] = [
  { user: 'How is the fleet doing?', actions: ['fleet status:ok', 'show a panel:ok'], panels: ['bar.v1:complete:1'] },
  { user: 'What is on my list for today?', typed: true },
  { user: 'Thanks, that helps.' },
  { user: 'What does the week look like?', actions: ['show a panel:ok'], panels: ['line.v1:complete:3'] },
  { user: 'Check my reminders.', actions: ['reminders:error'] },
  { user: 'Tell me a long story about the garden.', interrupted: true },
  { user: 'Turn on lamp two.', readout: 'gateway_report' },
  { user: 'Turn off every lamp in room two.', actions: ['home action:ok'], ask: 'Turn off all four lamps in room two?=Yes.:confirmed' },
  { user: 'Look into what changed in the release notes this week.', actions: ['background work:ok'], jobs: ['Background work:done'] },
  { user: 'What time is it?' },
  { user: 'And the date?' },
  { user: 'How long until noon?' },
  { user: null, readout: 'background_relay' },
  { user: 'Ask the build pane to run the tests.', actions: ['dispatch an agent:ok'], jobs: ['Agent · fixture-pipeline:done'] },
  { user: 'Show me updates by hour.', actions: ['show a panel:ok'], panels: ['heatmap.v1:complete:1'] },
  { user: 'Read me the saved article.', readout: 'gateway_report', jobs: ['Reading · A synthetic article:done'] },
  { kind: 'door', user: null, actions: ['system status:ok'] },
  { user: 'Pause the reading.', readout: 'gateway_report' },
  { user: null, readout: 'herdr_notice' },
  { user: 'Keep reading.', readout: 'gateway_report' },
  { user: null, readout: 'gateway_report', jobs: ['Alarm:stopped'] },
  { user: 'List the hosts.', actions: ['fleet status:ok', 'show a panel:ok'], panels: ['table.v1:complete:1'] },
  { user: 'Say that again.', error: 'tts_adapter_failed' },
  { user: 'Tell me about the fixture, and look up the changelog in the background.', actions: ['background work:ok'], jobs: ['Background work:failed'] },
  { user: 'Set a timer for fifty minutes.', actions: ['puck timer:ok'], revised: true },
  { user: null, readout: 'background_relay' },
  { user: 'Show the load trend.', actions: ['show a panel:ok'], panels: ['sparkline.v1:complete:1'] },
  { user: 'Flash the queue length.', actions: ['show a panel:ok'], panels: ['bar.v1:complete:1'] },
  { kind: 'session', user: null },
  { user: 'Goodnight.' },
]

function shape(turn: LogTurn, from: TurnLog): Required<Expected> {
  return {
    kind: turn.kind,
    user: turn.user ? turn.user.lines.join(' ') : null,
    typed: turn.user?.typed ?? false,
    readout: turn.readout,
    actions: turn.actions.map((action) => `${action.label}:${action.state}`),
    jobs: jobsOfTurn(from, turn.key).map((job) => `${job.label}:${job.state}`),
    panels: turn.panels.map((panel) => `${panel.kind}:${panel.frame.status}:${panel.updates}`),
    interrupted: turn.interrupted,
    error: turn.error?.code ?? '',
    ask: turn.ask ? `${turn.ask.title}=${turn.ask.answer}:${turn.ask.outcome}` : '',
    revised: turn.user?.revised ?? false,
  }
}

const expected = (row: Expected): Required<Expected> => ({
  kind: 'turn', user: null, typed: false, readout: null, actions: [], jobs: [], panels: [], interrupted: false, error: '', ask: '', revised: false, ...row,
})

describe('the 30-turn fixture through the real Client Core', () => {
  test('reduces to 30 entries, one per plan row, with the expected actions, jobs and panels', () => {
    expect(fixtureLines()).toHaveLength(434)
    expect(log.turns).toHaveLength(30)
    log.turns.forEach((turn, index) => {
      expect({ row: index + 1, ...shape(turn, log) }).toEqual({ row: index + 1, ...expected(PLAN[index]) })
    })
    expect(log.ended).toEqual({ atMs: 192386, cause: 'end_session' })
    expect(log.parkedPanels).toEqual([])
    expect(liveJobs(log)).toEqual([])
    expect(log.dropped).toBe(0)
  })

  test('every reply streamed into its turn, by its turn id; the door call carries its receipt', () => {
    const replies = new Map<string, string>()
    for (const line of fixtureLines()) {
      const frame = /* SAFETY: test fixture narrows runtime value to asserted type */ line.in as { type?: string; turn_id?: string; delta?: string } | undefined
      if (frame?.type === 'assistant_delta' && frame.turn_id) replies.set(frame.turn_id, (replies.get(frame.turn_id) ?? '') + frame.delta)
    }
    for (const [turnId, reply] of replies) expect(log.turns.find((turn) => turn.turnId === turnId)?.reply).toBe(reply)
    const long = log.turns[23]
    expect(long.reply.length).toBeGreaterThan(600)
    expect(long.replyDone).toBe(true)
    const door = log.turns[16]
    expect(door.actions[0]).toMatchObject({ via: 'door', state: 'ok', ms: 180, note: 'All services answered.' })
  })

  test('no label shows a raw tool name, and every readout wears the gateway badge', () => {
    for (const turn of log.turns) {
      for (const action of turn.actions) expect(action.label).not.toMatch(/_|^(pi|brain)\b/)
      if (turn.readout) expect(readoutWord(turn.readout)).toMatch(/^gateway/)
      expect(turnText(turn)).not.toMatch(/\b(pi|brain)_[a-z]/)
    }
    for (const job of log.jobs) expect(job.label).not.toMatch(/_/)
  })

  test('an inferred job reads "inferred" while it runs, and settles from the wire', () => {
    const beforeSettle = replay.filter((step) => step.row < 13)
    const running = reduce(beforeSettle)
    const [job] = jobsOfTurn(running, running.turns[8].key)
    expect(job).toMatchObject({ kind: 'background', state: 'running', inferred: true })
    expect(jobStateWord(job)).toBe('running (inferred)')
    expect(liveJobs(running)).toHaveLength(1)
    const [settled] = jobsOfTurn(log, log.turns[8].key)
    expect(settled).toMatchObject({ state: 'done', inferred: false, detail: 'Three new releases since Monday.' })
    expect(jobStateWord(settled)).toBe('done')
  })

  test('the alarm row holds the line that stopped it; the ask-back holds its answer (neither is a turn)', () => {
    const [alarm] = jobsOfTurn(log, log.turns[20].key)
    expect(alarm.detail).toBe('stopped: you said “Stop.”')
    expect(log.turns.some((turn) => turn.user?.lines.includes('Stop.'))).toBe(false)
    expect(log.turns.some((turn) => turn.user?.lines.includes('Yes.'))).toBe(false)
    expect(log.turns[7].ask?.answeredBy).toBe('voice')
  })

  test('the 5 s panel expires; the session rotation draws one divider; the close marks the end', () => {
    const flash = log.turns[27].panels[0]
    expect(flash.expiresAtMs).toBe(flash.atMs + 5000)
    expect(panelLive(flash, flash.atMs + 4999)).toBe(true)
    expect(panelLive(flash, flash.atMs + 5000)).toBe(false)
    expect(panelLive(log.turns[0].panels[0], Number.MAX_SAFE_INTEGER)).toBe(false)
    expect(log.turns[28].divider).toEqual({ after: 'rotation', bound: true })
    expect(log.turns[29].generation).toBe(2)
    expect(log.turns[27].generation).toBe(1)
  })
})

// -- the ordering traps, one by one ----------------------------------------------------------------------------

let presenceSeq = 0
const presence = (
  turnId: string | null,
  reason: string,
  extra: { brain_tool?: string; brain_tool_outcome?: string; seq?: number } = {},
): VoiceClientEvent => JSON.parse(JSON.stringify({
  type: 'presence',
  presence: {
    bound: true, phase: 'thinking', radio_mode: 'off', idle_s: 0, anchor: null, last_activity_at_ms: 0, turn_id: turnId,
    source: 'operator', reason, seq: ++presenceSeq, ...extra,
  },
}))
const said = (text: string): VoiceClientEvent => ({ type: 'user_transcript', sessionId: 's1', text, final: true, confidence: 0.9 })
const frame = (renderId: string, extra: Partial<RenderFrame> = {}): VoiceClientEvent => ({
  type: 'render',
  render: { renderId, kind: 'bar.v1', data: { title: 'Load', series: [{ label: 'a', values: [1] }] }, status: 'complete', ttlMs: null, turnId: null, ...extra },
})
const steps = (...inputs: TurnLogInput[]) => inputs.map((input, index) => ({ atMs: index * 10, input }))

describe('the ordering traps', () => {
  test('a panel naming its turn after turn_completed still lands under that turn', () => {
    const late = reduce(steps(
      said('Show me the load.'), presence('t-1', 'brain_dispatched'),
      { type: 'turn_started', turnId: 't-1', character: 'operator' }, { type: 'assistant_delta', turnId: 't-1', delta: 'Here.' },
      { type: 'turn_completed', turnId: 't-1' }, presence(null, 'assistant_retired'),
      said('And now?'), presence('t-2', 'brain_dispatched'),
      frame('render-9', { turnId: 't-1' }),
    ))
    expect(late.turns.map((turn) => turn.panels.map((panel) => panel.renderId))).toEqual([['render-9'], []])
    expect(late.turns[0].panels[0].boundBy).toBe('turn_id')
  })

  test('tool calls before turn_started are attributed by presence.turn_id, and bind the open line', () => {
    const early = reduce(steps(
      said('How is the fleet?'), presence('t-1', 'brain_tool_started', { brain_tool: 'pi_fleet_status' }),
      presence('t-1', 'brain_tool_ended', { brain_tool_outcome: 'ok' }), { type: 'turn_started', turnId: 't-1', character: 'operator' },
    ))
    expect(early.turns).toHaveLength(1)
    expect(early.turns[0]).toMatchObject({ turnId: 't-1', speaker: 'operator', user: { lines: ['How is the fleet?'], committed: true } })
    expect(early.turns[0].actions.map((action) => `${action.label}:${action.state}`)).toEqual(['fleet status:ok'])
  })

  test('a panel with no turn open is parked, then adopted by the next turn', () => {
    const parked = reduce(steps(frame('render-1'), said('What was that?')))
    expect(parked.parkedPanels).toEqual([])
    expect(parked.turns[0].panels[0]).toMatchObject({ renderId: 'render-1', boundBy: 'adopted' })
  })

  test('render ids restart with a session: render-1 after a rotation is a new panel', () => {
    const rotated = reduce(steps(
      { type: 'session', interactionMode: null, sessionId: 's1' }, said('One.'), presence('t-1', 'brain_dispatched'), frame('render-1'),
      { type: 'session_lifecycle', lifecycle: { stage: 'rotating', session_id: 's1' } },
      { type: 'session_lifecycle', lifecycle: { stage: 'started', session_id: 's2', predecessor_session_id: 's1' } },
      said('Two.'), presence('t-2', 'brain_dispatched'), frame('render-1'),
    ))
    expect(rotated.turns.map((turn) => turn.kind)).toEqual(['turn', 'session', 'turn'])
    expect(rotated.turns[0].panels[0].updates).toBe(1)
    expect(rotated.turns[2].panels.map((panel) => panel.renderId)).toEqual(['render-1'])
  })

  test('a typed line shows at once and its echo replaces it in place', () => {
    const typed = reduce(steps({ type: 'typed_line', text: 'Hello there', utteranceId: 'vigil-1' }))
    expect(typed.turns[0].user).toMatchObject({ lines: ['Hello there'], typed: true, pending: true })
    const echoed = reduce(steps({ type: 'user_transcript', sessionId: 's1', text: 'Hello there.', final: true, utteranceId: 'vigil-1' }), typed)
    expect(echoed.turns).toHaveLength(1)
    expect(echoed.turns[0].user).toMatchObject({ lines: ['Hello there.'], pending: false })
  })

  test('a link failure is the status line\'s, not a turn\'s; a gateway error marks the turn in flight', () => {
    const errors = reduce(steps(
      said('Hi.'), presence('t-1', 'brain_dispatched'),
      { type: 'error', message: 'no gateway answered', reason: 'unreachable' },
      { type: 'error', message: 'brain_failed: the brain stopped', code: 'brain_failed' },
    ))
    expect(errors.turns[0].error).toEqual({ code: 'brain_failed', message: 'brain_failed: the brain stopped' })
  })

  test('an event the log does not show returns the same log (a skin redraws nothing for an audio chunk)', () => {
    const base = reduce(steps(said('Hi.'), presence('t-1', 'brain_dispatched'), { type: 'turn_started', turnId: 't-1', character: 'operator' }))
    const chunk: TurnLogInput = { type: 'audio_pcm', chunk: '', text: '', index: 0, playbackId: 'p', sample_rate: 24000, turnId: 't-1' }
    expect(reduceTurnLog(base, chunk, 99)).toBe(base)
    const moodEvent: TurnLogInput = JSON.parse(JSON.stringify({ type: 'mood', mood: { mood: 'wry' } }))
    expect(reduceTurnLog(base, moodEvent, 99)).toBe(base)
    // A stale snapshot must not advance even the internal replay cursor or cause a redraw.
    expect(reduceTurnLog(base, presence('t-1', 'assistant_audio_started', { seq: 0 }), 99)).toBe(base)
    expect(reduceTurnLog(base, { type: 'assistant_delta', turnId: 't-1', delta: '' }, 99)).toBe(base)
    const grown = reduceTurnLog(base, { type: 'assistant_delta', turnId: 't-1', delta: 'Hello.' }, 99)
    expect(grown).not.toBe(base)
    expect(grown.turns[0]).not.toBe(base.turns[0])
  })

  test('an observed session\'s lines bind at turn_started and are marked', () => {
    const observed = reduce(steps(
      { type: 'observe_started', sessionId: 'other' },
      { type: 'observed', sessionId: 'other', event: { type: 'user_transcript', sessionId: 'other', text: 'Their question.', final: true } },
      { type: 'observed', sessionId: 'other', event: { type: 'turn_started', turnId: 'o-1', character: 'operator' } },
      { type: 'observed', sessionId: 'other', event: { type: 'assistant_delta', turnId: 'o-1', delta: 'Their answer.' } },
    ))
    expect(observed.turns).toHaveLength(1)
    expect(observed.turns[0]).toMatchObject({ observed: true, turnId: 'o-1', reply: 'Their answer.', user: { lines: ['Their question.'] } })
  })
})

describe('toolLabel: a closed map of plain words', () => {
  test('an unknown name is "a tool" (or its family\'s word), never echoed', () => {
    expect(toolLabel('pi_brand_new_tool')).toBe('a tool')
    expect(toolLabel('brain_herdr_new_thing')).toBe('agent pane')
    expect(toolLabel('homeha_ha_new')).toBe('home assistant')
    expect(toolLabel('<script>')).toBe('a tool')
    expect(toolLabel(null)).toBe('a tool')
    expect(toolLabel('toString')).toBe('a tool')
  })
})

describe('replay at 20x: the newest 200 turns', () => {
  test('eight passes keep exactly TURN_LOG_MAX turns, drop the oldest, and stay cheap', () => {
    // each pass gets its own UUID-shaped ids (turns, sessions) and the fixture's clock at twenty times speed
    const passes = 8
    const span = replay[replay.length - 1].atMs + 1000
    const inputs: Array<Pick<Stamped, 'atMs' | 'input'>> = []
    for (let pass = 0; pass < passes; pass += 1) {
      for (const step of replay) {
        const input = /* SAFETY: test fixture JSON matches target schema */ JSON.parse(JSON.stringify(step.input).replaceAll('00000000-0000-4000-8000-', `0000000${pass}-0000-4000-8000-`)) as TurnLogInput
        inputs.push({ atMs: Math.round((pass * span + step.atMs) / 20), input })
      }
    }
    const started = performance.now()
    const long = reduce(inputs)
    const elapsedMs = performance.now() - started
    const entries = passes * 30 + (passes - 1) // a divider after each close
    expect(long.turns).toHaveLength(TURN_LOG_MAX)
    expect(long.dropped).toBe(entries - TURN_LOG_MAX)
    expect(long.turns[long.turns.length - 1].user?.lines).toEqual(['Goodnight.'])
    const kept = new Set(long.turns.map((turn) => turn.key))
    for (const job of long.jobs) expect(kept.has(job.turnKey ?? '')).toBe(true)
    expect(liveJobs(long)).toEqual([])
    expect(elapsedMs).toBeLessThan(3000)
  })
})
