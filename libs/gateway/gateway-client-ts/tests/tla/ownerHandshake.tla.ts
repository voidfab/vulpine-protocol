// TLA-ts formal model of VoiceGatewayClient owner handshake, lease generation,
// audio_reset epoch handling, and admission hold (`src/index.ts`, `src/ownerStore.ts`).
// Run: npx --yes tla libs/gateway/gateway-client-ts/tests/tla/ownerHandshake.tla.ts -noTE

type SocketState = 'closed' | 'open';
type HandshakeStage = 'awaiting_gateway_hello' | 'awaiting_capabilities' | 'accepted';
type OwnerId = 'none' | 'o1' | 'o2';
type ValidOwnerId = 'o1' | 'o2';
type LeaseGen = 1 | 2 | 3;
type OwnerErrorCode = 'owner_busy' | 'owner_refused' | 'owner_other';

let socketState: SocketState = 'closed';
let handshakeStage: HandshakeStage = 'awaiting_gateway_hello';
let receivedGatewayHello = false;
let receivedOwnerReceipt = false;
let helloTimerArmed = false;
let livenessArmed = false;
let connectionGeneration = 0;
let messageEpoch = 0;
let queuedHelloEpoch: number | null = null;
let queuedCapEpoch: number | null = null;
let storedOwner: OwnerId = 'none';
let storedLeaseGen = 0;
let loadedOwner: OwnerId = 'none';
let loadedLeaseGen = 0;
let storeSupportsClear = true;
let ownerHold = false;
let updateHold = false;
let sessionBound = false;
let pendingAudioCount = 0;
let maxAcceptedLeaseGenO1 = 0;
let maxAcceptedLeaseGenO2 = 0;

const retireSocket = () => {
  if (socketState !== 'open') return;
  socketState = 'closed';
  handshakeStage = 'awaiting_gateway_hello';
  receivedGatewayHello = false;
  receivedOwnerReceipt = false;
  helloTimerArmed = false;
  livenessArmed = false;
  queuedHelloEpoch = null;
  queuedCapEpoch = null;
  loadedOwner = 'none';
  loadedLeaseGen = 0;
  sessionBound = false;
  pendingAudioCount = 0;
  if (connectionGeneration < 3) connectionGeneration += 1;
};

const holdOwnerAdmission = () => {
  ownerHold = true;
  retireSocket();
};

export const connectSocket = () => {
  if (ownerHold || updateHold || socketState === 'open' || connectionGeneration >= 3) return;
  connectionGeneration += 1;
  socketState = 'open';
  handshakeStage = 'awaiting_gateway_hello';
  receivedGatewayHello = false;
  receivedOwnerReceipt = false;
  helloTimerArmed = true;
  livenessArmed = false;
  messageEpoch = 0;
  queuedHelloEpoch = null;
  queuedCapEpoch = null;
  loadedOwner = 'none';
  loadedLeaseGen = 0;
  sessionBound = false;
  pendingAudioCount = 0;
};

export const recvGatewayHello = () => {
  if (socketState !== 'open') return;
  if (receivedGatewayHello || handshakeStage !== 'awaiting_gateway_hello') {
    retireSocket();
    return;
  }
  receivedGatewayHello = true;
  helloTimerArmed = false;
  queuedHelloEpoch = messageEpoch;
};

export const processGatewayHello = (storeFails: boolean) => {
  if (socketState !== 'open' || queuedHelloEpoch === null) return;
  const epoch = queuedHelloEpoch;
  queuedHelloEpoch = null;
  if (epoch !== messageEpoch) return;
  if (storeFails) {
    holdOwnerAdmission();
    return;
  }
  loadedOwner = storedOwner;
  loadedLeaseGen = storedLeaseGen;
  handshakeStage = 'awaiting_capabilities';
};

export const recvCapabilitiesAccepted = () => {
  if (socketState !== 'open') return;
  if (receivedOwnerReceipt || handshakeStage !== 'awaiting_capabilities') {
    retireSocket();
    return;
  }
  receivedOwnerReceipt = true;
  queuedCapEpoch = messageEpoch;
};

export const processCapabilitiesAccepted = (
  ownerId: ValidOwnerId,
  leaseGen: LeaseGen,
  saveFails: boolean,
) => {
  if (socketState !== 'open' || queuedCapEpoch === null) return;
  const epoch = queuedCapEpoch;
  queuedCapEpoch = null;
  if (epoch !== messageEpoch) return;
  if (handshakeStage !== 'awaiting_capabilities') {
    retireSocket();
    return;
  }
  if (
    loadedOwner !== 'none' &&
    (ownerId !== loadedOwner || leaseGen <= loadedLeaseGen)
  ) {
    holdOwnerAdmission();
    return;
  }
  if (saveFails) {
    holdOwnerAdmission();
    return;
  }
  storedOwner = ownerId;
  storedLeaseGen = leaseGen;
  if (ownerId === 'o1' && leaseGen > maxAcceptedLeaseGenO1) maxAcceptedLeaseGenO1 = leaseGen;
  if (ownerId === 'o2' && leaseGen > maxAcceptedLeaseGenO2) maxAcceptedLeaseGenO2 = leaseGen;
  handshakeStage = 'accepted';
  livenessArmed = true;
};

