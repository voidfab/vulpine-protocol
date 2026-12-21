// TLA-ts formal model of RetiringContextSlot concurrency across MicrophonePcmStreamer
// and StreamingAudioPlayer (`src/index.ts`):
// - Concurrent `add()` / `wait()` / `settle()` (resolved or rejected) / `timeout` /
//   synchronous `cancel` interleavings across two retiring AudioContexts and two waiters,
// - Proves zero timer leaks, zero cancel-registration leaks, zero hung-close poisoning,
//   exact single-budget enforcement, cancellation preserves pending entries for successors,
//   and budget exhaustion with unsettled entries never reports false `settled: true`.
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/retiringContextSlot.tla.ts -noTE

type RcsEntryState = 'idle' | 'pending' | 'settled' | 'pruned';
type RcsWaiterState = 'idle' | 'waiting' | 'done_settled' | 'done_slow' | 'done_cancelled';
type RcsOutcome = 'none' | 'settled' | 'timeout' | 'cancelled';

const RCS_BOUND = 2;
const RCS_MAX_TIME = 3;

let rcsNow = 0;

// Two retiring context entries (symmetry-broken: entry 1 added before entry 2).
let rcsE1State: RcsEntryState = 'idle';
let rcsE1Deadline = 0;
let rcsE2State: RcsEntryState = 'idle';
let rcsE2Deadline = 0;

// Waiter 1 state (symmetry-broken: waiter 1 starts before waiter 2).
let rcsW1State: RcsWaiterState = 'idle';
let rcsW1BudgetEnd = 0;
let rcsW1SettledFlag = true;
let rcsW1CancelReg = false;
let rcsW1Awaiting1 = false;
let rcsW1Awaiting2 = false;
let rcsW1Timer1 = false;
let rcsW1Timer2 = false;
let rcsW1Out1: RcsOutcome = 'none';
let rcsW1Out2: RcsOutcome = 'none';

// Waiter 2 state.
let rcsW2State: RcsWaiterState = 'idle';
let rcsW2BudgetEnd = 0;
let rcsW2SettledFlag = true;
let rcsW2CancelReg = false;
let rcsW2Awaiting1 = false;
let rcsW2Awaiting2 = false;
let rcsW2Timer1 = false;
let rcsW2Timer2 = false;
let rcsW2Out1: RcsOutcome = 'none';
let rcsW2Out2: RcsOutcome = 'none';

// Safety violation detectors.
let rcsBudgetExceeded = false;
let rcsFalseSettledOnUnsettled = false;
let rcsHungClosePoisoned = false;
let rcsCancelPrunedEntry = false;

const rcsPruneExpired = () => {
  if (rcsE1State === 'pending' && rcsE1Deadline <= rcsNow) {
    rcsE1State = 'pruned';
    rcsE1Deadline = 0;
  }
  if (rcsE2State === 'pending' && rcsE2Deadline <= rcsNow) {
    rcsE2State = 'pruned';
    rcsE2Deadline = 0;
  }
};

const rcsFinishW1 = (nextState: 'done_settled' | 'done_slow' | 'done_cancelled') => {
  rcsW1Timer1 = false;
  rcsW1Timer2 = false;
  rcsW1Awaiting1 = false;
  rcsW1Awaiting2 = false;
  rcsW1Out1 = 'none';
  rcsW1Out2 = 'none';
  rcsW1CancelReg = false;
  rcsW1BudgetEnd = 0;
  rcsW1SettledFlag = true;
  rcsW1State = nextState;
};

const rcsFinishW2 = (nextState: 'done_settled' | 'done_slow' | 'done_cancelled') => {
  rcsW2Timer1 = false;
  rcsW2Timer2 = false;
  rcsW2Awaiting1 = false;
  rcsW2Awaiting2 = false;
  rcsW2Out1 = 'none';
  rcsW2Out2 = 'none';
  rcsW2CancelReg = false;
  rcsW2BudgetEnd = 0;
  rcsW2SettledFlag = true;
  rcsW2State = nextState;
};

