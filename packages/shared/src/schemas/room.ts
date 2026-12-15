import { z } from "zod";
import { LIMITS } from "../constants";
import { qualitySettingsSchema } from "../quality";
import {
  clientKindSchema,
  displayNameSchema,
  participantIdSchema,
  roomIdSchema,
  sessionIdSchema,
  timestampSchema,
  viewingModeSchema,
} from "./common";
import { participantPlaybackStatusSchema, playbackStateSchema } from "./playback";

export const PARTICIPANT_STATUSES = ["connected", "disconnected"] as const;
export type ParticipantStatus = (typeof PARTICIPANT_STATUSES)[number];

/** Public participant information. Never contains network addresses or session secrets. */
export const participantSchema = z.object({
  id: participantIdSchema,
  displayName: displayNameSchema,
  status: z.enum(PARTICIPANT_STATUSES),
  /** Client kinds currently connected for this participant (web app, extension). */
  clients: z.array(clientKindSchema),
  joinedAt: timestampSchema,
  disconnectedAt: timestampSchema.nullable(),
  playback: participantPlaybackStatusSchema,
});

export type Participant = z.infer<typeof participantSchema>;

export const roomSettingsSchema = z.object({
  maxParticipants: z.number().int().min(2).max(LIMITS.participantsHardMax),
  locked: z.boolean(),
  /** Only the owner may control playback and change the viewing mode. */
  hostOnlyControls: z.boolean(),
  /** Pause everyone while a participant is buffering. */
  syncBuffering: z.boolean(),
  /** Automatically correct playback drift. */
  autoSync: z.boolean(),
});

export type RoomSettings = z.infer<typeof roomSettingsSchema>;

/** Fields a room owner may change through `room:settings:update`. */
export const roomSettingsPatchSchema = roomSettingsSchema
  .pick({ maxParticipants: true, hostOnlyControls: true, syncBuffering: true, autoSync: true })
  .partial()
  .strict();

export type RoomSettingsPatch = z.infer<typeof roomSettingsPatchSchema>;

export const CAPTURE_SOURCES = ["tab", "window", "screen", "unknown"] as const;
export const captureSourceSchema = z.enum(CAPTURE_SOURCES);
export type CaptureSource = z.infer<typeof captureSourceSchema>;

export const screenStateSchema = z.object({
  status: z.enum(["idle", "live"]),
  sessionId: sessionIdSchema.nullable(),
  presenterId: participantIdSchema.nullable(),
  presenterClient: clientKindSchema.nullable(),
  source: captureSourceSchema.nullable(),
  audio: z.boolean(),
  quality: qualitySettingsSchema.nullable(),
  startedAt: timestampSchema.nullable(),
  /** Participant the previous presenter handed presenting privileges to. */
  invitedPresenterId: participantIdSchema.nullable(),
});

export type ScreenState = z.infer<typeof screenStateSchema>;

export const IDLE_SCREEN_STATE: ScreenState = {
  status: "idle",
  sessionId: null,
  presenterId: null,
  presenterClient: null,
  source: null,
  audio: false,
  quality: null,
  startedAt: null,
  invitedPresenterId: null,
};

/** One person in the room's audio/video call (always through their web client). */
export const callMemberSchema = z.object({
  participantId: participantIdSchema,
  /** Microphone on (unmuted). */
  audio: z.boolean(),
  /** Camera on. */
  video: z.boolean(),
  joinedAt: timestampSchema,
});

export type CallMember = z.infer<typeof callMemberSchema>;

/**
 * How call media travels. `mesh`: peer to peer, every member to every other member. `livekit`:
 * through the LiveKit SFU, used from `CALL_SFU_MIN_MEMBERS` members when the server has LiveKit.
 */
export const CALL_TRANSPORTS = ["mesh", "livekit"] as const;
export const callTransportSchema = z.enum(CALL_TRANSPORTS);
export type CallTransport = z.infer<typeof callTransportSchema>;

/**
 * The room's call. It runs alongside either viewing mode. `sessionId` scopes the call's WebRTC
 * signaling (like a screen-sharing session's) and is null while nobody is in the call.
 */
export const callStateSchema = z.object({
  sessionId: sessionIdSchema.nullable(),
  /** In the order they joined. */
  members: z.array(callMemberSchema).max(LIMITS.callMembersMax),
  startedAt: timestampSchema.nullable(),
  /** Decided by the server from the call's size; every member follows it. */
  transport: callTransportSchema,
});

export type CallState = z.infer<typeof callStateSchema>;

export const IDLE_CALL_STATE: CallState = {
  sessionId: null,
  members: [],
  startedAt: null,
  transport: "mesh",
};

/**
 * What a call member needs to connect to the call's LiveKit room (`call:livekit:token`). Issued
 * only to members of the current call, only while it runs on LiveKit.
 */
export const liveKitAccessSchema = z.object({
  /** The LiveKit server's WebSocket URL. */
  url: z.string(),
  /** Short-lived access token for this call's LiveKit room, as this participant. */
  token: z.string(),
  /**
   * Shared key for end-to-end encryption, the same for every member of this call, or null when
   * the server does not use it (`LIVEKIT_E2EE`).
   */
  e2eeKey: z.string().nullable(),
});

export type LiveKitAccess = z.infer<typeof liveKitAccessSchema>;

export const roomStateSchema = z.object({
  id: roomIdSchema,
  ownerId: participantIdSchema.nullable(),
  mode: viewingModeSchema,
  participants: z.array(participantSchema),
  screen: screenStateSchema,
  call: callStateSchema,
  playback: playbackStateSchema,
  settings: roomSettingsSchema,
  /** Highest `maxParticipants` this server accepts. */
  participantLimit: z.number().int().min(2).max(LIMITS.participantsHardMax),
  createdAt: timestampSchema,
  /** Set while no participant is connected: the room is deleted at this time. */
  expiresAt: timestampSchema.nullable(),
  revision: z.number().int().nonnegative(),
  /** Server clock at the time the snapshot was produced. */
  serverTime: timestampSchema,
});

export type RoomState = z.infer<typeof roomStateSchema>;

export const sessionGrantSchema = z.object({
  roomId: roomIdSchema,
  participantId: participantIdSchema,
  sessionToken: z.string(),
  sessionExpiresAt: timestampSchema,
  state: roomStateSchema,
});

export type SessionGrant = z.infer<typeof sessionGrantSchema>;

/**
 * What an invitation page may show before someone joins: enough to say whose room it is and
 * whether there is space, and nothing that identifies the other participants.
 */
export const roomPreviewSchema = z.object({
  /** The owner's display name (null while the room has no owner). */
  hostName: z.string().nullable(),
  /** Participants holding a place: connected, or still within their reconnect grace. */
  participantCount: z.number().int().nonnegative(),
  maxParticipants: z.number().int().min(2),
  mode: viewingModeSchema,
  locked: z.boolean(),
  full: z.boolean(),
  /** A screen share is live. */
  sharing: z.boolean(),
  /** People in the room's call. */
  inCall: z.number().int().nonnegative(),
});

export type RoomPreview = z.infer<typeof roomPreviewSchema>;
