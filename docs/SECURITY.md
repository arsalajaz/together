# Security and privacy

Together is designed for small private groups on a self-hosted server. This page covers what data exists, where it goes, what the code enforces, and what risks remain.

## Data handled

| Data                                                                  | Where it lives                                                                                                                                             | How long                                                                                        |
| --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| Room id (the invitation)                                              | Server memory; the invitation URL                                                                                                                          | Until the room expires (30 min after the last person leaves, by default) or the server restarts |
| Display names                                                         | Server memory; the participants' browsers                                                                                                                  | Same as the room                                                                                |
| Room settings, playback state, Netflix title id and title text        | Server memory                                                                                                                                              | Same as the room                                                                                |
| Session tokens                                                        | Server: only the per-participant nonce (memory). Browser: `sessionStorage` and `localStorage` (web app), `chrome.storage.session` (extension, memory only) | Tokens expire after 4 h by default; the web app prunes expired entries                          |
| Preferences (theme, diagnostics, quality, display name, call devices) | The browser's `localStorage`; the extension's `chrome.storage.local`                                                                                       | Until cleared                                                                                   |
| Signaling (SDP, ICE candidates)                                       | Relayed by the server, never stored                                                                                                                        | Not retained                                                                                    |
| Media (screen, tab audio, camera, microphone, Netflix video)          | Never on the server                                                                                                                                        | —                                                                                               |

There are **no accounts, no database, no analytics, no telemetry, no third-party scripts and no cookies**. The server keeps everything in memory, so a restart erases it all.

## What Together never does

- **Never proxies or records media.** WebRTC media flows peer to peer or through your own TURN server; Netflix video flows from Netflix to each participant.
- **Never captures silently.** Screen capture always goes through the browser's picker after a click. Extension tab capture only starts from a click in the popup, and Chrome shows its sharing indicator.
- **Never uses the microphone or camera without a click.** They are requested only when you click _Call_ / _Join_ (or turn one on during a call), and the camera is released whenever it is off. The web app's `Permissions-Policy` allows `camera` and `microphone` for its own origin only (`camera=(self)`, `microphone=(self)`). See [CALLS.md](CALLS.md#privacy).
- **Never touches Netflix credentials, cookies, profiles or network traffic.** The extension only reads the player's `<video>` state, the `/watch/<id>` URL and the title overlay. It does not attempt to circumvent DRM.
- **Never runs remote code in the extension.** Everything is bundled at build time, with no `eval` and no CDN scripts.

## Network address exposure (important)

