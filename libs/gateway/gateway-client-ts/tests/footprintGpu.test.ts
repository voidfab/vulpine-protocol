// the footprint report carries the gpu orb's probe
// result, so the Admin's footprint card says whether WebGPU runs in the Glyph's panel.
// Closed words: `webgpu` or `fallback` with its reason in snake case; an unknown word
// drops the gpu fields, never the report.
import { describe, expect, test } from 'bun:test'

import {
  FOOTPRINT_GPU_REASONS,
  footprintReportControl,
  type FootprintRead,
} from '../src/presentation/footprintReport'

type JsonValue = string | number | boolean | null | undefined | readonly JsonValue[] | { [key: string]: JsonValue };
type JsonRecord = Record<string, JsonValue>;

const READ: FootprintRead = { mainMb: 30, webkitMb: 120, helpersMb: 130, totalMb: 160, lifetimeMaxMb: 720, processes: 3 }

describe('footprint_report gpu', () => {
  test('no probe: the report is unchanged', () => {
    const control = /* SAFETY: test fixture narrows runtime value to asserted type */ footprintReportControl(READ) as JsonRecord
    expect(control.gpu).toBeUndefined()
    expect(control.gpu_reason).toBeUndefined()
  })

  test('webgpu runs: gpu = webgpu, no reason', () => {
    const control = /* SAFETY: test fixture narrows runtime value to asserted type */ footprintReportControl({ ...READ, gpu: 'webgpu', gpuReason: 'no-adapter' }) as JsonRecord
    expect(control.gpu).toBe('webgpu')
    expect(control.gpu_reason).toBeUndefined()
  })

  test('a fallback carries its reason in snake case', () => {
    const control = /* SAFETY: test fixture narrows runtime value to asserted type */ footprintReportControl({ ...READ, gpu: 'fallback', gpuReason: 'no-navigator-gpu' }) as JsonRecord
    expect(control.gpu).toBe('fallback')
    expect(control.gpu_reason).toBe('no_navigator_gpu')
  })

  test('an unknown reason keeps the fallback word and drops the reason', () => {
    const control = /* SAFETY: test fixture narrows runtime value to asserted type */ footprintReportControl({ ...READ, gpu: 'fallback', gpuReason: 'cosmic-ray' }) as JsonRecord
    expect(control.gpu).toBe('fallback')
    expect(control.gpu_reason).toBeUndefined()
  })

  test('an unknown gpu word drops both gpu fields, never the report', () => {
    const control = /* SAFETY: test fixture narrows runtime value to asserted type */ footprintReportControl({ ...READ, gpu: /* SAFETY: test fixture narrows runtime value to asserted type */ 'vulkan' as never, gpuReason: 'no-adapter' }) as JsonRecord
    expect(control.type).toBe('footprint_report')
    expect(control.total_mb_tenths).toBe(1600)
    expect(control.gpu).toBeUndefined()
    expect(control.gpu_reason).toBeUndefined()
  })

  test('the reasons are the gpu orb\'s seven', () => {
    expect([...FOOTPRINT_GPU_REASONS]).toEqual([
      'no_navigator_gpu',
      'no_adapter',
      'adapter_error',
      'no_context',
      'shader_error',
      'setup_error',
      'device_lost',
    ])
  })
})
