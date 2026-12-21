import type { VoiceClientEvent } from '../index'
import { isPlainObject, ownProp } from '#textBoundary'

export type HerdrAttentionEntry = {
  continuityId: string
  target: string
  paneId: string
  status: 'blocked' | 'done'
  observerGeneration: number
  observedAtMs: number
}

export type HerdrAttentionState = {
  continuityId: string
  observerGeneration: number | null
  watermarks: HerdrAttentionWatermark[]
  entries: HerdrAttentionEntry[]
}

type HerdrAttentionWatermark = {
  target: string
  paneId: string
  observerGeneration: number
  observedAtMs: number
}

type ParsedLifecycle = {
  continuityId: string
  target: string
  paneId: string
  status: unknown
  observerGeneration: number
  observedAtMs: number
  fresh: boolean
}

const MAX_HERDR_ATTENTION = 8
const MAX_HERDR_WATERMARKS = 32

export const initialHerdrAttention: HerdrAttentionState = {
  continuityId: '',
  observerGeneration: null,
  watermarks: [],
  entries: [],
}

function isNonNegSafeInt(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0
}

function compareByTimeAndId(
  left: { observedAtMs: number; target: string; paneId: string },
  right: { observedAtMs: number; target: string; paneId: string },
): number {
  return right.observedAtMs - left.observedAtMs
    || left.target.localeCompare(right.target)
    || left.paneId.localeCompare(right.paneId)
}

function attentionPriority(status: HerdrAttentionEntry['status']): number {
  return status === 'blocked' ? 0 : 1
}

function compareAttention(left: HerdrAttentionEntry, right: HerdrAttentionEntry): number {
  return attentionPriority(left.status) - attentionPriority(right.status)
    || compareByTimeAndId(left, right)
}

function reduceSessionEvent(state: HerdrAttentionState, event: object): HerdrAttentionState {
  const raw = ownProp(event, 'continuityId')
  const continuityId = typeof raw === 'string' ? raw : ''
  if (continuityId === state.continuityId) return state
  return { continuityId, observerGeneration: null, watermarks: [], entries: [] }
}

function matchesContinuity(state: HerdrAttentionState, continuityId: unknown): continuityId is string {
  return state.continuityId.length > 0 && continuityId === state.continuityId
}

function parseLifecycleIds(
  state: HerdrAttentionState,
  event: object,
): { continuityId: string; target: string; paneId: string } | null {
  const continuityId = ownProp(event, 'continuityId')
  const target = ownProp(event, 'target')
  const paneId = ownProp(event, 'paneId')
  if (!matchesContinuity(state, continuityId) || !isNonEmptyString(target) || !isNonEmptyString(paneId)) {
    return null
  }
  return { continuityId, target, paneId }
}

function parseLifecycleNumbers(event: object): { observerGeneration: number; observedAtMs: number } | null {
  const observerGeneration = ownProp(event, 'observerGeneration')
  const observedAtMs = ownProp(event, 'observedAtMs')
  if (!isNonNegSafeInt(observerGeneration) || !isNonNegSafeInt(observedAtMs)) return null
  return { observerGeneration, observedAtMs }
}

function isGenerationEligible(state: HerdrAttentionState, generation: number): boolean {
  return state.observerGeneration === null || generation >= state.observerGeneration
}

function parseLifecycleEvent(state: HerdrAttentionState, event: object): ParsedLifecycle | null {
  const ids = parseLifecycleIds(state, event)
  const nums = parseLifecycleNumbers(event)
  if (ids === null || nums === null || !isGenerationEligible(state, nums.observerGeneration)) return null
  return {
    ...ids,
    ...nums,
    status: ownProp(event, 'status'),
    fresh: ownProp(event, 'fresh') === true,
  }
}

function watermarkCollides(watermark: HerdrAttentionWatermark, parsed: ParsedLifecycle): boolean {
  return watermark.target === parsed.target || watermark.paneId === parsed.paneId
}

function isWatermarkNewerOrSame(watermark: HerdrAttentionWatermark, parsed: ParsedLifecycle): boolean {
  if (parsed.observerGeneration < watermark.observerGeneration) return true
  return parsed.observerGeneration === watermark.observerGeneration && parsed.observedAtMs <= watermark.observedAtMs
}

function isStaleAgainstWatermarks(watermarks: readonly HerdrAttentionWatermark[], parsed: ParsedLifecycle): boolean {
  return watermarks.some((watermark) => watermarkCollides(watermark, parsed) && isWatermarkNewerOrSame(watermark, parsed))
}

function nextWatermarks(current: readonly HerdrAttentionWatermark[], parsed: ParsedLifecycle): HerdrAttentionWatermark[] {
  const retained = current.filter((watermark) => !watermarkCollides(watermark, parsed))
  retained.push({
    target: parsed.target,
    paneId: parsed.paneId,
    observerGeneration: parsed.observerGeneration,
    observedAtMs: parsed.observedAtMs,
  })
  retained.sort(compareByTimeAndId)
  return retained.slice(0, MAX_HERDR_WATERMARKS)
}

function toAttentionStatus(status: unknown): HerdrAttentionEntry['status'] | null {
  return status === 'blocked' || status === 'done' ? status : null
}

function nextEntries(current: readonly HerdrAttentionEntry[], parsed: ParsedLifecycle): HerdrAttentionEntry[] {
  const retained = current.filter((entry) => entry.target !== parsed.target && entry.paneId !== parsed.paneId)
  const status = parsed.fresh ? toAttentionStatus(parsed.status) : null
  if (status !== null) {
    retained.push({
      continuityId: parsed.continuityId,
      target: parsed.target,
      paneId: parsed.paneId,
      status,
      observerGeneration: parsed.observerGeneration,
      observedAtMs: parsed.observedAtMs,
    })
  }
  retained.sort(compareAttention)
  return retained.slice(0, MAX_HERDR_ATTENTION)
}

function selectGenerationSlice(
  state: HerdrAttentionState,
  observerGeneration: number,
): { entries: readonly HerdrAttentionEntry[]; watermarks: readonly HerdrAttentionWatermark[] } {
  const advanced = state.observerGeneration === null || observerGeneration > state.observerGeneration
  return advanced ? { entries: [], watermarks: [] } : { entries: state.entries, watermarks: state.watermarks }
}

function reduceLifecycleEvent(state: HerdrAttentionState, event: object): HerdrAttentionState {
  const parsed = parseLifecycleEvent(state, event)
  if (parsed === null) return state
  const base = selectGenerationSlice(state, parsed.observerGeneration)
  if (isStaleAgainstWatermarks(base.watermarks, parsed)) return state
  return {
    continuityId: state.continuityId,
    observerGeneration: parsed.observerGeneration,
    watermarks: nextWatermarks(base.watermarks, parsed),
    entries: nextEntries(base.entries, parsed),
  }
}

function dispatchHerdrEvent(state: HerdrAttentionState, event: object, type: unknown): HerdrAttentionState {
  if (type === 'session') return reduceSessionEvent(state, event)
  if (type === 'disconnected') return initialHerdrAttention
  return type === 'herdr_agent_lifecycle' ? reduceLifecycleEvent(state, event) : state
}

export function reduceHerdrAttention(
  state: HerdrAttentionState,
  event: VoiceClientEvent,
): HerdrAttentionState {
  return isPlainObject(event) ? dispatchHerdrEvent(state, event, ownProp(event, 'type')) : state
}
