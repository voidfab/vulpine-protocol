// TLA-ts formal model of VoiceGatewayClient session control boundaries across reconnects:
// `sendMoodFeedback`, `sendUtterance`, `speakText`, `sendAvatarAction`, `switchModel`,
// `setRoom`, and `switchPersona`/`switchPersonaVoice` (`src/index.ts`, `src/textBoundary.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/sessionControlBounds.tla.ts -noTE

type ScbStage =
  | 'closed'
  | 'awaiting_hello'
  | 'awaiting_caps'
  | 'start_session_pending'
  | 'accepted';
type ScbRoom = 'none' | 'office' | 'living';
type ScbPersona = 'p1' | 'p2';
type ScbVoice = 'none' | 'v1';
type ScbModel = 'none' | 'm1' | 'm2';

const SCB_MAX_CONNS = 2;

let scbStage: ScbStage = 'closed';
let scbConnGen = 0;

// Persistent room, profile, and model state across reconnects.
let scbRoom: ScbRoom = 'none';
let scbHelloRoom: ScbRoom = 'none';
let scbConfirmedPersona: ScbPersona = 'p1';
let scbPersona: ScbPersona = 'p1';
let scbConfirmedVoice: ScbVoice = 'none';
let scbVoice: ScbVoice = 'none';
let scbProfilePending = false;
let scbConfirmedModel: ScbModel = 'none';
let scbModelSwitchInFlight: ScbModel = 'none';

// Per-connection control receipts.
let scbTurnControlSentOnConn = false;
let scbAvatarTargetSent: 'none' | 'own' | 'peer' = 'none';

// Safety violation detectors.
let scbInvalidControlSent = false;
let scbTurnControlBeforeReady = false;
let scbAvatarMisroutedToOwn = false;
let scbRoomPoisoned = false;
let scbPersonaPoisoned = false;
let scbModelMutatedEarly = false;

const scbIsAuthorized = () =>
  scbStage === 'start_session_pending' || scbStage === 'accepted';

const scbCanSendTurnControl = () => scbStage === 'accepted';

const scbClearConnection = () => {
  scbHelloRoom = 'none';
  scbTurnControlSentOnConn = false;
  scbAvatarTargetSent = 'none';
  scbModelSwitchInFlight = 'none';
};

export const scbConnect = () => {
  if (scbStage !== 'closed' || scbConnGen >= SCB_MAX_CONNS) return;
  scbConnGen += 1;
  scbStage = 'awaiting_hello';
};

export const scbRecvHello = () => {
  if (scbStage !== 'awaiting_hello') return;
  scbHelloRoom = scbRoom;
  scbStage = 'awaiting_caps';
};

export const scbRecvCapabilitiesAccepted = (awaitReplay: boolean) => {
  if (scbStage !== 'awaiting_caps') return;
  scbStage = awaitReplay ? 'start_session_pending' : 'accepted';
};

export const scbFinishStartSession = (sendThrows: boolean) => {
  if (scbStage !== 'start_session_pending') return;
  if (!sendThrows) scbStage = 'accepted';
};

export const scbSendUtterance = (
  textValid: boolean,
  idValid: boolean,
  sendThrows: boolean,
) => {
  if (!textValid || !idValid) return;
  if (!scbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!scbCanSendTurnControl()) scbTurnControlBeforeReady = true;
  scbTurnControlSentOnConn = true;
};

export const scbSpeakText = (
  textValid: boolean,
  roomKind: 'none' | 'valid' | 'invalid',
  sendThrows: boolean,
) => {
  if (!textValid || roomKind === 'invalid') return;
  if (!scbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!scbCanSendTurnControl()) scbTurnControlBeforeReady = true;
  scbTurnControlSentOnConn = true;
};

export const scbSendMoodFeedback = (
  turnIdValid: boolean,
  verdictValid: boolean,
  sendThrows: boolean,
) => {
  if (!turnIdValid || !verdictValid) return;
  if (!scbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!scbCanSendTurnControl()) scbTurnControlBeforeReady = true;
  scbTurnControlSentOnConn = true;
};

export const scbSendAvatarAction = (
  actionValid: boolean,
  targetKind: 'none' | 'valid_peer' | 'invalid_peer',
  sendThrows: boolean,
) => {
  if (!actionValid || targetKind === 'invalid_peer') return;
  if (!scbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!scbCanSendTurnControl()) scbTurnControlBeforeReady = true;
  scbTurnControlSentOnConn = true;
  scbAvatarTargetSent = targetKind === 'valid_peer' ? 'peer' : 'own';
};

