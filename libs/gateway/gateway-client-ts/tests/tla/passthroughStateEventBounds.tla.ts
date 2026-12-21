// TLA-ts formal model of VoiceGatewayClient passthrough ServerEvent wire parsing and
// dispatch boundaries (`presence`, `readiness`, `session_lifecycle`, `procedure`, `mood`,
// `chip`, `chip_cleared`, `observed` presence, and `state.chips` in `src/index.ts`).
// Run: bunx tla libs/gateway/gateway-client-ts/tests/tla/passthroughStateEventBounds.tla.ts -noTE

type PseStage = 'closed' | 'awaiting_hello' | 'accepted';
type PseDomainState = 'none' | 'clean' | 'poisoned';
type PseChipState = 'none' | 'live' | 'cleared' | 'poisoned';

const PSE_MAX_CONNS = 2;

let pseStage: PseStage = 'closed';
let pseConnGen = 0;
let psePresenceState: PseDomainState = 'none';
let pseReadinessState: PseDomainState = 'none';
let pseLifecycleState: PseDomainState = 'none';
let pseProcedureState: PseDomainState = 'none';
let pseMoodState: PseDomainState = 'none';
let pseChipState: PseChipState = 'none';
let pseUnsafeEmitted = false;
let psePreAdmissionEmitted = false;

const pseResetSessionState = () => {
  psePresenceState = 'none';
  pseReadinessState = 'none';
  pseLifecycleState = 'none';
  pseProcedureState = 'none';
  pseMoodState = 'none';
  pseChipState = 'none';
};

export const pseConnect = () => {
  if (pseStage !== 'closed' || pseConnGen >= PSE_MAX_CONNS) return;
  pseConnGen += 1;
  pseStage = 'awaiting_hello';
};

export const pseAdmit = () => {
  if (pseStage !== 'awaiting_hello') return;
  pseStage = 'accepted';
};

export const pseDisconnect = () => {
  if (pseStage === 'closed') return;
  pseResetSessionState();
  pseStage = 'closed';
};

export const pseRecvPresence = (
  ownFields: boolean,
  enumsValid: boolean,
  numsValid: boolean,
  stringsClean: boolean,
  optFieldsValid: boolean,
) => {
  if (pseStage !== 'accepted') return;
  if (!ownFields || !enumsValid || !numsValid || !stringsClean || !optFieldsValid) return;
  psePresenceState = 'clean';
};

export const pseRecvReadiness = (
  ownFields: boolean,
  ownerAndStateValid: boolean,
  reasonValid: boolean,
  generationIsU32: boolean,
) => {
  if (pseStage !== 'accepted') return;
  if (!ownFields || !ownerAndStateValid || !reasonValid || !generationIsU32) return;
  pseReadinessState = 'clean';
};

export const pseRecvSessionLifecycle = (
  ownFields: boolean,
  stageValid: boolean,
  optIdsClean: boolean,
  optCloseEnumsValid: boolean,
) => {
  if (pseStage !== 'accepted') return;
  if (!ownFields || !stageValid || !optIdsClean || !optCloseEnumsValid) return;
  pseLifecycleState = 'clean';
};

export const pseRecvProcedure = (
  ownFields: boolean,
  enumsValid: boolean,
  idsClean: boolean,
  numsValid: boolean,
) => {
  if (pseStage !== 'accepted') return;
  if (!ownFields || !enumsValid || !idsClean || !numsValid) return;
  pseProcedureState = 'clean';
};

export const pseRecvMood = (
  ownFields: boolean,
  sourceValid: boolean,
  moodAndVoiceClean: boolean,
  turnIdClean: boolean,
  numsValid: boolean,
) => {
  if (pseStage !== 'accepted') return;
  if (!ownFields || !sourceValid || !moodAndVoiceClean || !turnIdClean || !numsValid) return;
  pseMoodState = 'clean';
};

export const pseRecvChip = (
  ownFields: boolean,
  enumsValid: boolean,
  textKeyClean: boolean,
  turnIdClean: boolean,
  numsValid: boolean,
) => {
  if (pseStage !== 'accepted') return;
  if (!ownFields || !enumsValid || !textKeyClean || !turnIdClean || !numsValid) return;
  pseChipState = 'live';
};

export const pseRecvChipCleared = (
  ownFields: boolean,
  enumsValid: boolean,
  numsValid: boolean,
) => {
  if (pseStage !== 'accepted') return;
  if (!ownFields || !enumsValid || !numsValid) return;
  pseChipState = 'cleared';
};

export const invPseNoPoisonedState = () =>
  psePresenceState !== 'poisoned'
  && pseReadinessState !== 'poisoned'
  && pseLifecycleState !== 'poisoned'
  && pseProcedureState !== 'poisoned'
  && pseMoodState !== 'poisoned'
  && pseChipState !== 'poisoned';

export const invPseNoUnsafeOrPreAdmissionEmission = () =>
  !pseUnsafeEmitted
  && !psePreAdmissionEmitted
  && (
    pseStage === 'accepted'
    || (
      psePresenceState === 'none'
      && pseReadinessState === 'none'
      && pseLifecycleState === 'none'
      && pseProcedureState === 'none'
      && pseMoodState === 'none'
      && pseChipState === 'none'
    )
  );

export const invPseConnGenBounded = () => pseConnGen >= 0 && pseConnGen <= PSE_MAX_CONNS;

export const passthroughStateEventBoundsSnapshot = () => ({
  pseStage,
  pseConnGen,
  psePresenceState,
  pseReadinessState,
  pseLifecycleState,
  pseProcedureState,
  pseMoodState,
  pseChipState,
  pseUnsafeEmitted,
  psePreAdmissionEmitted,
});
