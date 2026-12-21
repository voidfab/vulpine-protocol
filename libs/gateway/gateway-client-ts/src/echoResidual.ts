import type { PlaybackResidualMetrics } from '@voidfab/vulpine-protocol';
import FFT from 'fft.js';

export function clampUnit(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(1, value));
}

export function float32ToPcm16(samples: Float32Array): ArrayBuffer {
  const buffer = new ArrayBuffer(samples.length * 2);
  const view = new DataView(buffer);
  for (let i = 0; i < samples.length; i += 1) {
    const raw = samples[i];
    const sample = Number.isFinite(raw) ? Math.max(-1, Math.min(1, raw)) : 0;
    view.setInt16(i * 2, sample < 0 ? sample * 0x8000 : sample * 0x7fff, true);
  }
  return buffer;
}

export type MicrophoneVadHint = {
  speaking: boolean;
  confidence: number;
  residual?: PlaybackResidualMetrics;
};

export type MicrophoneVadHintSample = {
  micSamples: Float32Array;
  outputHistory: Float32Array;
  playbackActive: boolean;
  referenceValid?: boolean;
  nowMs: number;
};

type PlaybackResidual = {
  rms: number;
  inputRms: number;
  correlation: number;
  echoDelaySamples: number | undefined;
};

type EchoOffsetCandidate = { correlation: number; offset: number };
type EchoResidualEstimate = { residualEnergy: number; signCorrelation: number };
type EchoTap = { offset: number; rate: number; phase?: { amplitude: number; frequency: number } };

export class MicrophoneVadHintDetector {
  private readonly minimumLevel: number;
  private readonly heartbeatMs: number;
  private speaking = false;
  private playbackActive = false;
  private lastSentAt?: number;

  constructor(options: { minimumLevel: number; heartbeatMs?: number }) {
    if (!Number.isFinite(options.minimumLevel) || options.minimumLevel <= 0 || options.minimumLevel > 1) {
      throw new RangeError('minimumLevel must be finite and within (0, 1]');
    }
    this.minimumLevel = options.minimumLevel;
    this.heartbeatMs = typeof options.heartbeatMs === 'number' && Number.isFinite(options.heartbeatMs)
      ? Math.max(100, options.heartbeatMs)
      : 250;
  }

  private isSpeakingResidual(residual: PlaybackResidual): boolean {
    const activationFloor = this.minimumLevel / 14;
    const threshold = this.speaking ? activationFloor * 0.6 : activationFloor;
    return residual.correlation < 0.9
      && residual.rms / Math.max(residual.inputRms, Number.EPSILON) >= 0.45
      && residual.rms >= threshold;
  }

  private buildHint(
    speaking: boolean,
    residual: PlaybackResidual,
    referenceValid: boolean,
    frameSamples: number,
  ): MicrophoneVadHint {
    return {
      speaking,
      confidence: speaking ? clampUnit(residual.rms * 14) : 0,
      residual: {
        correlation: clampUnit(residual.correlation),
        residual_rms: clampUnit(residual.rms),
        input_rms: clampUnit(residual.inputRms),
        echo_delay_samples: residual.echoDelaySamples,
        reference_valid: referenceValid,
        frame_samples: frameSamples,
      },
    };
  }

  update(sample: MicrophoneVadHintSample): MicrophoneVadHint | undefined {
    const nowMs = Number.isFinite(sample.nowMs) ? sample.nowMs : 0;
    if (!sample.playbackActive) return this.reset();

    const referenceValid = sample.referenceValid !== false;
    const residual = referenceValid
      ? playbackResidual(sample.micSamples, sample.outputHistory)
      : { correlation: 1, inputRms: signalRms(sample.micSamples), rms: 0, echoDelaySamples: undefined };
    const nextSpeaking = this.isSpeakingResidual(residual);
    const shouldEmit = !this.playbackActive
      || nextSpeaking !== this.speaking
      || (this.lastSentAt !== undefined && nowMs - this.lastSentAt >= this.heartbeatMs);

    this.playbackActive = true;
    this.speaking = nextSpeaking;
    if (!shouldEmit) return undefined;

    this.lastSentAt = nowMs;
    return this.buildHint(nextSpeaking, residual, referenceValid, sample.micSamples.length);
  }

