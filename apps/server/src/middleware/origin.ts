import type { ServerConfig } from "../config/env";

export type OriginDecision = { allowed: true } | { allowed: false; reason: string };

/** Validates the Origin header of Socket.IO handshakes against the configured allowlist. */
export function checkOrigin(origin: string | undefined, config: ServerConfig): OriginDecision {
  if (!origin) {
    return config.allowMissingOrigin
      ? { allowed: true }
      : { allowed: false, reason: "missing origin" };
  }
  const normalized = origin.replace(/\/+$/, "");
  if (config.allowedOrigins.includes(normalized)) return { allowed: true };
  if (isExtensionOrigin(normalized, config)) return { allowed: true };
  return { allowed: false, reason: "origin not allowed" };
}

function isExtensionOrigin(normalized: string, config: ServerConfig): boolean {
  if (config.allowedExtensionOrigins.includes(normalized)) return true;
  return config.allowAnyExtensionOrigin && /^chrome-extension:\/\/[a-p]{32}$/.test(normalized);
}

/** Pairing codes are for the extension: a web page cannot use one, not even Vibe's own. */
export function mayRedeemPairing(origin: string | undefined, config: ServerConfig): boolean {
  if (!origin) return config.allowMissingOrigin;
  return isExtensionOrigin(origin.replace(/\/+$/, ""), config);
}

/**
 * Client IP for per-IP rate limits. Behind a trusted reverse proxy (TRUST_PROXY=true) this is
 * the right-most X-Forwarded-For entry: the address the proxy itself saw. Entries to its left
 * come from the client and can be forged. Assumes exactly one proxy hop.
 */
export function clientIp(
  forwarded: string | string[] | undefined,
  remoteAddress: string,
  trustProxy: boolean,
): string {
  if (!trustProxy || forwarded === undefined) return remoteAddress;
  const header = Array.isArray(forwarded) ? forwarded.join(",") : forwarded;
  const entries = header
    .split(",")
    .map((entry) => entry.trim())
    .filter(Boolean);
  return entries[entries.length - 1] ?? remoteAddress;
}
