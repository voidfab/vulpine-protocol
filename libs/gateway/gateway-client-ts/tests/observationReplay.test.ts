import { describe, expect, test } from 'bun:test'

import { observedCoreEvent } from '../src/index'
import { initialTurnLog, reduceTurnLog, TURN_LOG_MAX, TURN_LOG_REPLAY_MAX, type TurnLog, type TurnLogInput } from '../src/presentation'
import { fixtureLines, replayThroughCore, type Stamped } from './turnLogReplay'

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

// //: real Core socket admission/normalization, then the pure presentation reducer.
// Synthetic delivered frames only: no Gateway, network, media, tool execution or scratch-output writes.
const bound = fixtureLines().find((line) => line.in?.type === 'session_started')!
const owner = String(bound.in?.session_id)
const presence = (turn: string | null, reason: string, seq: number, extra: JsonRecord = {}) => ({
  type: 'presence', bound: true, phase: 'thinking', radio_mode: 'off', idle_s: 0, anchor: null,
  last_activity_at_ms: 1, turn_id: turn, source: 'operator', reason, seq, ...extra,
})
const start = (turn: string, seq: number, tool = 'brain_background_work_start') => presence(turn, 'brain_tool_started', seq, { brain_tool: tool })
const end = (turn: string, seq: number) => presence(turn, 'brain_tool_ended', seq, { brain_tool_outcome: 'ok' })
const watching = (session = 'other') => ({ type: 'observe_started', session_id: session })
const stopped = (session = 'other') => ({ type: 'observe_ended', session_id: session, reason: 'replaced' })
function observed(event: unknown, ...sessions: unknown[]) {
  return { type: 'observed', session_id: sessions.length ? sessions[0] : 'other', event }
}
const begin = (turn: string) => ({ type: 'turn_started', turn_id: turn, character: 'operator', persona: null })
const text = (turn: string, delta = 'Controlled text.') => ({ type: 'assistant_delta', turn_id: turn, delta })
const complete = (turn: string) => ({ type: 'turn_completed', turn_id: turn })
const settlement = (n = 0, extra: JsonRecord = {}) => ({
  type: 'background_work_settled', event_id: `fox9-bg-event-${n.toString(16).padStart(32, '0')}`,
  work_id: `fox9-work-${n.toString(16).padStart(32, '0')}`, continuity_id: 'fixture-continuity',
  state: 'completed', generation: 1, settled_at_ms: 10, result: 'One real result.', failure: null, payload_retained: true, ...extra,
})
const stripped = (n = 0) => settlement(n, { result: null, failure: null, payload_retained: false })

function frozen<T>(value: T): T {
  if (value && typeof value === 'object') {
    Object.values(value).forEach(frozen)
    Object.freeze(value)
  }
  return value
}

function reduce(inputs: Stamped[], from: TurnLog = initialTurnLog): TurnLog {
  return inputs.reduce((log, step) => {
    frozen(log)
    const bytes = JSON.stringify(log)
    const next = reduceTurnLog(log, step.input, step.atMs)
    expect(JSON.stringify(log)).toBe(bytes)
    return next
  }, from)
}

async function replay(frames: JsonRecord[]) {
  const result = await replayThroughCore([bound, ...frames.map((frame, i) => ({ t_ms: i + 1, turn: 1, in: frame }))])
  return { ...result, log: reduce(result.inputs) }
}

function ownerControls(sent: Array<JsonRecord>) {
  // The helper disables the liveness watchdog. Only the original admission sends may precede the tested frames;
  // everything after them is checked, not just a denylist of currently known owner controls.
  expect(sent.slice(0, 2).map((frame) => frame.type)).toEqual(['hello', 'start_session'])
  return sent.slice(2)
}

function rotated() {
  return [
    { type: 'session_lifecycle', stage: 'rotating', session_id: owner },
    { type: 'session_lifecycle', stage: 'started', session_id: 'owner-successor', predecessor_session_id: owner },
  ]
}