  reset(): MicrophoneVadHint | undefined {
    const shouldClear = this.playbackActive && this.speaking;
    this.playbackActive = false;
    this.speaking = false;
    this.lastSentAt = undefined;
    return shouldClear ? { speaking: false, confidence: 0 } : undefined;
  }
}

function recordStrongestPeak<T extends { offset: number }>(
  peaks: T[],
  candidate: T,
  scoreOf: (entry: T) => number,
  maxCount: number,
): void {
  const neighbor = peaks.findIndex((existing) => Math.abs(existing.offset - candidate.offset) <= 8);
  if (neighbor >= 0) {
    if (scoreOf(candidate) > scoreOf(peaks[neighbor]!)) {
      peaks[neighbor] = candidate;
      peaks.sort((left, right) => scoreOf(right) - scoreOf(left));
    }
    return;
  }
  if (peaks.length < maxCount || scoreOf(candidate) > scoreOf(peaks.at(-1)!)) {
    peaks.push(candidate);
    peaks.sort((left, right) => scoreOf(right) - scoreOf(left));
    if (peaks.length > maxCount) peaks.pop();
  }
}

function searchEchoCorrelationOffsets(
  microphoneLength: number,
  microphoneEnergy: number,
  maxOffset: number,
  correlationSamples: ArrayLike<number>,
  historySumPrefix: Float64Array,
  historyEnergyPrefix: Float64Array,
) {
  let bestCorrelation = 0;
  let bestResidualEnergy = microphoneEnergy;
  let bestOffset: number | undefined;
  const strongestOffsets: EchoOffsetCandidate[] = [];
  for (let offset = 0; offset <= maxOffset; offset += 1) {
    const referenceSum = historySumPrefix[offset + microphoneLength] - historySumPrefix[offset];
    const rawReferenceEnergy = historyEnergyPrefix[offset + microphoneLength] - historyEnergyPrefix[offset];
    const referenceEnergy = Math.max(0, rawReferenceEnergy - (referenceSum * referenceSum) / microphoneLength);
    if (referenceEnergy <= Number.EPSILON) continue;
    const dot = correlationSamples[offset * 2];
    const correlation = Math.abs(dot) / Math.sqrt(microphoneEnergy * referenceEnergy);
    recordStrongestPeak(strongestOffsets, { correlation, offset }, (entry) => entry.correlation, 64);
    if (correlation > bestCorrelation) {
      bestCorrelation = correlation;
      bestOffset = offset;
      bestResidualEnergy = Math.max(0, microphoneEnergy - (dot * dot) / referenceEnergy);
    }
  }
  return { bestCorrelation, bestResidualEnergy, bestOffset, strongestOffsets };
}

function refineResidualWithCandidate(
  state: { bestCorrelation: number; bestResidualEnergy: number },
  candidate: EchoResidualEstimate | undefined,
  microphoneEnergy: number,
): void {
  if (candidate === undefined) return;
  if (candidate.residualEnergy < state.bestResidualEnergy) {
    state.bestResidualEnergy = candidate.residualEnergy;
    state.bestCorrelation = Math.sqrt(Math.max(0, 1 - state.bestResidualEnergy / microphoneEnergy));
  }
  state.bestCorrelation = Math.max(state.bestCorrelation, candidate.signCorrelation);
}

function centerFloatSignal(samples: ArrayLike<number>) {
  let mean = 0;
  for (let index = 0; index < samples.length; index += 1) {
    const sample = samples[index]!;
    if (!Number.isFinite(sample)) return null;
    mean += sample;
  }
  mean /= samples.length;
  let energy = 0;
  const centered = new Float64Array(samples.length);
  for (let index = 0; index < samples.length; index += 1) {
    centered[index] = samples[index]! - mean;
    energy += centered[index] * centered[index];
  }
  return energy <= Number.EPSILON ? null : { centered, energy };
}