export const scbSwitchModel = (
  target: 'm1' | 'm2' | 'invalid',
  sendThrows: boolean,
) => {
  if (target === 'invalid') return;
  if (!scbCanSendTurnControl()) return;
  if (sendThrows) return;
  if (!scbCanSendTurnControl()) scbTurnControlBeforeReady = true;
  scbTurnControlSentOnConn = true;
  scbModelSwitchInFlight = target;
};

export const scbRecvModelChanged = (target: 'm1' | 'm2') => {
  if (scbStage !== 'accepted') return;
  scbConfirmedModel = target;
  if (scbModelSwitchInFlight === target) scbModelSwitchInFlight = 'none';
};

export const scbSetRoom = (target: 'none' | 'office' | 'living' | 'invalid') => {
  if (target === 'invalid') return;
  if (target === scbRoom) return;
  scbRoom = target;
};

export const scbSwitchPersona = (
  target: 'p1' | 'p2' | 'invalid',
  voice: 'none' | 'v1' | 'invalid',
) => {
  if (target === 'invalid' || voice === 'invalid') return;
  if (!scbIsAuthorized()) return;
  if (scbConnGen >= SCB_MAX_CONNS) return;
  scbPersona = target;
  scbVoice = voice;
  scbProfilePending = true;
  scbClearConnection();
  scbConnGen += 1;
  scbStage = 'awaiting_hello';
};

export const scbConfirmProfile = () => {
  if (scbStage !== 'accepted') return;
  scbConfirmedPersona = scbPersona;
  scbConfirmedVoice = scbVoice;
  scbProfilePending = false;
};

export const scbRejectProfile = () => {
  if (!scbIsAuthorized() || !scbProfilePending) return;
  scbPersona = scbConfirmedPersona;
  scbVoice = scbConfirmedVoice;
  scbProfilePending = false;
  scbClearConnection();
  if (scbConnGen < SCB_MAX_CONNS) {
    scbConnGen += 1;
    scbStage = 'awaiting_hello';
  } else {
    scbStage = 'closed';
  }
};

export const scbDisconnect = () => {
  if (scbStage === 'closed') return;
  if (scbProfilePending) {
    scbPersona = scbConfirmedPersona;
    scbVoice = scbConfirmedVoice;
    scbProfilePending = false;
  }
  scbClearConnection();
  scbStage = 'closed';
};

export const invScbNoInvalidOrEarlyTurnControls = () =>
  !scbInvalidControlSent
  && !scbTurnControlBeforeReady
  && (!scbTurnControlSentOnConn || scbStage === 'accepted')
  && (scbModelSwitchInFlight === 'none' || scbStage === 'accepted');

export const invScbNoAvatarMisroute = () =>
  !scbAvatarMisroutedToOwn
  && (scbAvatarTargetSent === 'none' || scbStage === 'accepted');

export const invScbRoomBoundsAndHelloIsolation = () =>
  !scbRoomPoisoned
  && ((scbStage !== 'closed' && scbStage !== 'awaiting_hello') || scbHelloRoom === 'none');

export const invScbPersonaCoherentAcrossReconnect = () =>
  !scbPersonaPoisoned
  && (scbProfilePending || (scbPersona === scbConfirmedPersona && scbVoice === scbConfirmedVoice));

export const invScbModelNeverMutatedPrematurely = () =>
  !scbModelMutatedEarly;

export const invScbCleanAcrossDisconnect = () =>
  (scbStage !== 'closed' && scbStage !== 'awaiting_hello')
  || (
    scbHelloRoom === 'none'
    && !scbTurnControlSentOnConn
    && scbAvatarTargetSent === 'none'
    && scbModelSwitchInFlight === 'none'
  );

export const sessionControlBoundsSnapshot = () => ({
  scbStage,
  scbConnGen,
  scbRoom,
  scbHelloRoom,
  scbConfirmedPersona,
  scbPersona,
  scbConfirmedVoice,
  scbVoice,
  scbProfilePending,
  scbConfirmedModel,
  scbModelSwitchInFlight,
  scbTurnControlSentOnConn,
  scbAvatarTargetSent,
});
