import { describe, expect, test } from 'bun:test'

import { observedCoreEvent } from '../src/index'
import { initialTurnLog, jobsOfTurn, liveJobs, reduceTurnLog, turnText, type TurnLog } from '../src/presentation'
import { fixtureLines, replayThroughCore, type FixtureLine, type Stamped } from './turnLogReplay'

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// /: synthetic wire frames through the REAL Core socket queue and normalizers, then
// the actual conversation reducer. No live Gateway, tools, network, microphone or audio device is involved.
const bound = fixtureLines().find((line) => line.in?.type === 'session_started')!
const owner = String(bound.in?.session_id)
let presenceSeq = 0
const presence = (turn: string | null, reason: string, extra: JsonRecord = {}): JsonRecord => ({
  type: 'presence', bound: true, phase: 'thinking', radio_mode: 'off', idle_s: 0, anchor: null,
  last_activity_at_ms: 1, turn_id: turn, source: 'operator', reason, seq: ++presenceSeq, ...extra,
})
const started = (turn: string, tool: string) => presence(turn, 'brain_tool_started', { brain_tool: tool })
const ended = (turn: string, outcome?: 'ok' | 'error') => presence(turn, 'brain_tool_ended', outcome ? { brain_tool_outcome: outcome } : {})
const transcript = (session: string, text: string, extra: JsonRecord = {}) => ({ type: 'user_transcript', session_id: session, text, final: true, confidence: null, ...extra })
const text = (turn: string, delta = 'The controlled reply.') => ({ type: 'assistant_delta', turn_id: turn, delta })
const begin = (turn: string) => ({ type: 'turn_started', turn_id: turn, character: 'operator', persona: null })
const complete = (turn: string) => ({ type: 'turn_completed', turn_id: turn })
const panel = (id: string, turn: string | null = null, title = 'Controlled panel') => ({
  type: 'render', render_id: id, kind: 'table.v1', status: 'complete', turn_id: turn, ttl_ms: 5000,
  data: { title, columns: ['Scope'], rows: [['synthetic only']] },
})
const settlement = (extra: JsonRecord = {}) => ({
  type: 'background_work_settled', event_id: 'fox9-bg-event-0123456789abcdef0123456789abcdef',
  work_id: 'fox9-work-0123456789abcdef0123456789abcdef', continuity_id: 'fixture-continuity',
  state: 'completed', generation: 1, settled_at_ms: 10, result: 'Controlled result.', failure: null,
  payload_retained: true, ...extra,
})
const observing = (session: string) => ({ type: 'observe_started', session_id: session })
const observed = (session: string, event: unknown) => ({ type: 'observed', session_id: session, event })
const stopped = (session: string) => ({ type: 'observe_ended', session_id: session, reason: 'replaced' })
const reduce = (inputs: Stamped[], from: TurnLog = initialTurnLog) => inputs.reduce((log, step) => reduceTurnLog(log, step.input, step.atMs), from)
async function replay(frames: Array<JsonRecord>) {
  const lines: FixtureLine[] = [bound, ...frames.map((frame, i) => ({ t_ms: i + 1, turn: 1, in: frame }))]
  const result = await replayThroughCore(lines)
  return { ...result, log: reduce(result.inputs) }
}
function frozen<T>(value: T): T {
  if (value && typeof value === 'object') {
    Object.values(value).forEach(frozen)
    Object.freeze(value)
  }
  return value
}

const excluded: Array<JsonRecord> = [
  { type: 'audio_chunk', turn_id: 'same-turn', index: '0', byte_len: 4, sample_rate_hz: 24000, channels: 1 },
  { type: 'audio_reset', reason: 'interrupted' },
  { type: 'phase', phase: 'speaking' },
  { type: 'error', code: 'owner_refused', message: 'Owner-only control answer.' },
  { type: 'tool_receipt', request_id: 'door-1', tool: 'pi_fleet_status', ok: true, ms: 1 },
  { type: 'frontend_tool_call', name: 'pi_fleet_status', arguments: {} },
  { type: 'readiness', owner: 'invocation', state: 'ready', generation: 1 },
  { type: 'stt_error', reason: 'transport_closed', recoverable: false },
  { type: 'herdr_agent_lifecycle', continuity_id: 'c', target: 't', pane_id: 'p', status: 'working', observer_generation: 1, observed_at_ms: 1, fresh: true, terminal: false },
  { type: 'herdr_semantic_wait_settled', wait_id: 'w', continuity_id: 'c', target: 't', pane_id: 'p', observer_generation: 1, outcome: 'matched', agent_status: 'done' },
  { type: 'session_lifecycle', stage: 'closed', session_id: owner },
  { type: 'observed', session_id: 'nested', event: text('same-turn', 'Never recursively forwarded.') },
]

