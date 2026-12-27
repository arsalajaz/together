import { createHmac, timingSafeEqual } from "node:crypto";
import { AppError, CLIENT_KINDS, type ClientKind } from "@vibe/shared";
import { z } from "zod";
import type { Clock } from "../lib/clock";

const VERSION = "v1";

const payloadSchema = z.object({
  r: z.string(), // room id
  p: z.string(), // participant id
  n: z.string(), // participant session nonce
  e: z.number().int(), // expiry, ms since epoch
  c: z.enum(CLIENT_KINDS).optional(), // the only kind of client that may use it
});

export interface SessionClaims {
  roomId: string;
  participantId: string;
  nonce: string;
  expiresAt: number;
  /** Given to a paired extension: good for that kind of client only. */
  client?: ClientKind;
}

/**
 * Short-lived HMAC-signed participant session tokens:
 *   v1.<base64url(json claims)>.<base64url(HMAC-SHA256(secret, "v1.<claims>"))>
 *
 * Tokens are bound to a per-participant nonce held in server memory, so removing a
 * participant (or a server restart) revokes every token issued for it.
 */
export class SessionTokenService {
  constructor(
    private readonly secret: string,
    private readonly ttlMs: number,
    private readonly clock: Clock,
  ) {}

  issue(claims: Omit<SessionClaims, "expiresAt">): { token: string; expiresAt: number } {
    const expiresAt = this.clock.now() + this.ttlMs;
    const body = Buffer.from(
      JSON.stringify({
        r: claims.roomId,
        p: claims.participantId,
        n: claims.nonce,
        e: expiresAt,
        c: claims.client,
      }),
    ).toString("base64url");
    const unsigned = `${VERSION}.${body}`;
    return { token: `${unsigned}.${this.sign(unsigned)}`, expiresAt };
  }

  verify(token: string): SessionClaims {
    const parts = token.split(".");
    if (parts.length !== 3 || parts[0] !== VERSION) throw new AppError("SESSION_INVALID");
    const [version, body, signature] = parts as [string, string, string];
    const expected = Buffer.from(this.sign(`${version}.${body}`));
    const actual = Buffer.from(signature);
    if (expected.length !== actual.length || !timingSafeEqual(expected, actual)) {
      throw new AppError("SESSION_INVALID");
    }
    let claims: z.infer<typeof payloadSchema>;
    try {
      claims = payloadSchema.parse(JSON.parse(Buffer.from(body, "base64url").toString("utf8")));
    } catch {
      throw new AppError("SESSION_INVALID");
    }
    if (claims.e <= this.clock.now()) throw new AppError("SESSION_EXPIRED");
    return {
      roomId: claims.r,
      participantId: claims.p,
      nonce: claims.n,
      expiresAt: claims.e,
      ...(claims.c ? { client: claims.c } : {}),
    };
  }

  private sign(data: string): string {
    return createHmac("sha256", this.secret).update(data).digest("base64url");
  }
}
