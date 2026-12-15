import { NextResponse, type NextRequest } from "next/server";
import { liveKitConnectSources, readRuntimeConfig } from "@/lib/config";

function originOf(url: string | undefined): string | null {
  if (!url) return null;
  try {
    return new URL(url).origin;
  } catch {
    return null;
  }
}

/**
 * Per-request Content Security Policy with a script nonce, plus security headers.
 * The Socket.IO server origin is read at runtime so one image works in every environment.
 */
export function proxy(request: NextRequest) {
  const nonce = Buffer.from(crypto.randomUUID()).toString("base64");
  const isDev = process.env.NODE_ENV === "development";
  const socketOrigin = originOf(readRuntimeConfig().socketUrl) ?? "http://localhost:4000";
  const socketWs = socketOrigin.replace(/^http/, "ws");
  // Calls of three or more people go through LiveKit when the server has it configured.
  const liveKit = liveKitConnectSources(process.env.LIVEKIT_URL);
  // Only force HTTPS subresources when the app itself is served over HTTPS (plain-HTTP LAN
  // deployments would otherwise break).
  const servedOverHttps = (process.env.PUBLIC_WEB_URL ?? "").startsWith("https://");

  const csp = [
    "default-src 'self'",
    // 'wasm-unsafe-eval' lets WebAssembly compile (RNNoise noise reduction in calls), not eval().
    `script-src 'self' 'nonce-${nonce}' 'strict-dynamic' 'wasm-unsafe-eval'${isDev ? " 'unsafe-eval'" : ""}`,
    // Inline style attributes are used by UI primitives (positioning, aspect ratios).
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' blob: data:",
    "font-src 'self'",
    "media-src 'self' blob:",
    [`connect-src 'self' ${socketOrigin} ${socketWs}`, ...liveKit].join(" "),
    // LiveKit's end-to-end encryption worker, bundled with the app.
    "worker-src 'self'",
    "object-src 'none'",
    "base-uri 'self'",
    "form-action 'self'",
    "frame-ancestors 'none'",
    ...(servedOverHttps ? ["upgrade-insecure-requests"] : []),
  ].join("; ");

  const requestHeaders = new Headers(request.headers);
  requestHeaders.set("x-nonce", nonce);
  requestHeaders.set("Content-Security-Policy", csp);

  const response = NextResponse.next({ request: { headers: requestHeaders } });
  response.headers.set("Content-Security-Policy", csp);
  // Room URLs are invitations: never leak them to other sites through the Referer header.
  response.headers.set("Referrer-Policy", "no-referrer");
  response.headers.set("X-Content-Type-Options", "nosniff");
  response.headers.set("X-Frame-Options", "DENY");
  response.headers.set(
    "Permissions-Policy",
    "display-capture=(self), fullscreen=(self), picture-in-picture=(self), autoplay=(self), camera=(self), microphone=(self), geolocation=(), payment=()",
  );
  return response;
}

export const config = {
  matcher: [
    {
      // socket.io: proxied to the signaling server by a rewrite (next.config.ts); not a page.
      source: "/((?!api|socket.io|_next/static|_next/image|favicon.ico|icon.svg).*)",
      missing: [
        { type: "header", key: "next-router-prefetch" },
        { type: "header", key: "purpose", value: "prefetch" },
      ],
    },
  ],
};