const rcsArmSnapshotW1 = () => {
  rcsPruneExpired();
  const live1 = rcsE1State === 'pending';
  const live2 = rcsE2State === 'pending';
  if (!live1 && !live2) {
    rcsFinishW1(rcsW1SettledFlag ? 'done_settled' : 'done_slow');
    return;
  }
  if (rcsNow >= rcsW1BudgetEnd) {
    rcsFinishW1('done_slow');
    return;
  }
  if ((live1 && rcsE1Deadline <= rcsNow) || (live2 && rcsE2Deadline <= rcsNow)) {
    rcsHungClosePoisoned = true;
  }
  rcsW1Awaiting1 = live1;
  rcsW1Awaiting2 = live2;
  rcsW1Timer1 = live1;
  rcsW1Timer2 = live2;
  rcsW1Out1 = 'none';
  rcsW1Out2 = 'none';
};

const rcsArmSnapshotW2 = () => {
  rcsPruneExpired();
  const live1 = rcsE1State === 'pending';
  const live2 = rcsE2State === 'pending';
  if (!live1 && !live2) {
    rcsFinishW2(rcsW2SettledFlag ? 'done_settled' : 'done_slow');
    return;
  }
  if (rcsNow >= rcsW2BudgetEnd) {
    rcsFinishW2('done_slow');
    return;
  }
  if ((live1 && rcsE1Deadline <= rcsNow) || (live2 && rcsE2Deadline <= rcsNow)) {
    rcsHungClosePoisoned = true;
  }
  rcsW2Awaiting1 = live1;
  rcsW2Awaiting2 = live2;
  rcsW2Timer1 = live1;
  rcsW2Timer2 = live2;
  rcsW2Out1 = 'none';
  rcsW2Out2 = 'none';
};

export const rcsAdd = (entry: 1 | 2) => {
  if (entry === 1) {
    if (rcsE1State !== 'idle') return;
    rcsE1State = 'pending';
    rcsE1Deadline = rcsNow + RCS_BOUND;
    return;
  }
  if (rcsE1State === 'idle' || rcsE2State !== 'idle') return;
  rcsE2State = 'pending';
  rcsE2Deadline = rcsNow + RCS_BOUND;
};

export const rcsEntrySettle = (entry: 1 | 2) => {
  if (entry === 1) {
    if (rcsE1State !== 'pending') return;
    rcsE1State = 'settled';
    rcsE1Deadline = 0;
    if (rcsW1State === 'waiting' && rcsW1Awaiting1 && rcsW1Out1 === 'none') {
      rcsW1Out1 = 'settled';
      rcsW1Timer1 = false;
    }
    if (rcsW2State === 'waiting' && rcsW2Awaiting1 && rcsW2Out1 === 'none') {
      rcsW2Out1 = 'settled';
      rcsW2Timer1 = false;
    }
    return;
  }
  if (rcsE2State !== 'pending') return;
  rcsE2State = 'settled';
  rcsE2Deadline = 0;
  if (rcsW1State === 'waiting' && rcsW1Awaiting2 && rcsW1Out2 === 'none') {
    rcsW1Out2 = 'settled';
    rcsW1Timer2 = false;
  }
  if (rcsW2State === 'waiting' && rcsW2Awaiting2 && rcsW2Out2 === 'none') {
    rcsW2Out2 = 'settled';
    rcsW2Timer2 = false;
  }
};

export const rcsStartWait = (waiter: 1 | 2, syncCancel: boolean) => {
  if (waiter === 1) {
    if (rcsW1State !== 'idle') return;
    rcsW1BudgetEnd = rcsNow + RCS_BOUND;
    rcsW1SettledFlag = true;
    rcsW1CancelReg = true;
    if (syncCancel) {
      rcsFinishW1('done_cancelled');
      return;
    }
    rcsW1State = 'waiting';
    rcsArmSnapshotW1();
    return;
  }
  if (rcsW1State === 'idle' || rcsW2State !== 'idle') return;
  rcsW2BudgetEnd = rcsNow + RCS_BOUND;
  rcsW2SettledFlag = true;
  rcsW2CancelReg = true;
  if (syncCancel) {
    rcsFinishW2('done_cancelled');
    return;
  }
  rcsW2State = 'waiting';
  rcsArmSnapshotW2();
};