function buildFiniteHistoryInputs(history: Float32Array, fftSize: number) {
  const historyInput = new Float64Array(fftSize);
  const historyEnergyPrefix = new Float64Array(history.length + 1);
  const historySumPrefix = new Float64Array(history.length + 1);
  let historyEnergy = 0;
  for (let index = 0; index < history.length; index += 1) {
    const sample = Number.isFinite(history[index]) ? history[index] : 0;
    historyInput[index] = sample;
    historyEnergy += sample * sample;
    historyEnergyPrefix[index + 1] = historyEnergy;
    historySumPrefix[index + 1] = historySumPrefix[index] + sample;
  }
  return { historyInput, historyEnergyPrefix, historySumPrefix, historyEnergy };
}

function playbackResidual(microphone: Float32Array, history: Float32Array): PlaybackResidual {
  if (microphone.length === 0 || history.length < microphone.length) {
    return { rms: 0, inputRms: 0, correlation: 1, echoDelaySamples: undefined };
  }
  const centered = centerFloatSignal(microphone);
  if (!centered) return { rms: 0, inputRms: 0, correlation: 1, echoDelaySamples: undefined };
  const { centered: centeredMicrophone, energy: microphoneEnergy } = centered;
  const inputRms = Math.sqrt(microphoneEnergy / microphone.length);
  const maxOffset = history.length - microphone.length;
  const fftSize = 2 ** Math.ceil(Math.log2(history.length + microphone.length - 1));
  const { historyInput, historyEnergyPrefix, historySumPrefix, historyEnergy } = buildFiniteHistoryInputs(history, fftSize);
  if (historyEnergy <= Number.EPSILON) {
    return { rms: inputRms, inputRms, correlation: 0, echoDelaySamples: undefined };
  }
  const microphoneInput = new Float64Array(fftSize);
  microphoneInput.set(centeredMicrophone);
  const correlationSamples = historyCrossCorrelation(new FFT(fftSize), historyInput, microphoneInput);
  const state = searchEchoCorrelationOffsets(
    microphone.length,
    microphoneEnergy,
    maxOffset,
    correlationSamples,
    historySumPrefix,
    historyEnergyPrefix,
  );
  refineResidualWithCandidate(state, multipathEchoResidual(centeredMicrophone, historyInput, state.strongestOffsets), microphoneEnergy);
  const drift = estimateEchoDrift(centeredMicrophone, historyInput);
  if (drift !== undefined) {
    refineResidualWithCandidate(state, driftEchoResidual(centeredMicrophone, historyInput, drift), microphoneEnergy);
    refineResidualWithCandidate(state, driftedMultipathEchoResidual(centeredMicrophone, historyInput, state.strongestOffsets, drift), microphoneEnergy);
  }
  return {
    rms: Math.sqrt(state.bestResidualEnergy / microphone.length),
    inputRms,
    correlation: clampUnit(state.bestCorrelation),
    echoDelaySamples: state.bestOffset === undefined ? undefined : maxOffset - state.bestOffset,
  };
}

function multipathEchoResidual(
  microphone: Float64Array,
  history: Float64Array,
  strongestOffsets: Array<{ correlation: number; offset: number }>,
) {
  const radius = 1;
  const pathCenters: number[] = [];
  for (const candidate of strongestOffsets) {
    if (pathCenters.every((offset) => Math.abs(offset - candidate.offset) > radius * 2)) {
      pathCenters.push(candidate.offset);
      if (pathCenters.length === 4) break;
    }
  }
  const taps = pathCenters
    .flatMap((center) => Array.from({ length: radius * 2 + 1 }, (_, index) => ({
      offset: center + index - radius,
      rate: 1,
    })))
    .filter((tap, index, all) => (
      tap.offset >= 0
      && tap.offset + microphone.length <= history.length
      && all.findIndex((candidate) => candidate.offset === tap.offset) === index
    ));
  return fittedEchoResidual(microphone, history, taps);
}