export const recvAudioReset = () => {
  if (socketState !== 'open') return;
  if (handshakeStage === 'accepted' && messageEpoch < 3) messageEpoch += 1;
  pendingAudioCount = 0;
};

export const recvOwnerError = (code: OwnerErrorCode, clearFails: boolean) => {
  if (socketState !== 'open') return;
  if (code === 'owner_busy') {
    retireSocket();
    return;
  }
  if (
    code === 'owner_refused' &&
    handshakeStage === 'awaiting_capabilities' &&
    loadedOwner !== 'none'
  ) {
    if (!storeSupportsClear || clearFails) {
      holdOwnerAdmission();
      return;
    }
    storedOwner = 'none';
    storedLeaseGen = 0;
    retireSocket();
    return;
  }
  holdOwnerAdmission();
};

export const recvUpdateNeeded = () => {
  if (socketState !== 'open') return;
  if (handshakeStage !== 'awaiting_capabilities') {
    retireSocket();
    return;
  }
  updateHold = true;
  retireSocket();
};

export const recvSessionStarted = () => {
  if (socketState !== 'open') return;
  if (handshakeStage !== 'accepted') {
    retireSocket();
    return;
  }
  pendingAudioCount = 0;
  sessionBound = true;
};

export const recvAudioChunkMeta = () => {
  if (socketState !== 'open') return;
  if (handshakeStage !== 'accepted') {
    retireSocket();
    return;
  }
  if (pendingAudioCount > 0) {
    retireSocket();
    return;
  }
  pendingAudioCount = 1;
};

export const recvAudioBinary = (lengthMatches: boolean) => {
  if (socketState !== 'open') return;
  if (handshakeStage !== 'accepted') {
    retireSocket();
    return;
  }
  if (pendingAudioCount === 0 || !lengthMatches) {
    retireSocket();
    return;
  }
  pendingAudioCount = 0;
};

export const helloTimeout = () => {
  if (
    socketState !== 'open' ||
    !helloTimerArmed ||
    receivedGatewayHello ||
    handshakeStage !== 'awaiting_gateway_hello'
  ) {
    return;
  }
  retireSocket();
};

export const ownerSocketClose = () => {
  if (socketState !== 'open') return;
  retireSocket();
};

export const toggleStoreSupportsClear = () => {
  if (socketState !== 'closed' || connectionGeneration > 0) return;
  storeSupportsClear = !storeSupportsClear;
};

export const ownerSnapshot = () => ({
  socketState,
  handshakeStage,
  receivedGatewayHello,
  receivedOwnerReceipt,
  helloTimerArmed,
  livenessArmed,
  connectionGeneration,
  messageEpoch,
  queuedHelloEpoch,
  queuedCapEpoch,
  storedOwner,
  storedLeaseGen,
  ownerHold,
  updateHold,
  sessionBound,
  pendingAudioCount,
});

export const invOwnerHoldBlocksAdmission = () =>
  !(ownerHold && (socketState === 'open' || handshakeStage === 'accepted' || sessionBound));

export const invSessionRequiresAccepted = () =>
  !sessionBound || (socketState === 'open' && handshakeStage === 'accepted' && !ownerHold && !updateHold);

export const invAudioQueueBoundedAndGated = () =>
  pendingAudioCount >= 0 &&
  pendingAudioCount <= 1 &&
  (pendingAudioCount === 0 || (socketState === 'open' && handshakeStage === 'accepted'));

export const invLeaseGenerationMonotonic = () =>
  (storedOwner !== 'o1' || storedLeaseGen >= maxAcceptedLeaseGenO1) &&
  (storedOwner !== 'o2' || storedLeaseGen >= maxAcceptedLeaseGenO2);

export const invAcceptedHasSavedOwner = () =>
  handshakeStage !== 'accepted' ||
  (socketState === 'open' && storedOwner !== 'none' && storedLeaseGen >= 1 && livenessArmed);

export const invNoHandshakeWedge = () => {
  if (socketState !== 'open') return true;
  if (handshakeStage === 'awaiting_gateway_hello') {
    return helloTimerArmed || (queuedHelloEpoch !== null && queuedHelloEpoch === messageEpoch);
  }
  if (handshakeStage === 'awaiting_capabilities' && receivedOwnerReceipt) {
    return queuedCapEpoch !== null && queuedCapEpoch === messageEpoch;
  }
  return true;
};
