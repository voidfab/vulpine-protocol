// TLA-ts formal model of reduceHardpointTransition (`src/hardpointTransition.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/hardpointTransition.tla.ts -noTE

type Slot = 'none' | 'stt' | 'decision';
type OpenSlot = 'stt' | 'decision';
type Phase =
  | 'idle'
  | 'selecting_model'
  | 'previewing'
  | 'confirm_pending'
  | 'transitioning'
  | 'committed'
  | 'rolled_back'
  | 'failed';
type ValidModel = 'none' | 'm1' | 'm2' | 'm3';
type CandidateId = 'm1' | 'm2' | 'm3' | 'm_bad_digest' | 'm_incompat' | 'm_unknown';

let slot: Slot = 'none';
let phase: Phase = 'idle';
let attached: ValidModel = 'none';
let priorWorking: ValidModel = 'none';
let selected: ValidModel = 'none';
let previewTarget: ValidModel = 'none';
let activeTransitionSlot: Slot = 'none';
let transitionCount = 0;
let hadDistinctRollbackBeforeTransition = false;
let priorBeforeTransition: ValidModel = 'none';

const isEligible = (modelId: CandidateId): boolean => {
  if (modelId === 'm_bad_digest' || modelId === 'm_incompat' || modelId === 'm_unknown') return false;
  return modelId !== attached;
};

export const openSlot = (nextSlot: OpenSlot) => {
  if (phase === 'transitioning') return;
  const nextAttached: ValidModel = 'm1';
  const nextPrior: ValidModel =
    slot === nextSlot && priorWorking !== 'none' && priorWorking !== nextAttached
      ? priorWorking
      : nextAttached;
  slot = nextSlot;
  phase = 'selecting_model';
  attached = nextAttached;
  priorWorking = nextPrior;
  selected = 'none';
  previewTarget = 'none';
  hadDistinctRollbackBeforeTransition = false;
  priorBeforeTransition = 'none';
};

export const selectCandidate = (modelId: CandidateId) => {
  if (phase === 'transitioning' || slot === 'none') return;
  if (!isEligible(modelId)) return;
  if (modelId === 'm1' || modelId === 'm2' || modelId === 'm3') {
    selected = modelId;
    previewTarget = 'none';
    phase = 'selecting_model';
  }
};

export const preview = () => {
  if (phase === 'transitioning' || slot === 'none') return;
  if (phase === 'idle' || selected === 'none') return;
  if (!isEligible(selected)) return;
  previewTarget = selected;
  phase = 'previewing';
};

export const requestConfirm = () => {
  if (phase === 'transitioning') return;
  if ((phase !== 'previewing' && phase !== 'confirm_pending') || previewTarget === 'none') return;
  phase = 'confirm_pending';
};

export const confirm = (phraseMatches: boolean, externalInFlight: boolean) => {
  if (phase === 'transitioning' || externalInFlight || slot === 'none') return;
  if ((phase !== 'previewing' && phase !== 'confirm_pending') || previewTarget === 'none') return;
  if (!isEligible(previewTarget)) return;
  if (!phraseMatches) {
    phase = 'confirm_pending';
    return;
  }
  hadDistinctRollbackBeforeTransition = priorWorking !== 'none' && priorWorking !== attached;
  priorBeforeTransition = priorWorking;
  priorWorking = priorWorking !== 'none' ? priorWorking : attached;
  phase = 'transitioning';
  activeTransitionSlot = slot;
};

export const applyCommitted = (receiptSlot: OpenSlot) => {
  if (phase !== 'transitioning' || receiptSlot !== slot || previewTarget === 'none') return;
  if (transitionCount >= 3) return;
  const applied = previewTarget;
  const nextPrior: ValidModel = attached !== 'none' && attached !== applied ? attached : priorWorking;
  attached = applied;
  priorWorking = nextPrior;
  selected = 'none';
  previewTarget = 'none';
  transitionCount += 1;
  phase = 'committed';
  activeTransitionSlot = 'none';
  hadDistinctRollbackBeforeTransition = false;
  priorBeforeTransition = 'none';
};

export const applyAutoRolledBack = (receiptSlot: OpenSlot) => {
  if (phase !== 'transitioning' || receiptSlot !== slot || attached === 'none') return;
  const restored = attached;
  attached = restored;
  priorWorking = restored;
  previewTarget = 'none';
  phase = 'rolled_back';
  activeTransitionSlot = 'none';
  hadDistinctRollbackBeforeTransition = false;
  priorBeforeTransition = 'none';
};

export const applyFailed = (receiptSlot: OpenSlot) => {
  if (phase !== 'transitioning' || receiptSlot !== slot) return;
  previewTarget = 'none';
  phase = 'failed';
  activeTransitionSlot = 'none';
};

export const requestRollback = () => {
  if (phase === 'transitioning' || slot === 'none') return;
  if (priorWorking === 'none' || priorWorking === attached) return;
  if (!isEligible(priorWorking)) return;
  selected = priorWorking;
  previewTarget = priorWorking;
  phase = 'confirm_pending';
};

export const cancel = () => {
  if (phase === 'transitioning') return;
  selected = 'none';
  previewTarget = 'none';
  phase = 'idle';
  hadDistinctRollbackBeforeTransition = false;
  priorBeforeTransition = 'none';
};

export const hardpointSnapshot = () => ({
  slot,
  phase,
  attached,
  priorWorking,
  selected,
  previewTarget,
  activeTransitionSlot,
  transitionCount,
});

export const invLockCoherence = () =>
  (phase === 'transitioning') === (activeTransitionSlot !== 'none') &&
  (activeTransitionSlot === 'none' || activeTransitionSlot === slot);

export const invPreviewValidAndEligible = () =>
  previewTarget === 'none' || (slot !== 'none' && previewTarget !== attached);

export const invPreviewOnlyInActivePhases = () =>
  (previewTarget !== 'none') ===
  (phase === 'previewing' || phase === 'confirm_pending' || phase === 'transitioning');

export const invFailedPreservesRollbackTarget = () =>
  !(phase === 'failed' && hadDistinctRollbackBeforeTransition && priorWorking !== priorBeforeTransition);

export const invTransitionCountBounded = () => transitionCount >= 0 && transitionCount <= 3;