describe(': aggregate brain-tool completion', () => {
  for (const outcome of ['ok', 'error'] as const) {
    test(`overlapping starts + one aggregate ${outcome} end settle EVERY action without inventing individual outcomes`, async () => {
      const { log, core } = await replay([
        transcript(owner, 'Run both controlled calls.'), started('parallel', 'pi_fleet_status'), started('parallel', 'pi_internet_search'),
        ended('parallel', outcome), begin('parallel'), text('parallel'), complete('parallel'),
      ])
      expect(core.filter((event) => event.type === 'presence')).toHaveLength(3)
      expect(log.turns).toHaveLength(1)
      const turn = log.turns[0]!
      expect(turn).toMatchObject({ turnId: 'parallel', replyDone: true, user: { lines: ['Run both controlled calls.'], committed: true } })
      expect(turn.actions.map((action) => action.label)).toEqual(['fleet status', 'web search'])
      expect(turn.actions.map((action) => action.state)).toEqual(['settled', 'settled'])
      expect(turnText(turn)).toContain('outcome unknown')
    })
  }

  test('sequential singleton outcomes and tool-door receipts retain exact success/error and timing', async () => {
    const { log } = await replay([
      transcript(owner, 'Sequential calls.'), started('sequential', 'pi_fleet_status'), ended('sequential', 'ok'),
      started('sequential', 'pi_internet_search'), ended('sequential', 'error'), begin('sequential'), text('sequential'), complete('sequential'),
      { type: 'tool_receipt', request_id: 'door-ok', tool: 'pi_fleet_status', ok: true, ms: 12, message: 'Answered.' },
      { type: 'tool_receipt', request_id: 'door-error', tool: 'pi_internet_search', ok: false, ms: 7, code: 'refused' },
    ])
    expect(log.turns[0]!.actions.map((action) => action.state)).toEqual(['ok', 'error'])
    expect(log.turns.slice(1).map((turn) => turn.actions[0])).toMatchObject([
      { via: 'door', state: 'ok', ms: 12, note: 'Answered.' }, { via: 'door', state: 'error', ms: 7, note: 'refused' },
    ])
  })

  test('an older end without an outcome is terminal unknown, not an invented success', async () => {
    const { log } = await replay([started('legacy', 'pi_fleet_status'), ended('legacy'), complete('legacy')])
    expect(log.turns[0]!.actions.map((action) => action.state)).toEqual(['settled'])
  })

  test('a later singleton keeps its own result; text completion alone does not claim a running call ended', async () => {
    const { inputs } = await replay([
      started('rounds', 'pi_fleet_status'), started('rounds', 'pi_internet_search'), ended('rounds', 'error'),
      started('rounds', 'pi_show_render'), begin('rounds'), text('rounds'), complete('rounds'), ended('rounds', 'ok'),
    ])
    const end = inputs.map((step) => step.input.type).lastIndexOf('presence')
    const before = reduce(inputs.slice(0, end))
    expect(before.turns[0]!.replyDone).toBe(true)
    expect(before.turns[0]!.actions.map((action) => action.state)).toEqual(['settled', 'settled', 'running'])
    const after = reduce(inputs.slice(end), frozen(before))
    expect(after.turns[0]!.actions.map((action) => action.state)).toEqual(['settled', 'settled', 'ok'])
    expect(before.turns[0]!.actions[2]!.state).toBe('running')
  })

  test('a late aggregate end after interruption settles only its old turn, never steals the successor pointer', async () => {
    const { log } = await replay([
      transcript(owner, 'Old.'), started('old', 'pi_fleet_status'), started('old', 'pi_internet_search'),
      presence('old', 'interrupted'), transcript(owner, 'Successor.'), started('new', 'pi_show_render'),
      ended('old', 'error'), panel('successor-panel'),
    ])
    expect(log.turns).toHaveLength(2)
    expect(log.turns[0]!.interrupted).toBe(true)
    expect(log.turns[0]!.actions.map((action) => action.state)).toEqual(['settled', 'settled'])
    expect(log.turns[1]!.actions.map((action) => action.state)).toEqual(['running'])
    expect(log.inFlightTurnId).toBe('new')
    expect(log.turns.map((turn) => turn.panels.map((p) => p.renderId))).toEqual([[], ['successor-panel']])
  })

  test('aggregate admission-tool completion does not settle its separate background job', async () => {
    const { inputs } = await replay([
      started('background', 'brain_background_work_start'), started('background', 'pi_fleet_status'), ended('background', 'ok'),
      begin('background'), text('background'), complete('background'), settlement(),
    ])
    const end = inputs.findIndex((step) => step.input.type === 'background_work_settled')
    const before = reduce(inputs.slice(0, end))
    expect(before.turns[0]!.actions.map((action) => action.state)).toEqual(['settled', 'settled'])
    expect(liveJobs(before)).toHaveLength(1)
    expect(before.jobs[0]).toMatchObject({ state: 'running', inferred: true, turnKey: before.turns[0]!.key })
    const after = reduce(inputs.slice(end), frozen(before))
    expect(liveJobs(after)).toEqual([])
    expect(after.jobs[0]).toMatchObject({ state: 'done', inferred: false, turnKey: before.turns[0]!.key, detail: 'Controlled result.' })
    expect(before.jobs[0]!.state).toBe('running')
  })
})

