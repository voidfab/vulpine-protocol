// the conversation fixture replayed through the REAL Client Core, so the log's tests reduce the
// events a skin actually receives (camelCase `VoiceClientEvent`s, after the Core's own validation), not a second
// mapping of the wire. A fake socket (as tests/renderFrame.test.ts does) delivers the hello, the capabilities and then
// every `in` line; every `out` line is the window's own act, turned into the log's local event.
//
// The fixture is tests/fixtures/conversation.jsonl (moved in from the web frontend, so the wire's
// tests read nothing outside the wire): synthetic 30-turn plan (
// native-convo/fixture), copied with the eight lines the Core would refuse or that stood in for a real tool made
// valid (see that folder's note in docs/frontend-interfaces.md, "The conversation log").
import { readFileSync } from 'node:fs'
import path from 'node:path'
import { PROTOCOL_VERSION } from '@voidfab/vulpine-protocol'
import { VoiceGatewayClient, type VoiceClientEvent } from '../src/index'
import type { TurnLogInput } from '../src/presentation'

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

const FIXTURE_PATH = path.join(import.meta.dir, 'fixtures', 'conversation.jsonl')

export type FixtureLine = { t_ms: number; turn: number; in?: JsonRecord; out?: JsonRecord }

/** One input for the log, stamped with the fixture's time and plan row. */
export type Stamped = { atMs: number; row: number; input: TurnLogInput }

export function fixtureLines(file = FIXTURE_PATH): FixtureLine[] {
  return readFileSync(file, 'utf8').split('\n').filter((line) => line.trim()).map((line) => /* SAFETY: test fixture JSON matches target schema */ JSON.parse(line) as FixtureLine)
}

/** The window's own sends as the log's local events (the rest of its sends change nothing the log shows). */
function localInput(out: JsonRecord): TurnLogInput | null {
  if (out.type === 'text_utterance' && typeof out.text === 'string') {
    return { type: 'typed_line', text: out.text, utteranceId: typeof out.utterance_id === 'string' ? out.utterance_id : null }
  }
  if (out.type === 'interrupt') return { type: 'interrupt_sent' }
  if (out.type === 'invoke_tool' && typeof out.request_id === 'string' && typeof out.name === 'string') {
    return { type: 'door_call', requestId: out.request_id, tool: out.name }
  }
  return null
}

const flush = () => new Promise<void>((resolve) => setTimeout(resolve, 0))

class Socket {
  static readonly OPEN = 1
  static readonly CONNECTING = 0
  static last: Socket | null = null
  readyState = Socket.OPEN
  binaryType = ''
  sent: Array<JsonRecord> = []
  onopen?: () => void
  onmessage?: (event: MessageEvent) => void
  onclose?: () => void
  constructor(readonly url: string) { Socket.last = this }
  send(value: string) { this.sent.push(JSON.parse(value)) }
  close() { this.readyState = 3 }
  receive(value: unknown) { this.onmessage?.(/* SAFETY: test fixture narrows runtime value to asserted type */ { data: JSON.stringify(value) } as MessageEvent) }
}

/** Replay the fixture through a real VoiceGatewayClient; returns every Core event and local act, in order. */
export async function replayThroughCore(lines: FixtureLine[] = fixtureLines()): Promise<{ inputs: Stamped[]; core: VoiceClientEvent[]; sent: Array<JsonRecord> }> {
  const saved = Object.fromEntries(['window', 'document', 'WebSocket'].map((key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)]))
  Object.defineProperty(globalThis, 'window', { configurable: true, value: {
    addEventListener() {}, removeEventListener() {}, setTimeout: globalThis.setTimeout, clearTimeout: globalThis.clearTimeout,
  } })
  Object.defineProperty(globalThis, 'document', { configurable: true, value: { visibilityState: 'visible', addEventListener() {}, removeEventListener() {} } })
  Object.defineProperty(globalThis, 'WebSocket', { configurable: true, value: Socket })
  const inputs: Stamped[] = []
  const core: VoiceClientEvent[] = []
  let at = { atMs: 0, row: 1 }
  const client = new VoiceGatewayClient({
    clientId: 'turn-log', agent: 'operator', model: 'm', url: 'ws://127.0.0.1:8780',
    ownerStore: { load: () => null, save: () => {} }, livenessProbeIdleMs: 0, renderKinds: ['bar.v1', 'sparkline.v1', 'table.v1', 'line.v1', 'heatmap.v1'],
  })
  client.onEvent((event) => {
    core.push(event)
    inputs.push({ ...at, input: event })
  })
  try {
    client.connect()
    const socket = /* SAFETY: test fixture narrows runtime value to asserted type */ Socket.last as Socket
    socket.onopen?.()
    socket.receive({ type: 'hello', protocol_version: PROTOCOL_VERSION, binary_audio: true }); await flush()
    socket.receive({
      type: 'capabilities_accepted', input_sample_rate_hz: 24000, input_channels: 1, binary_audio: true,
      owner: { owner_id: 'd98b1621-112e-4f04-ab43-ec9d56344101', resume_token: '01'.repeat(32), lease_generation: 1 },
    }); await flush()
    inputs.length = 0
    core.length = 0
    for (const line of lines) {
      at = { atMs: line.t_ms, row: line.turn }
      if (line.in) {
        socket.receive(line.in)
        await flush()
        await flush()
      } else if (line.out) {
        const local = localInput(line.out)
        if (local) inputs.push({ ...at, input: local })
      }
    }
  } finally {
    client.dispose()
    for (const key of ['window', 'document', 'WebSocket']) {
      if (saved[key]) Object.defineProperty(globalThis, key, /* SAFETY: test harness narrows host global for isolated check */ saved[key] as PropertyDescriptor)
      else Reflect.deleteProperty(globalThis, key)
    }
  }
  return { inputs, core, sent: (/* SAFETY: test fixture narrows runtime value to asserted type */ Socket.last as Socket).sent }
}