describe('F1: presence order and duplicate suppression', () => {
  test('the exact cached lag snapshot cannot invent a second invocation or inferred job', async () => {
    const snapshot = start('one', 10)
    const { log, core, sent } = await replay([
      watching(), observed(snapshot), { type: 'observe_lagged', session_id: 'other', skipped: 300 },
      // observe.rs lag_resync resends the complete cached presence, including its original seq/reason.
      observed(snapshot), observed(end('one', 11)), observed(settlement()),
    ])
    expect(core.filter((event) => event.type === 'observed')).toHaveLength(4)
    expect(log.turns[0]?.actions).toHaveLength(1)
    expect(log.turns[0]?.actions[0]?.state).toBe('ok')
    expect(log.jobs).toHaveLength(1)
    expect(log.jobs[0]).toMatchObject({ state: 'done', inferred: false, detail: 'One real result.' })
    expect(ownerControls(sent)).toEqual([])
  })

  test('stale snapshots cannot resurrect ended actions, evicted turns or a retired observed cursor', async () => {
    const { inputs } = await replay([
      watching(), observed(start('old', 10)), observed(end('old', 11)),
      observed(presence(null, 'assistant_retired', 12)), observed(start('old', 10)),
      observed(start('old', 11)), observed(start('new', 13)), observed(end('new', 14)),
    ])
    const stale = inputs.findIndex((step) => step.atMs === 5)
    const before = reduce(inputs.slice(0, stale))
    const after = reduce(inputs.slice(stale, stale + 2), before)
    expect(after).toBe(before)
    expect(after.observation.inFlightTurnId).toBeNull()
    expect(after.turns[0]?.actions.map((action) => action.state)).toEqual(['ok'])
    const final = reduce(inputs.slice(stale + 2), after)
    expect(final.turns.map((turn) => turn.actions.map((action) => action.state))).toEqual([['ok'], ['ok']])
    expect(final.jobs.map((job) => job.state)).toEqual(['running', 'running'])
  })

  test('distinct same-name starts remain distinct; aggregate end does not invent outcomes or settle live work', async () => {
    const { log, sent } = await replay([
      watching(), observed(start('parallel', 20)), observed(start('parallel', 21)), observed(end('parallel', 22)),
    ])
    expect(log.turns[0]?.actions.map((action) => action.state)).toEqual(['settled', 'settled'])
    expect(log.jobs.map((job) => [job.state, job.inferred])).toEqual([['running', true], ['running', true]])
    expect(ownerControls(sent)).toEqual([])
  })

  test('equal sequences are independent across owner/observer, rotation, replacement and re-follow', async () => {
    const { log, sent } = await replay([
      start('same', 100, 'pi_fleet_status'), watching(), observed(start('same', 100, 'pi_internet_search')),
      watching(), observed(start('same', 100, 'pi_internet_search')),
      stopped(), watching(), observed(start('same', 1, 'pi_show_render')),
      // Re-follow must not reset the owner's cursor.
      start('same', 100, 'pi_fleet_status'), end('same', 101),
      ...rotated(), start('same', 1, 'pi_fleet_status'),
      // Owner rotation must not reset the observed cursor.
      observed(start('same', 1, 'pi_show_render')), observed(end('same', 2)), end('same', 2),
      watching('replacement'), observed(start('same', 0, 'pi_internet_search'), 'replacement'),
      observed(start('same', 200)), observed(end('same', 1), 'replacement'),
    ])
    const turns = log.turns.filter((turn) => turn.kind === 'turn')
    expect(turns.map((turn) => turn.scope)).toEqual(['owner:1', 'observed:1', 'observed:2', 'owner:2', 'observed:3'])
    expect(turns.map((turn) => turn.actions.map((action) => action.state))).toEqual([['ok'], ['running'], ['ok'], ['ok'], ['ok']])
    expect(turns.map((turn) => turn.actions.length)).toEqual([1, 1, 1, 1, 1])
    expect(ownerControls(sent)).toEqual([])
  })

  test('legacy owner events without seq preserve delivered starts, but malformed observed presence is never admitted', async () => {
    const missing = { ...start('legacy', 1), seq: undefined }
    const malformed = [undefined, null, -1, 1.5, '1', Number.MAX_SAFE_INTEGER + 1]
    const { log, core, sent } = await replay([
      watching(), ...malformed.map((seq) => observed({ ...start('invalid', 1), seq })),
      observed(start('valid', 0, 'pi_fleet_status')),
    ])
    expect(core.filter((event) => event.type === 'observed')).toHaveLength(1)
    expect(log.turns.map((turn) => turn.turnId)).toEqual(['valid'])
    const legacy = /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'presence', presence: missing } as TurnLogInput
    const legacyLog = reduce([{ input: legacy, atMs: 1, row: 1 }, { input: legacy, atMs: 2, row: 1 }])
    expect(legacyLog.turns[0]?.actions).toHaveLength(2)
    expect(legacyLog.jobs).toHaveLength(2)
    expect(legacyLog.replay.owner.presenceSeq).toBeNull()
    const mirrored = /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'observed', sessionId: 'other', event: legacy } as TurnLogInput
    expect(reduceTurnLog(frozen(log), mirrored, 3)).toBe(log)
    expect(ownerControls(sent)).toEqual([])
  })
})