function estimateEchoDrift(microphone: Float64Array, history: Float64Array) {
  const segmentLength = Math.min(128, Math.floor(microphone.length / 2));
  if (segmentLength < 128) return undefined;
  const lastStart = microphone.length - segmentLength;
  const first = bestSegmentOffset(microphone.slice(0, segmentLength), history);
  const last = bestSegmentOffset(microphone.slice(lastStart), history);
  if (!first || first.correlation < 0.5 || !last || last.correlation < 0.5) return undefined;
  const rate = (last.offset - first.offset) / lastStart;
  if (!Number.isFinite(rate) || Math.abs(rate - 1) > 0.005) return undefined;
  return { firstOffset: first.offset, rate };
}

function driftEchoResidual(
  microphone: Float64Array,
  history: Float64Array,
  drift: { firstOffset: number; rate: number },
) {
  const taps = Array.from({ length: 7 }, (_, index) => ({
    offset: drift.firstOffset + index - 3,
    rate: drift.rate,
  })).filter((tap) => tap.offset >= 0 && tap.offset + (microphone.length - 1) * tap.rate + 1 < history.length);
  return fittedEchoResidual(microphone, history, taps);
}

function driftedMultipathEchoResidual(
  microphone: Float64Array,
  history: Float64Array,
  strongestOffsets: Array<{ correlation: number; offset: number }>,
  drift: { firstOffset: number; rate: number },
) {
  const midpointShift = (drift.rate - 1) * (microphone.length - 1) / 2;
  const pathCenters = strongestOffsets.length > 0
    ? [Math.round(strongestOffsets[0].offset - midpointShift)]
    : [];
  while (pathCenters.length < 4) {
    const selectedTaps = pathCenters.flatMap((center) => [-3, -2, -1, 0, 1, 2, 3].map((delta) => ({
      offset: center + delta,
      rate: drift.rate,
    })));
    const selectedFit = fittedEchoResidual(microphone, history, selectedTaps);
    if (!selectedFit) break;
    const best = strongestResidualCenters(selectedFit.residualSamples, history, drift.rate).find((candidate) => (
      candidate.correlation >= 0.1
      && pathCenters.every((selected) => Math.abs(selected - candidate.offset) > 8)
    ));
    if (best === undefined) break;
    pathCenters.push(best.offset);
  }
  const fitTiming = (rate: number, phase?: { amplitude: number; frequency: number }) => fittedEchoResidual(
    microphone,
    history,
    pathCenters
      .flatMap((center) => [-3, -2, -1, 0, 1, 2, 3].map((delta) => ({ offset: center + delta, rate, phase })))
      .filter((tap) => tap.offset >= 0 && tap.offset + (microphone.length - 1) * tap.rate + 1 < history.length),
  );
  const rateFits = [-0.00025, 0, 0.00025]
    .map((delta) => ({ rate: drift.rate + delta, fit: fitTiming(drift.rate + delta) }))
    .filter((candidate) => candidate.fit !== undefined)
    .sort((left, right) => left.fit!.residualEnergy - right.fit!.residualEnergy);
  const bestRate = rateFits[0]?.rate;
  if (bestRate === undefined) return undefined;
  return [
    rateFits[0].fit!,
    ...[0.013, 0.031, 0.071, 0.173].flatMap((frequency) => [
      fitTiming(bestRate, { amplitude: -0.25, frequency }),
      fitTiming(bestRate, { amplitude: 0.25, frequency }),
    ]),
  ]
    .filter((fit) => fit !== undefined)
    .sort((left, right) => left!.residualEnergy - right!.residualEnergy)[0];
}

function correlateResidualCandidate(
  alignedResidual: Float64Array,
  residualEnergy: number,
  history: Float64Array,
  offset: number,
): number {
  let dot = 0;
  let referenceEnergy = 0;
  for (let index = 0; index < alignedResidual.length; index += 1) {
    const reference = history[offset + index];
    dot += alignedResidual[index] * reference;
    referenceEnergy += reference * reference;
  }
  return residualEnergy <= Number.EPSILON || referenceEnergy <= Number.EPSILON
    ? 0
    : Math.abs(dot) / Math.sqrt(residualEnergy * referenceEnergy);
}

