import { describe, expect, test } from 'bun:test'

import type { VoiceClientEvent } from '../src/index'
import {
  basePaletteForMood,
  effectiveMood,
  initialPluginStates,
  readPlugins,
  reducePlugins,
  VOICE_PLUGINS,
} from '../src/presentation'

const session: VoiceClientEvent = { type: 'session', sessionId: 's1', continuityId: 'c1' }

describe('shared presentation layer', () => {
  test('one plugin table serves every skin', () => {
    expect(VOICE_PLUGINS.map((plugin) => [plugin.id, plugin.slot])).toEqual([
      ['herdr', 'attention'],
      ['receipts', 'receipts'],
    ])
  })

  test('a blocked pane and a settled job reach the readings', () => {
    let states = reducePlugins(initialPluginStates, session)
    states = reducePlugins(states, /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'herdr_agent_lifecycle', continuityId: 'c1', target: 'fox9', paneId: 'p4', status: 'blocked', observerGeneration: 1, observedAtMs: 10, fresh: true, terminal: false } as VoiceClientEvent)
    states = reducePlugins(states, /* SAFETY: test fixture narrows runtime value to asserted type */ { type: 'background_work_settled', eventId: 'e1', workId: 'sweep', continuityId: 'c1', state: 'completed', generation: 1, settledAtMs: 20, payloadRetained: false } as VoiceClientEvent)
    const readings = readPlugins(states)
    expect(readings.herdr.count).toBe(1)
    expect(readings.herdr.line).toBe('A pane is waiting')
    expect(readings.receipts.count).toBe(1)
    expect(readings.receipts.panel.caption).not.toContain('Glyph')
  })

  test('the operator pin wins over the gateway mood, and unknown moods stay stable', () => {
    expect(effectiveMood('menace', 'steady')).toBe('menace')
    expect(effectiveMood('', 'wry')).toBe('wry')
    expect(basePaletteForMood('')).toEqual(basePaletteForMood('steady'))
    expect(basePaletteForMood('odd')).toEqual(basePaletteForMood('odd'))
  })
})