describe('F2: settlement duplicate memory outlives visible history', () => {
  test('a stripped retry after turn/job eviction cannot consume a newer inferred start', async () => {
    const frames: JsonRecord[] = [watching(), observed(start('old', 10)), observed(end('old', 11)), observed(settlement())]
    for (let i = 0; i < TURN_LOG_MAX; i += 1) frames.push(observed(begin(`readout-${i}`)), observed(complete(`readout-${i}`)))
    frames.push(observed(start('new', 12)), observed(stripped()), observed(start('old', 10)))
    const { log, sent } = await replay(frames)
    const next = log.turns.find((turn) => turn.turnId === 'new')!
    expect(log.jobs.find((job) => job.turnKey === next.key)).toMatchObject({ state: 'running', inferred: true })
    expect(log.dropped).toBe(2)
    expect(log.turns.some((turn) => turn.turnId === 'old')).toBe(false)
    expect(log.jobs).toHaveLength(1)
    expect(ownerControls(sent)).toEqual([])
  })

  test('a retained then stripped retry preserves the first result/time and the next open job', async () => {
    const { inputs, sent } = await replay([
      watching(), observed(start('one', 1)), observed(end('one', 2)), observed(settlement()),
      observed(start('two', 3)), observed(stripped()), observed(settlement()),
      observed(settlement(0, { result: 'A conflicting retry cannot rewrite the first retained result.' })),
    ])
    const retry = inputs.findIndex((step) => step.atMs === 6)
    const before = reduce(inputs.slice(0, retry))
    const after = reduce(inputs.slice(retry), before)
    expect(after.jobs[0]).toEqual(before.jobs[0])
    expect(after.jobs[0]).toMatchObject({ state: 'done', settledAtMs: 4, detail: 'One real result.' })
    expect(after.jobs[1]).toMatchObject({ state: 'running', inferred: true })
    expect(ownerControls(sent)).toEqual([])
  })

  test('equal event/work ids in another stream or generation do not poison its settlement', async () => {
    const { log, sent } = await replay([
      start('same', 1), watching(), observed(start('same', 1)), observed(settlement()), settlement(),
      stopped(), watching(), observed(start('same', 1)), observed(settlement()),
      watching('replacement'), observed(start('same', 1), 'replacement'), observed(settlement(), 'other'),
      observed(settlement(), 'replacement'),
    ])
    expect(log.jobs.map((job) => [job.scope, job.state])).toEqual([
      ['owner:1', 'done'], ['observed:1', 'done'], ['observed:2', 'done'], ['observed:3', 'done'],
    ])
    expect(log.jobs.map((job) => job.detail)).toEqual(Array(4).fill('One real result.'))
    expect(ownerControls(sent)).toEqual([
      { type: 'background_work_settled_ack', event_id: settlement().event_id },
    ])
  })

  test('a genuinely unseen settlement remains scoped FIFO inference, not invented per-call correlation', async () => {
    const { log } = await replay([
      start('owner', 1), watching(), observed(start('first', 1)), observed(start('second', 2)),
      observed(end('second', 3)), observed(settlement(1)),
    ])
    const first = log.turns.find((turn) => turn.turnId === 'first')!
    const second = log.turns.find((turn) => turn.turnId === 'second')!
    expect(log.jobs.map((job) => [job.scope, job.state, job.turnKey])).toEqual([
      ['owner:1', 'running', log.turns[0]!.key], ['observed:1', 'done', first.key], ['observed:1', 'running', second.key],
    ])
    expect(first.actions[0]?.state).toBe('running')
    expect(second.actions[0]?.state).toBe('ok')
  })

  for (const stream of ['owner', 'observed'] as const) {
    test(`${stream}: the retry window holds exactly 512 ids, independently of the 200 visible turns/jobs`, async () => {
      const deliver = (frame: JsonRecord) => stream === 'observed' ? observed(frame) : frame
      const frames: JsonRecord[] = stream === 'observed' ? [watching()] : []
      for (let i = 0; i <= TURN_LOG_REPLAY_MAX; i += 1) {
        frames.push(deliver(begin(`window-${i}`)), deliver(settlement(i)))
      }
      frames.push(deliver(start('next', 1)), deliver(stripped(TURN_LOG_REPLAY_MAX)))
      const { log, sent } = await replay(frames)
      expect(TURN_LOG_REPLAY_MAX).toBe(512)
      expect(log.replay[stream].settlements).toEqual(Array.from({ length: TURN_LOG_REPLAY_MAX }, (_, i) => settlement(i + 1).event_id))
      expect(log.replay[stream === 'owner' ? 'observed' : 'owner'].settlements).toEqual([])
      expect(Object.keys(log.replay).sort()).toEqual(['observed', 'owner'])
      expect(log.turns).toHaveLength(TURN_LOG_MAX)
      expect(log.jobs).toHaveLength(TURN_LOG_MAX)
      expect(log.jobs.some((job) => job.id === `bg:${settlement().work_id}`)).toBe(false)
      expect(log.jobs[log.jobs.length - 1]).toMatchObject({ state: 'running', inferred: true })
      const acks = Array.from({ length: TURN_LOG_REPLAY_MAX + 1 }, (_, i) => ({ type: 'background_work_settled_ack', event_id: settlement(i).event_id }))
      // The owner acknowledges both originals and its retry; mirrors acknowledge neither.
      expect(ownerControls(sent)).toEqual(stream === 'observed' ? [] : [...acks, acks[acks.length - 1]])
    }, 20_000)
  }

  test('owner rotation resets only its replay window; reducer delivery of equal ids then belongs to the new generation', async () => {
    const { inputs, core } = await replay([
      start('same', 100), settlement(), watching(), observed(start('same', 100)), observed(settlement()),
      ...rotated(), start('same', 1),
    ])
    const rotation = inputs.findIndex((step) => step.input.type === 'session_lifecycle')
    const before = reduce(inputs.slice(0, rotation))
    const after = reduce(inputs.slice(rotation), before)
    expect(before.replay.owner.settlements).toEqual([settlement().event_id])
    expect(after.replay.owner.settlements).toEqual([])
    expect(after.replay.owner.presenceSeq).toBe(1)
    expect(after.replay.observed).toBe(before.replay.observed)
    // Core's owner ack/delivery policy is continuity-owned and deliberately unchanged. Test the reducer's
    // independent generation boundary with the canonical settlement that the actual Core already emitted.
    const terminal = core.find((event) => event.type === 'background_work_settled')!
    const settled = reduce([{ input: terminal, atMs: 99, row: 1 }], after)
    expect(settled.jobs.map((job) => [job.scope, job.state])).toEqual([
      ['owner:1', 'done'], ['observed:1', 'done'], ['owner:2', 'done'],
    ])
    expect(settled.jobs[settled.jobs.length - 1]?.settledAtMs).toBe(99)
    expect(settled.replay.observed).toBe(before.replay.observed)
  })

  test('end, replacement and disconnect clear only the observed window, without keeping historical-session maps', async () => {
    const { log: before } = await replay([
      start('owner', 100), settlement(), watching(), observed(start('same', 100)), observed(settlement()),
    ])
    const ended = reduce([{ atMs: 10, row: 1, input: { type: 'observe_ended', sessionId: 'other', reason: 'replaced' } }], before)
    expect(ended.replay.observed).toMatchObject({ presenceSeq: null, settlements: [] })
    expect(ended.replay.owner).toBe(before.replay.owner)
    const refollow = reduce([
      { atMs: 11, row: 1, input: { type: 'observe_started', sessionId: 'other' } },
      { atMs: 12, row: 1, input: { type: 'observed', sessionId: 'other', event: observedCoreEvent(start('same', 1))! } },
      { atMs: 13, row: 1, input: { type: 'observed', sessionId: 'other', event: observedCoreEvent(settlement())! } },
    ], ended)
    expect(refollow.jobs[refollow.jobs.length - 1]).toMatchObject({ scope: 'observed:2', state: 'done', settledAtMs: 13 })
    expect(refollow.replay.observed.settlements).toEqual([settlement().event_id])
    const replaced = reduce([{ atMs: 14, row: 1, input: { type: 'observe_started', sessionId: 'replacement' } }], refollow)
    expect(replaced.replay.observed).toMatchObject({ scope: 'observed:3', presenceSeq: null, settlements: [] })
    expect(replaced.replay.owner).toBe(before.replay.owner)
    const disconnected = reduce([{ atMs: 15, row: 1, input: { type: 'disconnected' } }], refollow)
    expect(disconnected.replay.observed).toMatchObject({ presenceSeq: null, settlements: [] })
    expect(disconnected.replay.owner).toBe(before.replay.owner)
    expect(Object.keys(disconnected.replay).sort()).toEqual(['observed', 'owner'])
  })
})