function strongestResidualCenters(residual: Float64Array, history: Float64Array, rate: number) {
  const alignedLength = Math.max(1, Math.floor((residual.length - 1) * rate) + 1);
  const alignedResidual = new Float64Array(alignedLength);
  let residualEnergy = 0;
  for (let index = 0; index < alignedLength; index += 1) {
    const value = interpolatedHistory(residual, index / rate) ?? 0;
    alignedResidual[index] = value;
    residualEnergy += value * value;
  }
  const fftSize = 2 ** Math.ceil(Math.log2(history.length + alignedResidual.length - 1));
  const residualInput = new Float64Array(fftSize);
  residualInput.set(alignedResidual);
  const historyInput = new Float64Array(fftSize);
  historyInput.set(history);
  const correlations = historyCrossCorrelation(new FFT(fftSize), historyInput, residualInput);
  const maxOffset = history.length - alignedResidual.length;
  const strongest: Array<{ offset: number; score: number }> = [];
  for (let offset = 0; offset <= maxOffset; offset += 1) {
    recordStrongestPeak(strongest, { offset, score: Math.abs(correlations[offset * 2]) }, (entry) => entry.score, 16);
  }
  return strongest
    .map((candidate) => ({
      offset: candidate.offset,
      correlation: correlateResidualCandidate(alignedResidual, residualEnergy, history, candidate.offset),
    }))
    .sort((left, right) => right.correlation - left.correlation);
}

function buildPrefixSums(history: Float64Array) {
  const energyPrefix = new Float64Array(history.length + 1);
  const sumPrefix = new Float64Array(history.length + 1);
  for (let index = 0; index < history.length; index += 1) {
    energyPrefix[index + 1] = energyPrefix[index] + history[index] * history[index];
    sumPrefix[index + 1] = sumPrefix[index] + history[index];
  }
  return { energyPrefix, sumPrefix };
}

function segmentCorrelationAt(
  centeredSignal: Float64Array,
  signalEnergy: number,
  history: Float64Array,
  energyPrefix: Float64Array,
  sumPrefix: Float64Array,
  offset: number,
): number | undefined {
  if (offset < 0 || offset + centeredSignal.length > history.length) return undefined;
  const sum = sumPrefix[offset + centeredSignal.length] - sumPrefix[offset];
  const energy = energyPrefix[offset + centeredSignal.length] - energyPrefix[offset] - (sum * sum) / centeredSignal.length;
  if (energy <= Number.EPSILON) return undefined;
  let dot = 0;
  for (let index = 0; index < centeredSignal.length; index += 1) {
    dot += centeredSignal[index] * history[offset + index];
  }
  return Math.abs(dot) / Math.sqrt(signalEnergy * energy);
}

function refineParabolicOffset(
  best: { correlation: number; offset: number },
  left: number | undefined,
  right: number | undefined,
) {
  if (left === undefined || right === undefined) return best;
  const curvature = left - 2 * best.correlation + right;
  if (curvature >= -Number.EPSILON) return best;
  best.offset += Math.max(-0.5, Math.min(0.5, 0.5 * (left - right) / curvature));
  return best;
}

function bestSegmentOffset(signal: Float64Array, history: Float64Array) {
  if (signal.length === 0 || history.length < signal.length) return undefined;
  const centered = centerFloatSignal(signal);
  if (!centered) return undefined;
  const { energyPrefix, sumPrefix } = buildPrefixSums(history);
  const at = (offset: number) => segmentCorrelationAt(centered.centered, centered.energy, history, energyPrefix, sumPrefix, offset);
  let best: { correlation: number; offset: number } | undefined;
  for (let offset = 0; offset + signal.length <= history.length; offset += 1) {
    const correlation = at(offset);
    if (correlation !== undefined && (!best || correlation > best.correlation)) {
      best = { correlation, offset };
    }
  }
  return best ? refineParabolicOffset(best, at(best.offset - 1), at(best.offset + 1)) : undefined;
}