describe(': exactly the gateway read-only forwarding set', () => {
  test('the exported projection normalizes all nine forwarded types, preserving text and excluding owner authority', () => {
    const frames = [
      transcript('other', 'Positive text control.'), begin('t'), text('t'), complete('t'),
      { type: 'brain_ui_request', method: 'confirm', title: 'Continue?', options: ['yes', 'no'], timeout_ms: 10 },
      { type: 'brain_ui_answered', method: 'confirm', outcome: 'confirmed', answered_by: 'voice' },
      started('t', 'pi_fleet_status'), panel('panel', 't'), settlement(),
    ]
    expect(frames.map((frame) => observedCoreEvent(frame)?.type ?? null)).toEqual(frames.map((frame) => frame.type))
    for (const frame of excluded) expect(observedCoreEvent(frame)).toBeNull()
  })

  test('real observed wrappers bind pre-text tools, normalized panels/jobs and asks to the observed turn, not the owner', async () => {
    const { log, core, sent } = await replay([
      transcript(owner, 'Owner question.'), presence('same-turn', 'brain_dispatched'), panel('same-panel', 'same-turn', 'Owner panel'),
      started('same-turn', 'brain_background_work_start'), ended('same-turn', 'ok'),
      observing('other'), observed('other', transcript('other', 'Observed question.')),
      observed('other', started('same-turn', 'brain_background_work_start')),
      observed('other', started('same-turn', 'pi_show_render')), observed('other', ended('same-turn', 'error')),
      observed('other', panel('same-panel', 'same-turn', 'Observed panel')),
      observed('other', { type: 'brain_ui_request', method: 'confirm', title: 'Observe only?', options: ['yes', 'no'], timeout_ms: 10 }),
      observed('other', transcript('other', 'Yes.')), observed('other', { type: 'brain_ui_answered', method: 'confirm', outcome: 'confirmed', answered_by: 'voice' }),
      observed('other', begin('same-turn')), observed('other', text('same-turn', 'Observed answer.')), observed('other', complete('same-turn')),
      observed('other', settlement({ result: 'Observed result.' })),
      ...excluded.map((event) => observed('other', event)),
      settlement({ result: 'Owner result.' }),
    ])
    expect(log.turns).toHaveLength(2)
    const own = log.turns.find((turn) => !turn.observed)!
    const other = log.turns.find((turn) => turn.observed)!
    expect(own).toMatchObject({ turnId: 'same-turn', reply: '', replyDone: false, user: { lines: ['Owner question.'] }, ask: null })
    expect(own.actions.map((a) => a.state)).toEqual(['ok'])
    expect(own.panels[0]!.frame.data).toMatchObject({ title: 'Owner panel' })
    expect(other).toMatchObject({ turnId: 'same-turn', reply: 'Observed answer.', replyDone: true, user: { lines: ['Observed question.'] }, ask: { title: 'Observe only?', answer: 'Yes.', outcome: 'confirmed', answeredBy: 'voice' } })
    expect(other.actions.map((a) => a.state)).toEqual(['settled', 'settled'])
    expect(other.panels[0]).toMatchObject({ renderId: 'same-panel', boundBy: 'turn_id', frame: { turnId: 'same-turn', ttlMs: 5000 } })
    expect(other.panels[0]!.expiresAtMs).toBe(other.panels[0]!.atMs + 5000)
    expect(jobsOfTurn(log, own.key)).toMatchObject([{ detail: 'Owner result.', state: 'done' }])
    expect(jobsOfTurn(log, other.key)).toMatchObject([{ detail: 'Observed result.', state: 'done' }])
    expect(core.filter((event) => event.type === 'presence')).toHaveLength(3)
    expect(core.filter((event) => event.type === 'render')).toHaveLength(1)
    expect(core.filter((event) => event.type === 'background_work_settled')).toHaveLength(1)
    expect(core.some((event) => ['audio_pcm', 'audio_chunk', 'audio_reset', 'error', 'phase', 'tool_receipt', 'brain_ui_request'].includes(event.type))).toBe(false)
    // Only the owner's settlement is acknowledged. Mirrored renders, settlements and asks have no control path.
    expect(sent.filter((frame) => ['background_work_settled_ack', 'render_receipt', 'frontend_tool_result', 'text_utterance', 'observed_answer'].includes(String(frame.type)))).toEqual([
      { type: 'background_work_settled_ack', event_id: settlement().event_id },
    ])
  })

  test('unnamed observed panels and unowned jobs park for their own stream, and duplicate settlement cannot steal the next job', async () => {
    const { log } = await replay([
      observing('other'), observed('other', panel('parked')),
      observed('other', settlement()), transcript(owner, 'Owner must not adopt.'), presence('own', 'brain_dispatched'),
      observed('other', transcript('other', 'Adopt here.')), observed('other', started('other-turn', 'brain_background_work_start')),
      observed('other', ended('other-turn', 'ok')), observed('other', started('other-turn', 'brain_background_work_start')),
      observed('other', ended('other-turn', 'ok')), observed('other', settlement({ event_id: 'fox9-bg-event-1123456789abcdef0123456789abcdef', work_id: 'fox9-work-1123456789abcdef0123456789abcdef' })),
      observed('other', settlement({ event_id: 'fox9-bg-event-1123456789abcdef0123456789abcdef', work_id: 'fox9-work-1123456789abcdef0123456789abcdef' })),
      observed('other', panel('parked', null, 'Refreshed in place')),
    ])
    const own = log.turns.find((turn) => !turn.observed)!
    const other = log.turns.find((turn) => turn.observed)!
    expect(own.panels).toEqual([])
    expect(jobsOfTurn(log, own.key)).toEqual([])
    expect(other.panels).toHaveLength(1)
    expect(other.panels[0]).toMatchObject({ renderId: 'parked', updates: 2, boundBy: 'adopted' })
    expect(jobsOfTurn(log, other.key).map((job) => job.state)).toEqual(['done', 'done', 'running'])
  })

  test('switch, end and re-follow fence reused turn/panel/work ids and reject stale or mismatched wrappers', async () => {
    const { log, core } = await replay([
      observing('first'), observed('first', transcript('first', 'First question.')), observed('first', started('reused', 'pi_fleet_status')),
      observed('first', panel('reused', 'reused', 'First panel')), observed('first', settlement({ result: 'First job.' })),
      stopped('first'), observing('second'), observed('second', transcript('second', 'Second question.')),
      observed('second', started('reused', 'pi_internet_search')), observed('second', panel('reused', 'reused', 'Second panel')),
      observed('second', settlement({ result: 'Second job.' })),
      observed('first', ended('reused', 'ok')), observed('second', transcript('first', 'Mismatched inner session.')),
      stopped('first'), observed('second', text('reused', 'Second stays live.')), stopped('second'),
      observed('second', ended('reused', 'error')), observing('first'), observed('first', transcript('first', 'Re-follow question.')),
      observed('first', started('reused', 'pi_show_render')), observed('first', panel('reused', 'reused', 'Re-follow panel')),
      observed('first', settlement({ result: 'Re-follow job.' })),
    ])
    expect(log.turns).toHaveLength(3)
    expect(log.turns.map((turn) => turn.user?.lines)).toEqual([['First question.'], ['Second question.'], ['Re-follow question.']])
    expect(log.turns.map((turn) => turn.actions.map((a) => a.state))).toEqual([['running'], ['running'], ['running']])
    expect(log.turns.map((turn) => turn.panels[0]!.updates)).toEqual([1, 1, 1])
    expect(log.turns.map((turn) => jobsOfTurn(log, turn.key)[0]?.detail)).toEqual(['First job.', 'Second job.', 'Re-follow job.'])
    expect(log.turns[1]!.reply).toBe('Second stays live.')
    expect(core.filter((event) => event.type === 'observed' && event.event.type === 'presence')).toHaveLength(3)
  })

  test('owner session rotation cannot reuse predecessor turns/panels or adopt its inferred jobs', async () => {
    const { log } = await replay([
      transcript(owner, 'Old owner session.'), started('reused', 'brain_background_work_start'), panel('reused', 'reused', 'Old owner panel'),
      { type: 'session_lifecycle', stage: 'rotating', session_id: owner },
      { type: 'session_lifecycle', stage: 'started', session_id: 'owner-successor', predecessor_session_id: owner },
      transcript('owner-successor', 'New owner session.'), started('reused', 'pi_fleet_status'), panel('reused', 'reused', 'New owner panel'), settlement(),
    ])
    const turns = log.turns.filter((turn) => turn.kind === 'turn')
    expect(turns).toHaveLength(2)
    expect(turns.map((turn) => turn.actions.map((a) => a.label))).toEqual([['background work'], ['fleet status']])
    expect(turns.map((turn) => turn.panels[0]!.updates)).toEqual([1, 1])
    expect(jobsOfTurn(log, turns[0]!.key).map((job) => job.state)).toEqual(['running'])
    expect(jobsOfTurn(log, turns[1]!.key).map((job) => job.state)).toEqual(['done'])
  })

  test('malformed enrichments are dropped through validators, with a later positive text control and no observer receipts', async () => {
    const malformed: unknown[] = [
      null, [], {}, { type: 'presence' }, presence('t', 'brain_tool_started', { seq: -1 }),
      presence('t', 'brain_tool_started', { brain_tool: {} }), presence('t', 'brain_tool_ended', { brain_tool_outcome: 'invented' }),
      { ...panel('bad'), data: [] }, { ...panel('bad'), status: 'invented' }, { ...panel('bad'), render_id: '../bad' },
      { ...panel('bad'), kind: 'table' }, settlement({ event_id: 'bad' }), settlement({ continuity_id: null }),
      settlement({ generation: 0 }), settlement({ settled_at_ms: -1 }), settlement({ state: 'invented' }),
      settlement({ payload_retained: false }), settlement({ result: 'é'.repeat(2049) }), settlement({ failure: 'not null' }),
      { type: 'assistant_delta', turn_id: 't', delta: {} }, { type: 'user_transcript', session_id: 'other', final: true, text: null },
    ]
    const { core, sent, log } = await replay([
      observing('other'), ...malformed.map((event) => observed('other', event)),
      observed('other', text('valid', 'Positive text survived malformed frames.')),
    ])
    expect(core.filter((event) => event.type === 'observed')).toEqual([
      { type: 'observed', sessionId: 'other', event: { type: 'assistant_delta', turnId: 'valid', delta: 'Positive text survived malformed frames.' } },
    ])
    expect(log.turns).toHaveLength(1)
    expect(log.turns[0]!.reply).toBe('Positive text survived malformed frames.')
    expect(sent.some((frame) => ['render_receipt', 'background_work_settled_ack'].includes(String(frame.type)))).toBe(false)
  })

  test('a stripped observed retry preserves the retained result and first settlement time without acknowledging it', async () => {
    const { log, sent } = await replay([
      observing('other'), observed('other', transcript('other', 'Start here.')),
      observed('other', started('other-turn', 'brain_background_work_start')), observed('other', ended('other-turn', 'ok')),
      observed('other', settlement()), observed('other', settlement({ result: null, failure: null, payload_retained: false })),
    ])
    expect(log.jobs).toHaveLength(1)
    expect(log.jobs[0]).toMatchObject({ detail: 'Controlled result.', state: 'done', settledAtMs: 5 })
    expect(sent.some((frame) => frame.type === 'background_work_settled_ack')).toBe(false)
  })

  test('interleaved same-id owner replies and observed readouts keep independent phases, cursors and late panels', async () => {
    const { core, log, sent } = await replay([
      { type: 'phase', phase: 'armed' }, transcript(owner, 'Owner words.'), begin('same'),
      observing('other'), observed('other', transcript('other', 'Other words.')),
      observed('other', presence('same', 'brain_dispatched', { source: 'background_relay', phase: 'speaking' })),
      observed('other', begin('same')), observed('other', text('same', 'Observed reply.')), observed('other', complete('same')),
      text('same', 'Owner reply.'), complete('same'), observed('other', presence(null, 'assistant_retired', { phase: 'listening' })),
      observed('other', transcript('other', 'Next observed question.')), observed('other', begin('next')),
      observed('other', panel('late', 'same', 'Late observed panel')), panel('owner-current'),
    ])
    expect(core.filter((event) => event.type === 'phase')).toEqual([{ type: 'phase', phase: 'armed' }])
    expect(log.turns.map((turn) => [turn.observed, turn.reply, turn.readout, turn.panels.map((p) => p.renderId)])).toEqual([
      [false, 'Owner reply.', null, ['owner-current']], [true, 'Observed reply.', 'background_relay', ['late']], [true, '', null, []],
    ])
    expect(log.inFlightTurnId).toBe('same')
    expect(log.observation.inFlightTurnId).toBe('next')
    expect(sent.some((frame) => ['render_receipt', 'background_work_settled_ack'].includes(String(frame.type)))).toBe(false)
  })

  test('observed enrichment reduction is immutable and cannot change owner pointers, phase or partial text', async () => {
    const { inputs } = await replay([
      transcript(owner, 'Owner still speaking.', { final: false }), presence('owner-turn', 'brain_dispatched'), observing('other'),
      observed('other', transcript('other', 'Other.')), observed('other', started('other-turn', 'pi_fleet_status')),
      observed('other', panel('other-panel', null)), observed('other', settlement()),
      observed('other', presence(null, 'assistant_retired', { phase: 'listening' })),
    ])
    const first = inputs.findIndex((step) => step.input.type === 'observed')
    let log = frozen(reduce(inputs.slice(0, first)))
    const original = JSON.stringify(log)
    for (const step of inputs.slice(first)) {
      const before = log
      const bytes = JSON.stringify(before)
      log = frozen(reduceTurnLog(before, step.input, step.atMs))
      expect(JSON.stringify(before)).toBe(bytes)
    }
    expect(JSON.stringify(reduce(inputs.slice(0, first)))).toBe(original)
    expect(log.inFlightTurnId).toBe('owner-turn')
    expect(log.partial).toBe('Owner still speaking.')
    expect(log.turns.find((turn) => !turn.observed)?.actions).toEqual([])
    expect(log.turns.find((turn) => turn.observed)?.panels[0]?.boundBy).toBe('in_flight')
  })
})
