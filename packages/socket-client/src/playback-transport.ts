import { AppError, type ErrorCode, type PlaybackReadyRequest } from "@together/shared";
import type {
  CommandOutcome,
  PlaybackCommand,
  SyncController,
  SyncTransport,
} from "@together/shared/sync-controller";
import type { TogetherClient } from "./client";

/** Sends a playback command over the socket and normalises the outcome. */
export async function sendPlaybackCommand(
  client: TogetherClient,
  command: PlaybackCommand,
): Promise<CommandOutcome> {
  try {
    const { commandId, baseRevision } = command;
    let result;
    switch (command.type) {
      case "play":
        result = await client.request("netflix:play", {
          commandId,
          baseRevision,
          positionSeconds: command.positionSeconds,
        });
        break;
      case "pause":
        result = await client.request("netflix:pause", {
          commandId,
          baseRevision,
          positionSeconds: command.positionSeconds,
        });
        break;
      case "seek":
        result = await client.request("netflix:seek", {
          commandId,
          baseRevision,
          positionSeconds: command.positionSeconds,
        });
        break;
      case "rate":
        result = await client.request("netflix:rate:change", {
          commandId,
          baseRevision,
          playbackRate: command.playbackRate,
        });
        break;
      case "media":
        result = await client.request("netflix:media:change", {
          commandId,
          baseRevision,
          mediaId: command.mediaId,
          title: command.title,
          positionSeconds: command.positionSeconds,
          playing: command.playing,
        });
        break;
    }
    return { ok: true, state: result.state };
  } catch (error) {
    const code: ErrorCode = error instanceof AppError ? error.code : "INTERNAL_ERROR";
    // The latest authoritative state arrives via broadcasts and is tracked by the client.
    return { ok: false, code, state: client.room?.playback ?? null };
  }
}

/** SyncTransport backed directly by a TogetherClient (web app harness, extension host). */
export function createSocketSyncTransport(client: TogetherClient): SyncTransport {
  return {
    sendCommand: (command) => sendPlaybackCommand(client, command),
    reportStatus: (status: PlaybackReadyRequest) => {
      if (!client.socket.connected || !client.session) return;
      void client.request("netflix:ready", status).catch(() => undefined);
    },
    reportBuffering: (buffering, mediaId) => {
      if (!client.socket.connected || !client.session) return;
      void client
        .request(buffering ? "netflix:buffering:start" : "netflix:buffering:end", { mediaId })
        .catch(() => undefined);
    },
    serverNow: () => client.serverNow(),
  };
}

/**
 * Feeds a SyncController with the room's authoritative playback state from a TogetherClient:
 * broadcasts, resync requests, full snapshots (after reconnecting) and room settings.
 */
export function bindSyncController(
  client: TogetherClient,
  controller: Pick<SyncController, "applyRemoteState" | "forceResync" | "setAutoSync">,
): () => void {
  const offs = [
    client.onServer("netflix:state", ({ state, origin }) =>
      controller.applyRemoteState(state, { commandId: origin?.commandId ?? null }),
    ),
    client.onServer("netflix:sync:response", ({ state }) => controller.forceResync(state)),
    client.on("room", (room) => {
      if (!room) return;
      controller.setAutoSync(room.settings.autoSync);
      controller.applyRemoteState(room.playback);
    }),
  ];
  if (client.room) {
    controller.setAutoSync(client.room.settings.autoSync);
    controller.applyRemoteState(client.room.playback);
  }
  return () => offs.forEach((off) => off());
}

/** Whether this client's participant may control playback under the room's settings. */
export function canControlPlayback(client: TogetherClient): boolean {
  const room = client.room;
  if (!room || !client.participantId) return false;
  return !room.settings.hostOnlyControls || room.ownerId === client.participantId;
}