Peer-to-peer WebRTC needs participants to exchange **ICE candidates, which contain IP addresses**. Anyone who joins a room and connects to a screen share can, with browser developer tools, see the public IP address of the presenter (and the presenter can see the viewers'). In a call, every member can see every other member's address. This is inherent to peer-to-peer media.

- Together **never displays** addresses. The UI, statistics and diagnostics show only the candidate _type_ (direct or relayed). SDP and candidates are redacted from server logs.
- Only participants admitted to the room receive signaling. The server relays it only between the current presenter and other members of the same room, or between members of the room's call.
- Treat invitations accordingly: share them only with people you trust with your IP address.
- A TURN relay hides addresses from peers only if clients are forced to relay (`iceTransportPolicy: "relay"`). Together does not force this, because it would add latency and load on your TURN server; see [DECISIONS.md](DECISIONS.md).

## TURN relay metadata

When a connection is relayed, the TURN server operator (you, if self-hosted) can see:

- participants' IP addresses and ports;
- when connections start and stop, and how much data flows.

The TURN username contains an expiry time and the room-scoped participant id; neither is personal data. **Media stays end-to-end encrypted** (DTLS-SRTP): the relay cannot decrypt it.

## Server

### Rooms and invitations

- Room ids are 128 random bits (`crypto.randomBytes`), base64url-encoded. There is no room listing, search or discovery; the id _is_ the invitation.
- Room URLs are kept private:
  - The web app sends `Referrer-Policy: no-referrer`, so room URLs never leak through the `Referer` header.
  - `robots.txt` disallows `/room/` and `/harness`.
  - Server logs show only the first 4 characters of room ids.
- The owner can lock a room (no new joins), set a participant limit (2–16, capped by `ROOM_PARTICIPANT_LIMIT`), and remove participants. Removal revokes their session immediately, because their token nonce is rotated.

### Sessions

- **Tokens** are `v1.<claims>.<HMAC-SHA256>`. The claims are room id, participant id, a nonce and an expiry. Tokens are verified with a constant-time comparison.
- **Signing key:** `SESSION_SECRET`. The server refuses to start in production without one of at least 32 characters. In development a random key is generated per start.
- **Revocation:** tokens are bound to a nonce held in server memory, so removing a participant or restarting the server invalidates their tokens.
- **Lifetime:** tokens are short-lived (default 4 h), and clients refresh them while connected.
- **Extension handoff:** the extension receives the web app's token only through the bridge content script, which runs only on the configured web origin. It is then kept in `chrome.storage.session` (memory only, not readable by content scripts).

### Authorization

Every socket event checks the caller's membership, and these roles:

| Action                                                                      | Who                                                                                                                                                                                    |
| --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Change settings, lock, remove, transfer ownership, end someone else's share | Owner                                                                                                                                                                                  |
| Playback commands and mode changes                                          | Anyone, or only the owner when _host-only controls_ is on                                                                                                                              |
| Start a share                                                               | Any member, when nobody else is presenting                                                                                                                                             |
| Join a call, mute, camera                                                   | Any member's web client (at most 8 in a call)                                                                                                                                          |
| Signaling                                                                   | Only between the current presenter client and other members of the same room, for the current session and connection id; or between the web clients of two members of the current call |

### Input validation and limits

- **Validation:** every payload is validated with Zod schemas from `@together/shared`; unknown or malformed payloads are rejected with an error code.
- **Display names:** trimmed, 1–32 characters. Control characters and bidirectional-override characters are rejected.
- **Message size:** Socket.IO messages are capped at 96 KB, HTTP bodies at 16 KB, SDP at 48,000 characters, ICE candidates at 2,048.
- **Rate limits:**
  - Per socket (token buckets): general events, signaling, clock pings and status reports.
  - Per IP: connections, joins (invitation previews count as joins) and room creation (`apps/server/src/middleware/rate-limiter.ts`).
  - `MAX_ROOMS` bounds memory use.
- **Origin check:** the Socket.IO handshake checks the `Origin` header against `ALLOWED_ORIGINS` and `ALLOWED_EXTENSION_ORIGINS`. Requests with no `Origin` are refused in production unless `ALLOW_MISSING_ORIGIN=true`. CORS allows only those origins, without credentials.
- **Behind a proxy:** with `TRUST_PROXY=true`, the client IP is the right-most `X-Forwarded-For` entry, so clients cannot spoof it past a single trusted proxy (see [DEPLOYMENT.md](DEPLOYMENT.md#2-configuration)).

### HTTP

The server only serves `/health`, `/ready` and the Socket.IO endpoint. Responses carry helmet's security headers with a `default-src 'none'` CSP.

### Logging

- Logs are structured JSON (pino).
- Redacted paths: `authorization`, `cookie`, `set-cookie`, the WebSocket key, and any `sessionToken`, `token`, `credential`, `secret`, `sdp` or `candidate` field.
- Room and participant ids are shortened.
- Client IP addresses and ports are redacted (including Fastify's request log and `X-Forwarded-For`).
- Payload contents are not logged.

## Web app

- **Content Security Policy**, generated per request:
  - scripts: `'self'` plus a nonce and `'strict-dynamic'` (no `unsafe-eval` in production), and `'wasm-unsafe-eval'`, which lets WebAssembly compile (RNNoise for call noise reduction) but does not allow `eval()` of JavaScript;
  - `connect-src`: only the app and the configured socket server;
  - `object-src 'none'`, `frame-ancestors 'none'`, `base-uri 'self'`, `form-action 'self'`;
  - `upgrade-insecure-requests` when served over HTTPS.

  `style-src` allows `'unsafe-inline'` for style attributes used by UI primitives (see [DECISIONS.md](DECISIONS.md)).

- **Other headers:** `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, and `Permissions-Policy` (display capture, fullscreen, picture-in-picture, autoplay, camera and microphone for the app itself; geolocation and payment disabled).
- **No secrets in the bundle:** the browser receives only `PUBLIC_WEB_URL` and `PUBLIC_SOCKET_URL`.
- **Extension messages** from `window.postMessage` are accepted only from the same window and origin, and are validated with Zod.
- The `/harness` test page returns 404 in production unless `ENABLE_TEST_HARNESS=true`.

## Extension

### Permissions

| Permission                                  | Why                                                                                                                           |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `storage`                                   | Session metadata (`chrome.storage.session`, memory only) and the display name (`chrome.storage.local`)                        |
| `offscreen`                                 | A hidden document that holds the room connection, tab capture and WebRTC, so they survive popup closing and worker suspension |
| `tabCapture`                                | Share the current tab, only after a click in the popup                                                                        |
| `activeTab`                                 | Grants tab capture for the tab where the popup was opened; no standing access to other tabs                                   |
| Host `https://www.netflix.com/*`            | The Netflix content scripts (player sync only)                                                                                |
| Content script on the configured web origin | The web-app bridge; injected only there, never on other sites                                                                 |

No `tabs`, `scripting`, `webRequest`, `cookies`, `history` or `<all_urls>` permissions are requested.

### Message handling

- Every message between the popup, background worker, offscreen document and content scripts is wrapped in an envelope and validated with Zod (`apps/extension/lib/messages.ts`).
- Bridge requests are accepted only when the sender's origin is exactly the configured web origin.
- Only the room's current Netflix tab can send playback commands.
- The page-world Netflix script exchanges JSON strings with the isolated script and validates them. It only calls the player's `seek`, and it feature-detects that player.
- Navigation only goes to well-formed `https://www.netflix.com/watch/<id>` URLs.

## Known risks and limitations

- **Invitation links are bearer secrets.** Anyone with the link can join until the room is locked or full. Lock the room once everyone is in. Before joining, the link also shows its holder the host's display name, how many people are in the room and what it is doing (`room:preview`), even when the room is locked or full.
- **IP addresses are visible to peers** during screen sharing and calls (see above).
- **Single instance, in memory.** A server restart ends all rooms, which is not a data-loss risk but can disrupt sessions.
- **Display names are not authenticated.** Anyone can choose any name; the owner can remove impostors.
- **Self-hosting responsibilities:** you are responsible for TLS, keeping images updated, protecting `SESSION_SECRET` and `TURN_SHARED_SECRET`, and firewalling coturn as described in [DEPLOYMENT.md](DEPLOYMENT.md).
- **Unverified pieces:** coturn configuration and real Netflix pages have not been exercised in this repository's automated tests; the Docker image was tested by hand only (see [TESTING.md](TESTING.md)).
- **Single container:** the signaling server listens only on `127.0.0.1` inside the container and is reached through the web app's `/socket.io` rewrite; its `/health` and `/ready` endpoints are not public. The web app process does not receive `SESSION_SECRET` or `TURN_SHARED_SECRET`.

## Reporting a vulnerability

If you find a security problem, contact the deployment's operator privately rather than opening a public issue.