export const rcsAdvanceTick = () => {
  if (rcsNow >= RCS_MAX_TIME) return;
  // Ready Promise.all microtasks drain before the macrotask clock advances.
  if (rcsW1State === 'waiting' && (!rcsW1Awaiting1 || rcsW1Out1 !== 'none') && (!rcsW1Awaiting2 || rcsW1Out2 !== 'none')) return;
  if (rcsW2State === 'waiting' && (!rcsW2Awaiting1 || rcsW2Out1 !== 'none') && (!rcsW2Awaiting2 || rcsW2Out2 !== 'none')) return;
  // Timers due at or before rcsNow fire before the clock moves past them.
  if (rcsW1Timer1 && rcsNow >= (rcsE1Deadline < rcsW1BudgetEnd ? rcsE1Deadline : rcsW1BudgetEnd)) return;
  if (rcsW1Timer2 && rcsNow >= (rcsE2Deadline < rcsW1BudgetEnd ? rcsE2Deadline : rcsW1BudgetEnd)) return;
  if (rcsW2Timer1 && rcsNow >= (rcsE1Deadline < rcsW2BudgetEnd ? rcsE1Deadline : rcsW2BudgetEnd)) return;
  if (rcsW2Timer2 && rcsNow >= (rcsE2Deadline < rcsW2BudgetEnd ? rcsE2Deadline : rcsW2BudgetEnd)) return;
  rcsNow += 1;
};

export const rcsEntryTimerFire = (waiter: 1 | 2, entry: 1 | 2) => {
  if (waiter === 1) {
    if (rcsW1State !== 'waiting') return;
    if (entry === 1) {
      const due = rcsE1Deadline < rcsW1BudgetEnd ? rcsE1Deadline : rcsW1BudgetEnd;
      if (!rcsW1Timer1 || rcsNow < due) return;
      rcsW1Timer1 = false;
      rcsW1Out1 = 'timeout';
      return;
    }
    const due = rcsE2Deadline < rcsW1BudgetEnd ? rcsE2Deadline : rcsW1BudgetEnd;
    if (!rcsW1Timer2 || rcsNow < due) return;
    rcsW1Timer2 = false;
    rcsW1Out2 = 'timeout';
    return;
  }
  if (rcsW2State !== 'waiting') return;
  if (entry === 1) {
    const due = rcsE1Deadline < rcsW2BudgetEnd ? rcsE1Deadline : rcsW2BudgetEnd;
    if (!rcsW2Timer1 || rcsNow < due) return;
    rcsW2Timer1 = false;
    rcsW2Out1 = 'timeout';
    return;
  }
  const due = rcsE2Deadline < rcsW2BudgetEnd ? rcsE2Deadline : rcsW2BudgetEnd;
  if (!rcsW2Timer2 || rcsNow < due) return;
  rcsW2Timer2 = false;
  rcsW2Out2 = 'timeout';
};

const rcsApplyTimeoutE1 = (budgetEnd: number): boolean => {
  if (rcsE1Deadline <= budgetEnd || rcsE1Deadline <= rcsNow) {
    if (rcsE1State === 'pending') {
      rcsE1State = 'pruned';
      rcsE1Deadline = 0;
    }
    return false;
  }
  return true;
};

const rcsApplyTimeoutE2 = (budgetEnd: number): boolean => {
  if (rcsE2Deadline <= budgetEnd || rcsE2Deadline <= rcsNow) {
    if (rcsE2State === 'pending') {
      rcsE2State = 'pruned';
      rcsE2Deadline = 0;
    }
    return false;
  }
  return true;
};

const rcsResolveBudgetExhausted = (settledFlag: boolean): 'done_settled' | 'done_slow' => {
  const hadPending = rcsE1State === 'pending' || rcsE2State === 'pending';
  let finalSettled = settledFlag;
  if (hadPending) {
    rcsPruneExpired();
    finalSettled = false;
  }
  const nextState: 'done_settled' | 'done_slow' = finalSettled ? 'done_settled' : 'done_slow';
  if (hadPending && nextState === 'done_settled') rcsFalseSettledOnUnsettled = true;
  return nextState;
};

const rcsCompleteBatchW1 = () => {
  if (rcsW1State !== 'waiting') return;
  if ((rcsW1Awaiting1 && rcsW1Out1 === 'none') || (rcsW1Awaiting2 && rcsW1Out2 === 'none')) return;
  let budgetExhausted = rcsNow >= rcsW1BudgetEnd;
  if (rcsW1Awaiting1 && rcsW1Out1 === 'timeout') {
    rcsW1SettledFlag = false;
    if (rcsApplyTimeoutE1(rcsW1BudgetEnd)) budgetExhausted = true;
  }
  if (rcsW1Awaiting2 && rcsW1Out2 === 'timeout') {
    rcsW1SettledFlag = false;
    if (rcsApplyTimeoutE2(rcsW1BudgetEnd)) budgetExhausted = true;
  }
  rcsW1Awaiting1 = false;
  rcsW1Awaiting2 = false;
  rcsW1Out1 = 'none';
  rcsW1Out2 = 'none';
  if (rcsNow > rcsW1BudgetEnd) rcsBudgetExceeded = true;
  if (budgetExhausted) {
    rcsFinishW1(rcsResolveBudgetExhausted(rcsW1SettledFlag));
    return;
  }
  rcsArmSnapshotW1();
};

