import type { VoiceClientEvent } from '../index'

export type BackgroundWorkReceipt = {
  eventId: string
  workId: string
  state: 'completed' | 'cancelled' | 'failed'
  generation: number
  settledAtMs: number
  payloadRetained: boolean
}

type BackgroundWorkWatermark = {
  eventId: string
  workId: string
  state: 'completed' | 'cancelled' | 'failed'
  generation: number
  settledAtMs: number
  payloadRetained: boolean
}

export type BackgroundWorkReceiptState = {
  continuityId: string
  entries: BackgroundWorkReceipt[]
  watermarks: BackgroundWorkWatermark[]
  /** Work that completed this continuity; unlike `entries`, never capped. */
  completedCount: number
}

const MAX_VISIBLE_RECEIPTS = 8
const MAX_RECEIPT_WATERMARKS = 64

export const initialBackgroundWorkReceipts: BackgroundWorkReceiptState = {
  continuityId: '',
  entries: [],
  watermarks: [],
  completedCount: 0,
}

function isNewer(
  event: Extract<VoiceClientEvent, { type: 'background_work_settled' }>,
  watermark: BackgroundWorkWatermark,
) {
  return event.generation > watermark.generation
    || (event.generation === watermark.generation && event.settledAtMs > watermark.settledAtMs)
}

function receiptOrder(left: BackgroundWorkReceipt, right: BackgroundWorkReceipt) {
  return right.settledAtMs - left.settledAtMs
    || right.generation - left.generation
    || left.workId.localeCompare(right.workId)
}

export function reduceBackgroundWorkReceipts(
  state: BackgroundWorkReceiptState,
  event: VoiceClientEvent,
): BackgroundWorkReceiptState {
  if (event.type === 'session') {
    const continuityId = event.continuityId ?? ''
    if (continuityId === state.continuityId) return state
    return { continuityId, entries: [], watermarks: [], completedCount: 0 }
  }
  if (event.type === 'disconnected') return initialBackgroundWorkReceipts
  if (event.type !== 'background_work_settled') return state
  if (!state.continuityId || event.continuityId !== state.continuityId) return state
  if (!Number.isSafeInteger(event.generation) || event.generation < 1 || !Number.isSafeInteger(event.settledAtMs) || event.settledAtMs < 0) {
    return state
  }

  const sameEvent = state.watermarks.find((watermark) => watermark.eventId === event.eventId)
  if (sameEvent) return state

  const workCollisions = state.watermarks.filter((watermark) => watermark.workId === event.workId)
  if (workCollisions.some((watermark) => !isNewer(event, watermark))) return state
  const newlyCompleted = event.state === 'completed'
    && !workCollisions.some((watermark) => watermark.state === 'completed')

  const entries = state.entries.filter((entry) => (
    entry.eventId !== event.eventId && entry.workId !== event.workId
  ))
  entries.push({
    eventId: event.eventId,
    workId: event.workId,
    state: event.state,
    generation: event.generation,
    settledAtMs: event.settledAtMs,
    payloadRetained: event.payloadRetained,
  })
  entries.sort(receiptOrder)

  const watermarks = state.watermarks.filter((watermark) => (
    watermark.eventId !== event.eventId && watermark.workId !== event.workId
  ))
  watermarks.push({
    eventId: event.eventId,
    workId: event.workId,
    state: event.state,
    generation: event.generation,
    settledAtMs: event.settledAtMs,
    payloadRetained: event.payloadRetained,
  })

  return {
    continuityId: state.continuityId,
    entries: entries.slice(0, MAX_VISIBLE_RECEIPTS),
    watermarks: watermarks.slice(-MAX_RECEIPT_WATERMARKS),
    completedCount: state.completedCount + (newlyCompleted ? 1 : 0),
  }
}