function buildNormalEquations(microphone: Float64Array, tapValues: Float64Array[]) {
  const tapCount = tapValues.length;
  const gram = Array.from({ length: tapCount }, () => new Float64Array(tapCount));
  const rhs = new Float64Array(tapCount);
  for (let left = 0; left < tapCount; left += 1) {
    for (let sample = 0; sample < microphone.length; sample += 1) {
      rhs[left] += tapValues[left][sample] * microphone[sample];
    }
    for (let right = 0; right <= left; right += 1) {
      for (let sample = 0; sample < microphone.length; sample += 1) {
        gram[left][right] += tapValues[left][sample] * tapValues[right][sample];
      }
    }
  }
  let trace = 0;
  for (let row = 0; row < tapCount; row += 1) {
    trace += gram[row][row];
    for (let column = 0; column < row; column += 1) gram[column][row] = gram[row][column];
  }
  const ridge = Math.max(Number.EPSILON, (trace / tapCount) * 1e-6);
  for (let row = 0; row < tapCount; row += 1) gram[row][row] += ridge;
  return { gram, rhs };
}

function evaluateEchoEstimate(microphone: Float64Array, tapValues: Float64Array[], coefficients: Float64Array) {
  const estimates = new Float64Array(microphone.length);
  let residualEnergy = 0;
  let signCorrelation = 0;
  let weightedSignCorrelation = 0;
  let signWeight = 0;
  for (let sample = 0; sample < microphone.length; sample += 1) {
    let estimate = 0;
    for (let tap = 0; tap < tapValues.length; tap += 1) {
      estimate += coefficients[tap] * tapValues[tap][sample];
    }
    estimates[sample] = estimate;
    const residual = microphone[sample] - estimate;
    residualEnergy += residual * residual;
    const signProduct = Math.sign(microphone[sample]) * Math.sign(estimate);
    signCorrelation += signProduct;
    const weight = Math.min(Math.abs(microphone[sample]), Math.abs(estimate));
    weightedSignCorrelation += weight * signProduct;
    signWeight += weight;
  }
  const linearSignCorrelation = Math.abs(signCorrelation / microphone.length);
  const authorizationSignCorrelation = signWeight <= Number.EPSILON ? 0 : Math.abs(weightedSignCorrelation / signWeight);
  return { estimates, residualEnergy, linearSignCorrelation, authorizationSignCorrelation };
}

function fittedEchoResidual(microphone: Float64Array, history: Float64Array, taps: EchoTap[]) {
  if (taps.length === 0 || microphone.length === 0) return undefined;
  const tapValues = taps.map((tap) => Float64Array.from(
    { length: microphone.length },
    (_, sample) => interpolatedHistory(
      history,
      tap.offset + sample * tap.rate + (tap.phase ? Math.sin(sample * tap.phase.frequency) * tap.phase.amplitude : 0),
    ) ?? 0,
  ));
  const { gram, rhs } = buildNormalEquations(microphone, tapValues);
  const coefficients = solveLinearSystem(gram, rhs);
  if (!coefficients) return undefined;
  const evaluated = evaluateEchoEstimate(microphone, tapValues, coefficients);
  const monotonic = monotonicEchoResidual(microphone, evaluated.estimates);
  return {
    residualEnergy: evaluated.linearSignCorrelation >= 0.89 && evaluated.authorizationSignCorrelation >= 0.9
      ? Math.min(evaluated.residualEnergy, monotonic.residualEnergy)
      : evaluated.residualEnergy,
    signCorrelation: evaluated.linearSignCorrelation,
    residualSamples: Float64Array.from(microphone, (sample, index) => sample - evaluated.estimates[index]),
  };
}

