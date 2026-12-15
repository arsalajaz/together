import type { LoggerOptions } from "pino";

/**
 * Structured logging options. Secrets, session tokens, TURN and LiveKit credentials, signaling
 * payloads, chat messages and client network addresses never reach the log output.
 */
export function loggerOptions(level: string, pretty: boolean): LoggerOptions {
  return {
    level,
    redact: {
      paths: [
        // Client network addresses (Fastify's default request serializer includes them).
        "req.remoteAddress",
        "req.remotePort",
        "req.headers['x-forwarded-for']",
        "req.headers['x-real-ip']",
        "req.headers.authorization",
        "req.headers.cookie",
        "req.headers['sec-websocket-key']",
        "res.headers['set-cookie']",
        "*.sessionToken",
        "*.token",
        "*.credential",
        "*.secret",
        "*.apiSecret",
        "*.e2eeKey",
        "*.text",
        "*.sdp",
        "*.candidate",
      ],
      censor: "[redacted]",
    },
    ...(pretty
      ? {
          transport: {
            target: "pino-pretty",
            options: { translateTime: "HH:MM:ss.l", ignore: "pid,hostname" },
          },
        }
      : {}),
  };
}

/** Room ids double as invitation secrets: log only a short, non-reversible prefix. */
export function redactId(id: string | null | undefined): string {
  if (!id) return "-";
  return `${id.slice(0, 4)}…`;
}
