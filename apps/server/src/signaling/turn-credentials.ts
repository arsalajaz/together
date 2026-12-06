import { createHmac } from "node:crypto";
import type { IceServerConfig, IceServersResponse } from "@together/shared";
import type { ServerConfig } from "../config/env";

export interface TurnCredentials {
  username: string;
  credential: string;
  expiresAt: number;
}

/**
 * Time-limited TURN credentials using the TURN REST API scheme supported by Coturn's
 * `use-auth-secret` / `static-auth-secret`:
 *   username   = "<unix expiry>:<participant id>"
 *   credential = base64(HMAC-SHA1(shared secret, username))
 */
export function createTurnCredentials(
  sharedSecret: string,
  participantId: string,
  ttlSeconds: number,
  nowMs: number,
): TurnCredentials {
  const expiryUnix = Math.floor(nowMs / 1000) + ttlSeconds;
  const username = `${expiryUnix}:${participantId}`;
  const credential = createHmac("sha1", sharedSecret).update(username).digest("base64");
  return { username, credential, expiresAt: expiryUnix * 1000 };
}

export function buildIceServers(
  config: ServerConfig["ice"],
  participantId: string,
  nowMs: number,
): IceServersResponse {
  const iceServers: IceServerConfig[] = [];
  if (config.stunUrls.length > 0) iceServers.push({ urls: config.stunUrls });
  let expiresAt: number | null = null;
  if (config.turnUrls.length > 0 && config.turnSharedSecret) {
    const creds = createTurnCredentials(
      config.turnSharedSecret,
      participantId,
      config.turnCredentialTtlSeconds,
      nowMs,
    );
    iceServers.push({
      urls: config.turnUrls,
      username: creds.username,
      credential: creds.credential,
    });
    expiresAt = creds.expiresAt;
  }
  return { iceServers, expiresAt };
}