const rcsCompleteBatchW2 = () => {
  if (rcsW2State !== 'waiting') return;
  if ((rcsW2Awaiting1 && rcsW2Out1 === 'none') || (rcsW2Awaiting2 && rcsW2Out2 === 'none')) return;
  let budgetExhausted = rcsNow >= rcsW2BudgetEnd;
  if (rcsW2Awaiting1 && rcsW2Out1 === 'timeout') {
    rcsW2SettledFlag = false;
    if (rcsApplyTimeoutE1(rcsW2BudgetEnd)) budgetExhausted = true;
  }
  if (rcsW2Awaiting2 && rcsW2Out2 === 'timeout') {
    rcsW2SettledFlag = false;
    if (rcsApplyTimeoutE2(rcsW2BudgetEnd)) budgetExhausted = true;
  }
  rcsW2Awaiting1 = false;
  rcsW2Awaiting2 = false;
  rcsW2Out1 = 'none';
  rcsW2Out2 = 'none';
  if (rcsNow > rcsW2BudgetEnd) rcsBudgetExceeded = true;
  if (budgetExhausted) {
    rcsFinishW2(rcsResolveBudgetExhausted(rcsW2SettledFlag));
    return;
  }
  rcsArmSnapshotW2();
};

export const rcsCompleteWaitBatch = (waiter: 1 | 2) => {
  if (waiter === 1) {
    rcsCompleteBatchW1();
    return;
  }
  rcsCompleteBatchW2();
};

export const rcsCancelWait = (waiter: 1 | 2) => {
  const e1Before = rcsE1State;
  const e2Before = rcsE2State;
  if (waiter === 1) {
    if (rcsW1State !== 'waiting') return;
    rcsFinishW1('done_cancelled');
  } else {
    if (rcsW2State !== 'waiting') return;
    rcsFinishW2('done_cancelled');
  }
  if ((e1Before === 'pending' && rcsE1State !== 'pending') || (e2Before === 'pending' && rcsE2State !== 'pending')) {
    rcsCancelPrunedEntry = true;
  }
};

export const invRcsZeroTimerAndCancelLeaks = () =>
  (rcsW1State === 'waiting' || (!rcsW1Timer1 && !rcsW1Timer2 && !rcsW1CancelReg && !rcsW1Awaiting1 && !rcsW1Awaiting2))
  && (rcsW2State === 'waiting' || (!rcsW2Timer1 && !rcsW2Timer2 && !rcsW2CancelReg && !rcsW2Awaiting1 && !rcsW2Awaiting2))
  && (!rcsW1Timer1 || (rcsW1Awaiting1 && rcsW1Out1 === 'none'))
  && (!rcsW1Timer2 || (rcsW1Awaiting2 && rcsW1Out2 === 'none'))
  && (!rcsW2Timer1 || (rcsW2Awaiting1 && rcsW2Out1 === 'none'))
  && (!rcsW2Timer2 || (rcsW2Awaiting2 && rcsW2Out2 === 'none'));

export const invRcsSingleBudgetEnforced = () =>
  !rcsBudgetExceeded
  && (rcsW1State !== 'waiting' || rcsNow <= rcsW1BudgetEnd)
  && (rcsW2State !== 'waiting' || rcsNow <= rcsW2BudgetEnd);

export const invRcsNoFalseSettledOnUnsettled = () => !rcsFalseSettledOnUnsettled;

export const invRcsNoHungClosePoisoning = () => !rcsHungClosePoisoned;

export const invRcsCancelPreservesPending = () => !rcsCancelPrunedEntry;

export const retiringContextSlotSnapshot = () => ({
  rcsNow,
  rcsE1State,
  rcsE2State,
  rcsW1State,
  rcsW2State,
  rcsW1Timer1,
  rcsW1Timer2,
  rcsW2Timer1,
  rcsW2Timer2,
});
