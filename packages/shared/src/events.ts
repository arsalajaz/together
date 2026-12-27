import type { z } from "zod";
import type { AppErrorShape } from "./errors";
import type { ChatHistoryResponse, ChatMessage, chatSendRequestSchema } from "./schemas/chat";
import type {
  bufferingRequestSchema,
  callMediaRequestSchema,
  clockPingRequestSchema,
  createRoomRequestSchema,
  emptyRequestSchema,
  joinRoomRequestSchema,
  lockRequestSchema,
  mediaChangeRequestSchema,
  modeChangeRequestSchema,
  ownerTransferRequestSchema,
  pairingRedeemRequestSchema,
  participantRemoveRequestSchema,
  participantUpdateRequestSchema,
  pauseRequestSchema,
  playbackReadyRequestSchema,
  playRequestSchema,
  presenterChangeRequestSchema,
  rateChangeRequestSchema,
  resumeRoomRequestSchema,
  roomPreviewRequestSchema,
  screenQualityUpdateRequestSchema,
  screenStartRequestSchema,
  screenStopRequestSchema,
  seekRequestSchema,
  settingsUpdateRequestSchema,
  syncRequestSchema,
} from "./schemas/payloads";
import type { ParticipantPlaybackStatus, PlaybackOrigin, PlaybackState } from "./schemas/playback";
import type {
  CallState,
  LiveKitAccess,
  Participant,
  RoomPreview,
  RoomState,
  ScreenState,
  SessionGrant,
} from "./schemas/room";
import type {
  CallQualityMessage,
  CallQualityRequest,
  AnswerMessage,
  AnswerRequest,
  DisconnectMessage,
  DisconnectRequest,
  IceCandidateMessage,
  IceCandidateRequest,
  IceServersResponse,
  OfferMessage,
  OfferRequest,
  RestartMessage,
  RestartRequest,
} from "./schemas/signaling";

/** Result passed to Socket.IO acknowledgement callbacks. */
export type AckResult<T> = { ok: true; data: T } | { ok: false; error: AppErrorShape };
export type Ack<T> = (result: AckResult<T>) => void;

type In<S extends z.ZodType> = z.input<S>;

export interface PlaybackCommandResult {
  state: PlaybackState;
}

export interface ClockPingResponse {
  t0: number;
  serverTime: number;
}

export interface SessionRefreshResponse {
  sessionToken: string;
  sessionExpiresAt: number;
}

/** Shown in the Vibe app and typed into the extension. Works once, until `expiresAt`. */
export interface PairingCode {
  code: string;
  expiresAt: number;
}

/** Events emitted by clients and handled by the server. */
export interface ClientToServerEvents {
  "room:preview": (payload: In<typeof roomPreviewRequestSchema>, ack: Ack<RoomPreview>) => void;
  "room:create": (payload: In<typeof createRoomRequestSchema>, ack: Ack<SessionGrant>) => void;
  "room:join": (payload: In<typeof joinRoomRequestSchema>, ack: Ack<SessionGrant>) => void;
  "room:resume": (payload: In<typeof resumeRoomRequestSchema>, ack: Ack<SessionGrant>) => void;
  "room:leave": (payload: In<typeof emptyRequestSchema>, ack: Ack<null>) => void;
  "room:mode:change": (payload: In<typeof modeChangeRequestSchema>, ack: Ack<null>) => void;
  "room:settings:update": (payload: In<typeof settingsUpdateRequestSchema>, ack: Ack<null>) => void;
  "room:owner:transfer": (payload: In<typeof ownerTransferRequestSchema>, ack: Ack<null>) => void;
  "room:lock": (payload: In<typeof lockRequestSchema>, ack: Ack<null>) => void;
  "session:refresh": (
    payload: In<typeof emptyRequestSchema>,
    ack: Ack<SessionRefreshResponse>,
  ) => void;
  /** From somebody's own client: a code that lets their browser extension act for them. */
  "pairing:create": (payload: In<typeof emptyRequestSchema>, ack: Ack<PairingCode>) => void;
  /** From the extension: takes part as whoever made the code. */
  "pairing:redeem": (
    payload: In<typeof pairingRedeemRequestSchema>,
    ack: Ack<SessionGrant>,
  ) => void;
  /** From either side: disconnects the extension. The person stays in the room. */
  "pairing:end": (payload: In<typeof emptyRequestSchema>, ack: Ack<null>) => void;
  "clock:ping": (payload: In<typeof clockPingRequestSchema>, ack: Ack<ClockPingResponse>) => void;

  "participant:update": (
    payload: In<typeof participantUpdateRequestSchema>,
    ack: Ack<null>,
  ) => void;
  "participant:remove": (
    payload: In<typeof participantRemoveRequestSchema>,
    ack: Ack<null>,
  ) => void;