function monotonicEchoResidual(microphone: Float64Array, estimate: Float64Array) {
  const order = Array.from({ length: microphone.length }, (_, index) => index)
    .sort((left, right) => estimate[left] - estimate[right]);
  const binCount = Math.min(32, microphone.length);
  const bins = Array.from({ length: binCount }, (_, bin) => {
    const start = Math.floor(bin * order.length / binCount);
    const end = Math.floor((bin + 1) * order.length / binCount);
    let mean = 0;
    for (let position = start; position < end; position += 1) mean += microphone[order[position]];
    return { start, end, weight: end - start, mean: mean / Math.max(1, end - start) };
  });
  const orientation = bins.at(-1)!.mean >= bins[0].mean ? 1 : -1;
  const blocks: Array<{ start: number; end: number; weight: number; mean: number }> = [];
  for (const bin of bins) {
    blocks.push({ ...bin, mean: bin.mean * orientation });
    while (blocks.length >= 2 && blocks.at(-2)!.mean > blocks.at(-1)!.mean) {
      const right = blocks.pop()!;
      const left = blocks.pop()!;
      const weight = left.weight + right.weight;
      blocks.push({
        start: left.start,
        end: right.end,
        weight,
        mean: (left.mean * left.weight + right.mean * right.weight) / weight,
      });
    }
  }
  let residualEnergy = 0;
  let signCorrelation = 0;
  for (const block of blocks) {
    const prediction = block.mean * orientation;
    for (let position = block.start; position < block.end; position += 1) {
      const sample = microphone[order[position]];
      const residual = sample - prediction;
      residualEnergy += residual * residual;
      signCorrelation += Math.sign(sample) * Math.sign(prediction);
    }
  }
  return {
    residualEnergy,
    signCorrelation: Math.abs(signCorrelation / microphone.length),
  };
}

function historyCrossCorrelation(fft: FFT, history: Float64Array, signal: Float64Array): number[] {
  const signalSpectrum = fft.createComplexArray();
  const historySpectrum = fft.createComplexArray();
  fft.realTransform(signalSpectrum, signal);
  fft.completeSpectrum(signalSpectrum);
  fft.realTransform(historySpectrum, history);
  fft.completeSpectrum(historySpectrum);
  const product = fft.createComplexArray();
  for (let index = 0; index < product.length; index += 2) {
    const historyReal = historySpectrum[index];
    const historyImaginary = historySpectrum[index + 1];
    const signalReal = signalSpectrum[index];
    const signalImaginary = signalSpectrum[index + 1];
    product[index] = historyReal * signalReal + historyImaginary * signalImaginary;
    product[index + 1] = historyImaginary * signalReal - historyReal * signalImaginary;
  }
  const correlation = fft.createComplexArray();
  fft.inverseTransform(correlation, product);
  return correlation;
}

function interpolatedHistory(history: Float64Array, at: number) {
  const left = Math.floor(at);
  const right = left + 1;
  if (left < 0 || right >= history.length) return undefined;
  const fraction = at - left;
  return history[left] * (1 - fraction) + history[right] * fraction;
}

function signalRms(samples: ArrayLike<number>) {
  if (samples.length === 0) return 0;
  let energy = 0;
  for (let index = 0; index < samples.length; index += 1) {
    const sample = samples[index];
    if (!Number.isFinite(sample)) return 0;
    energy += sample * sample;
  }
  const rms = Math.sqrt(energy / samples.length);
  return Number.isFinite(rms) ? rms : 0;
}

function solveLinearSystem(matrix: Float64Array[], vector: Float64Array) {
  const size = vector.length;
  const augmented = matrix.map((row, index) => Float64Array.from([...row, vector[index]]));
  for (let column = 0; column < size; column += 1) {
    let pivot = column;
    for (let row = column + 1; row < size; row += 1) {
      if (Math.abs(augmented[row][column]) > Math.abs(augmented[pivot][column])) pivot = row;
    }
    if (Math.abs(augmented[pivot][column]) <= Number.EPSILON) return undefined;
    [augmented[column], augmented[pivot]] = [augmented[pivot], augmented[column]];
    const scale = augmented[column][column];
    for (let index = column; index <= size; index += 1) augmented[column][index] /= scale;
    for (let row = 0; row < size; row += 1) {
      if (row === column) continue;
      const factor = augmented[row][column];
      for (let index = column; index <= size; index += 1) {
        augmented[row][index] -= factor * augmented[column][index];
      }
    }
  }
  return Float64Array.from(augmented, (row) => row[size]);
}