describe('F3: an observed wrapper requires an active admitted string identity', () => {
  test('null and other malformed or inactive wrappers are dropped by the actual Core', async () => {
    const identities: unknown[] = [null, undefined, '', 'wrong', 0, {}, [], 'bad/session']
    const { log, core, sent } = await replay(identities.map((identity) => observed(text('injected', 'Unadmitted observed text.'), identity)))
    expect(core.filter((event) => event.type === 'observed')).toEqual([])
    expect(log.turns).toEqual([])
    expect(ownerControls(sent)).toEqual([])
  })

  test('the reducer independently rejects null-sentinel equality, invalid identities and inactive delivery', () => {
    const delta = observedCoreEvent(text('injected'))!
    const identities: unknown[] = [null, undefined, '', 'wrong', 0, {}, []]
    for (const sessionId of identities) {
      const event = /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'observed', sessionId, event: delta } as TurnLogInput
      expect(reduceTurnLog(frozen(initialTurnLog), event, 1)).toBe(initialTurnLog)
    }
    for (const sessionId of [null, undefined, '', 0, 'bad/session', 'x'.repeat(65)]) {
      const invalidStart = /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'observe_started', sessionId } as TurnLogInput
      const log = reduceTurnLog(frozen(initialTurnLog), invalidStart, 1)
      expect(log.observation.sessionId).toBeNull()
    }
    const active = reduceTurnLog(frozen(initialTurnLog), { type: 'observe_started', sessionId: 'other' }, 1)
    for (const sessionId of identities) {
      const event = /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'observed', sessionId, event: delta } as TurnLogInput
      expect(reduceTurnLog(frozen(active), event, 2)).toBe(active)
    }
    const ended = reduceTurnLog(frozen(active), { type: 'observe_ended', sessionId: 'other', reason: 'replaced' }, 3)
    expect(reduceTurnLog(frozen(ended), { type: 'observed', sessionId: 'other', event: delta }, 4)).toBe(ended)
  })

  test('admitted wrappers keep all nine forwarding types, without owner media/phase/control effects', async () => {
    const panel = { type: 'render', render_id: 'panel', kind: 'table.v1', status: 'complete', turn_id: 't', data: { columns: ['Scope'], rows: [['Observed only']] } }
    const frames = [
      { type: 'user_transcript', session_id: 'other', text: 'Observed words.', final: true },
      start('t', 1), begin('t'), text('t'), complete('t'), panel, settlement(),
      { type: 'brain_ui_request', method: 'confirm', title: 'Read only?', options: ['yes'], timeout_ms: 10 },
      { type: 'brain_ui_answered', method: 'confirm', outcome: 'confirmed', answered_by: 'voice' },
    ]
    const { log, core, sent } = await replay([
      { type: 'phase', phase: 'armed' }, watching(),
      observed(text('bad'), null), observed(text('bad'), undefined), observed(text('bad'), ''), observed(text('bad'), 'wrong'),
      ...frames.map((frame) => observed(frame)),
      observed({ type: 'audio_reset', reason: 'interrupted' }), observed({ type: 'phase', phase: 'speaking' }),
      stopped(), observed(text('late')), observed(text('late'), null),
    ])
    expect(core.filter((event) => event.type === 'observed').map((event) => event.event.type)).toEqual(frames.map((frame) => frame.type))
    expect(core.filter((event) => event.type === 'phase')).toEqual([{ type: 'phase', phase: 'armed' }])
    expect(core.filter((event) => ['audio_pcm', 'audio_chunk', 'audio_reset', 'brain_ui_request', 'render', 'background_work_settled'].includes(event.type))).toEqual([])
    expect(log.turns).toHaveLength(1)
    expect(log.turns[0]).toMatchObject({ observed: true, reply: 'Controlled text.', replyDone: true, ask: { outcome: 'confirmed' } })
    expect(log.turns[0]?.panels).toHaveLength(1)
    expect(log.jobs[0]?.state).toBe('done')
    expect(log.inFlightTurnId).toBeNull()
    expect(log.partial).toBeNull()
    expect(ownerControls(sent)).toEqual([])
  })
})