  "netflix:media:change": (
    payload: In<typeof mediaChangeRequestSchema>,
    ack: Ack<PlaybackCommandResult>,
  ) => void;
  "netflix:play": (payload: In<typeof playRequestSchema>, ack: Ack<PlaybackCommandResult>) => void;
  "netflix:pause": (
    payload: In<typeof pauseRequestSchema>,
    ack: Ack<PlaybackCommandResult>,
  ) => void;
  "netflix:seek": (payload: In<typeof seekRequestSchema>, ack: Ack<PlaybackCommandResult>) => void;
  "netflix:rate:change": (
    payload: In<typeof rateChangeRequestSchema>,
    ack: Ack<PlaybackCommandResult>,
  ) => void;
  "netflix:buffering:start": (payload: In<typeof bufferingRequestSchema>, ack: Ack<null>) => void;
  "netflix:buffering:end": (payload: In<typeof bufferingRequestSchema>, ack: Ack<null>) => void;
  "netflix:ready": (payload: In<typeof playbackReadyRequestSchema>, ack: Ack<null>) => void;
  "netflix:sync:request": (
    payload: In<typeof syncRequestSchema>,
    ack: Ack<PlaybackCommandResult>,
  ) => void;

  "screen:start": (payload: In<typeof screenStartRequestSchema>, ack: Ack<ScreenState>) => void;
  "screen:stop": (payload: In<typeof screenStopRequestSchema>, ack: Ack<null>) => void;
  "screen:presenter:change": (
    payload: In<typeof presenterChangeRequestSchema>,
    ack: Ack<null>,
  ) => void;
  "screen:quality:update": (
    payload: In<typeof screenQualityUpdateRequestSchema>,
    ack: Ack<ScreenState>,
  ) => void;

  "call:join": (payload: In<typeof callMediaRequestSchema>, ack: Ack<CallState>) => void;
  "call:leave": (payload: In<typeof emptyRequestSchema>, ack: Ack<null>) => void;
  "call:media:update": (payload: In<typeof callMediaRequestSchema>, ack: Ack<null>) => void;
  /** Credentials for the call's LiveKit room, while the call runs on LiveKit (members only). */
  "call:livekit:token": (payload: In<typeof emptyRequestSchema>, ack: Ack<LiveKitAccess>) => void;

  "chat:send": (payload: In<typeof chatSendRequestSchema>, ack: Ack<ChatMessage>) => void;
  "chat:history": (payload: In<typeof emptyRequestSchema>, ack: Ack<ChatHistoryResponse>) => void;

  "webrtc:ice-servers": (
    payload: In<typeof emptyRequestSchema>,
    ack: Ack<IceServersResponse>,
  ) => void;
  "webrtc:offer": (payload: OfferRequest, ack: Ack<null>) => void;
  "webrtc:answer": (payload: AnswerRequest, ack: Ack<null>) => void;
  "webrtc:ice-candidate": (payload: IceCandidateRequest, ack: Ack<null>) => void;
  "call:quality": (payload: CallQualityRequest, ack: Ack<null>) => void;
  "webrtc:restart": (payload: RestartRequest, ack: Ack<null>) => void;
  "webrtc:disconnect": (payload: DisconnectRequest, ack: Ack<null>) => void;
}

export type ParticipantLeaveReason = "left" | "timeout" | "removed";

/** Events emitted by the server and handled by clients. */
export interface ServerToClientEvents {
  "room:state": (state: RoomState) => void;
  "room:error": (error: AppErrorShape) => void;

  "participant:joined": (payload: { participant: Participant }) => void;
  "participant:left": (payload: {
    participantId: string;
    displayName: string;
    reason: ParticipantLeaveReason;
  }) => void;
  "participant:updated": (payload: { participant: Participant }) => void;
  "participant:disconnected": (payload: { participantId: string }) => void;
  "participant:reconnected": (payload: { participantId: string }) => void;
  "participant:ready": (payload: {
    participantId: string;
    playback: ParticipantPlaybackStatus;
  }) => void;

  "netflix:state": (payload: { state: PlaybackState; origin: PlaybackOrigin | null }) => void;
  "netflix:sync:response": (payload: { state: PlaybackState; requestedBy: string }) => void;
  "netflix:buffering:start": (payload: { participantId: string }) => void;
  "netflix:buffering:end": (payload: { participantId: string }) => void;

  "screen:state": (payload: { screen: ScreenState }) => void;
  "screen:presenter:change": (payload: {
    fromParticipantId: string | null;
    toParticipantId: string;
  }) => void;

  "call:state": (payload: { call: CallState }) => void;

  "chat:message": (payload: { message: ChatMessage }) => void;

  "webrtc:offer": (payload: OfferMessage) => void;
  "webrtc:answer": (payload: AnswerMessage) => void;
  "webrtc:ice-candidate": (payload: IceCandidateMessage) => void;
  "call:quality": (payload: CallQualityMessage) => void;
  "webrtc:restart": (payload: RestartMessage) => void;
  "webrtc:disconnect": (payload: DisconnectMessage) => void;
}

/** Handshake `auth` payload sent with every Socket.IO connection. */
export interface HandshakeAuth {
  protocolVersion: number;
}
