# Architecture

Vibe has four parts: the **web app**, the **browser extension**, the **signaling server**, and an optional **TURN relay**. An optional **LiveKit server** carries calls of three or more. Media never touches the signaling server. Screen shares and calls of two flow peer to peer (or through TURN); larger calls go through LiveKit when it is configured; Netflix video flows straight from Netflix to each participant.

```text
            ┌────────────────────── Browser A ───────────────────────┐
            │  Web app (Next.js)          Extension (Chrome MV3)     │
            │  room UI, screen share,  ←→ bridge content script      │
            │  viewer, settings           background worker          │
            │                             offscreen session host     │
            │                             Netflix content scripts    │
            └───────┬──────────────────────────────┬─────────────────┘
       Socket.IO    │                              │  Socket.IO (client kind "extension")
       (web)        ▼                              ▼
            ┌──────────────────────────────────────────────┐
            │ Signaling server (Fastify + Socket.IO)       │
            │ rooms · sessions · playback authority ·      │
            │ signaling relay · TURN credentials ·         │
            │ LiveKit access · chat (memory only)          │
            └──────────────────────────────────────────────┘
                    ▲                              ▲
            ┌───────┴──── Browser B ───────────────┴──────┐
            │ (same structure; the extension is optional  │
            │  for screen-share viewers)                  │
            └─────────────────────────────────────────────┘

   WebRTC media:   presenter ══════════════► each viewer   (direct, or relayed by coturn)
   Call media:     each member ◄════════════► each other member (mesh, same transport)
                   or, from 3 members: each member ◄══► LiveKit server (SFU, optional)
   Netflix video:  netflix.com ────────────► each participant's own browser
```

In production, the web app and the signaling server run in one container behind one origin: the web app proxies `/socket.io` to the server, which is not exposed on its own ([DEPLOYMENT.md](DEPLOYMENT.md), [DECISIONS.md, D26](DECISIONS.md#d26-one-container-one-origin-for-the-web-app-and-the-signaling-server)). In development they run as two processes on ports 3000 and 4000.

## Packages

| Package               | Responsibility                                                                                                                                                                                                          | Used by              |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| `@vibe/shared`        | Zod schemas for every payload, socket event typings, error codes, quality presets, the extension↔web protocol, and the platform-independent **sync engine** (`SyncController`, clock sync, drift policy, HTML5 adapter) | everything           |
| `@vibe/socket-client` | Typed Socket.IO client: requests with acknowledgements and timeouts, session resume, token refresh, clock pings, playback transport                                                                                     | web, extension       |
| `@vibe/webrtc`        | Display capture, `PeerSession` (perfect negotiation), `PresenterSession` / `ViewerSession`, `CallSession` (call mesh, and LiveKit through `SfuLink`), quality and codec control, `getStats` parsing                     | web, extension       |
| `@vibe/ui`            | shadcn/ui components and design tokens (Tailwind CSS v4, oklch colors, dark-first)                                                                                                                                      | web, extension popup |
| `apps/server`         | Room service, authorization, playback authority, signaling relay, LiveKit access, chat, rate limits                                                                                                                     | —                    |
| `apps/web`            | Landing page, room page, screen sharing and viewing, Netflix mode panel, settings, `/harness`                                                                                                                           | —                    |
| `apps/extension`      | Popup, background worker, offscreen session host, Netflix and bridge content scripts                                                                                                                                    | —                    |

Workspace packages are consumed as TypeScript source. Next.js uses `transpilePackages` for them, WXT/Vite bundles them, and the server is bundled into one file by tsup.

## Rooms, participants and sessions

- **Room id:** 128 random bits, base64url (22 characters). The id is the invitation; there is no listing or discovery.
- **Participant:** a person in a room. It has a display name, a join time and per-participant playback status. It can have **one web client and one extension client** connected at the same time. Both are the same participant, which lets the extension sync Netflix on behalf of the person using the web app.
- **Session token:** `v1.<claims>.<HMAC-SHA256>`. The claims are room, participant, a per-participant nonce and expiry. Tokens are short-lived (default 4 h) and refreshed by the client at about one third of their remaining lifetime. Removing a participant rotates their nonce, so their tokens are revoked immediately.
- **Joining:** `room:join` (with a name) creates a participant. `room:resume` (with a token) reconnects as an existing participant. The web app resumes in this order:
  1. this tab's token (`sessionStorage`, replacing any old connection of that tab);
  2. the browser's token (`localStorage`, _exclusive_: it fails if another tab is already this participant, and the new tab then joins as someone new);
  3. a token held by the extension.
     Only if all of these fail does it ask for a name. Before asking, it calls `room:preview` for the invitation page: the host's name, how many people are there, the mode, and whether the room is locked, full, sharing or in a call. A closed, locked or full room is reported straight away instead of after typing a name. The preview changes nothing on the server and uses the per-IP join rate limit.
- **Disconnects** are temporary. A disconnected participant keeps their place for `PARTICIPANT_RECONNECT_GRACE_SECONDS` (default 300 s), but only while someone else is still connected. Their call seat is kept for `CALL_RECONNECT_GRACE_SECONDS` (default 20 s). An empty room is deleted after `ROOM_EXPIRATION_MINUTES` (default 30).
- **Ownership:** the creator owns the room. The owner can transfer ownership; it passes automatically to the longest-present participant when the owner leaves for good. Only the owner changes room settings, locks the room or removes people. With _host-only controls_ on, only the owner controls playback and the viewing mode.

Room state is authoritative on the server. Each change bumps the room `revision` and broadcasts `room:state`. Fine-grained events (`netflix:state`, `screen:state`, `call:state`, `participant:*`) let clients react without diffing.

Storage sits behind the `RoomRepository` interface. The current implementation is in memory: **rooms are lost when the server restarts**, and **the server must run as a single instance** (see [DECISIONS.md](DECISIONS.md)).

## Socket protocol

Every client-to-server event carries a payload validated by Zod and returns an acknowledgement `{ ok: true, data } | { ok: false, error: { code, message } }`. The full list is in `packages/shared/src/events.ts`:

- `room:create/join/resume/leave/preview`, `room:mode:change`, `room:settings:update`, `room:owner:transfer`, `room:lock`, `session:refresh`, `clock:ping`
- `participant:update/remove`
- `pairing:create/redeem/end` (the desktop app and its browser extension)
- `netflix:media:change/play/pause/seek/rate:change/buffering:start/buffering:end/ready/sync:request`
- `screen:start/stop/presenter:change/quality:update`
- `call:join/leave/media:update`, `call:livekit:token`
- `chat:send/history`
- `webrtc:ice-servers/offer/answer/ice-candidate/restart/disconnect` (screen shares and calls)

Server-to-client events: `room:state`, `participant:*`, `netflix:state`, `screen:state`, `call:state`, `chat:message`, the `webrtc:*` relays, and a few notices (see the same file).

The server applies per-socket token buckets (general, signaling, clock, status and chat categories) and per-IP limits (connections, joins, room creation). It also caps payload size and checks the `Origin` header during the handshake.

## Playback synchronization

```text
 player events ──► SyncController ──commands──► server (authority) ──netflix:state──► every SyncController ──► player
                    ▲   │                         revision + commandId                │
                    │   └── status (ready, drift, buffering) ─────────────────────────┘
                    └── clock offset (NTP-style ping/pong)
```

- **Authoritative state** (`PlaybackState`): media id and URL, title, position, playing, rate, `updatedAt` (server clock), `revision`, `updatedBy`, `commandId`, and a buffering hold.
- **Commands** carry `baseRevision`. The server rejects stale ones (`STALE_REVISION`), drops duplicate `commandId`s, bumps the revision and broadcasts the new state with its origin.
- **Expected position** = `position + (serverNow − updatedAt) × rate` while playing. `serverNow` comes from a clock-offset estimate: the median offset of the lowest-RTT samples.
- **Feedback prevention:** the controller compares player events with the authoritative state. It also records an "expectation" for every action it performs itself (seek, play, pause, rate), so the events those actions cause are never sent back as commands. A short settle window after a player loads ignores spurious initialization events.
- **Drift policy** (configurable thresholds): under 250 ms do nothing. From 250 ms to 1 s, correct gradually with playback rate 0.95 or 1.05, with hysteresis; on players without reliable rate control, use a controlled seek after the drift persists. Above 1 s, seek. When the media id differs, navigate to the room's title. A seek limiter with exponential back-off prevents oscillation.
- **Buffering:** a participant buffering for more than 1.5 s reports it. With _wait for buffering_ on, the server pauses everyone (`hold`) and resumes when nobody is buffering, or after 30 s at most.

The same `SyncController` runs in the Netflix content script and in the web app's `/harness` page, which uses a local HTML5 media element. That is how the engine is tested end to end without Netflix.

## Screen sharing

A one-to-many mesh: the presenter keeps one `RTCPeerConnection` per viewer, and the server only relays signaling. Details are in [WEBRTC.md](WEBRTC.md).

- The web app captures with `getDisplayMedia` (tab, window or screen). The extension captures the current tab with `chrome.tabCapture`, inside the offscreen document.
- A screen session (`sessionId`) belongs to one presenter client. Signaling is accepted only between that presenter and the room's other participants. Each peer pair also has a `connectionId`, so a reloaded viewer gets a fresh connection.
- If the presenter disconnects, the session survives for `PRESENTER_RECONNECT_GRACE_SECONDS` (default 20 s).

## Calls

A full mesh between call members, on peer connections separate from screen sharing's, or a LiveKit room from three members. Details are in [CALLS.md](CALLS.md).

- The call runs alongside either viewing mode. Only web clients join it; it holds at most 8 people.
- The call has its own `sessionId`. The server relays its signaling only between the web clients of two members.
- In each pair, the member with the smaller participant id offers, which mirrors presenter and viewer.
- With LiveKit configured, the server sets the call's `transport` to `livekit` once it has three members, and back to `mesh` 15 s after it drops below three. It signs short-lived LiveKit tokens for members (`call:livekit:token`) and removes people from the LiveKit room when they leave the call. Clients switch make before break: a person's media moves to the new transport once it is flowing there.

## Chat

A plain text chat per room, kept **in the server's memory only**: no database, no logs, gone when the room is deleted or the server restarts.

- `chat:send` (`{ text }`, 1–500 characters on one line, no control or bidirectional-override characters) stores the message with the sender's id and current display name, and broadcasts `chat:message` to the room. `chat:history` returns the stored messages to someone who joins or reconnects.
- The room keeps its last 100 messages. Messages are not part of `room:state` and do not bump its revision.
- Sending has its own rate limit (a burst of 10, then one a second). Only participants of the room can send or read; the extension never shows the chat.

## Extension

```text
 popup (UI only) ──┐                                  ┌── offscreen document = session host
 bridge content ───┼──► background service worker ────┤   VibeClient (socket, kind "extension")
 script (web app)  │    router · offscreen lifecycle  │   tab capture + PresenterSession
 Netflix content ──┘    tabCapture stream ids         │   local audio playback (AudioContext)
 script (isolated)      storage.session metadata      └──
        │
        └── page-world script (seek through Netflix's player, feature-detected)
```

- The **offscreen document** owns the long-lived state: the room socket, tab capture and peer connections. Closing the popup changes nothing, and service-worker suspension does not drop the room.
- The **background worker** only routes validated messages, creates the offscreen document on demand, obtains tab-capture stream ids, and keeps the minimum metadata needed to recover (room id, session token, Netflix tab id, sharing tab id) in `chrome.storage.session`. That storage is memory-only and not readable by content scripts.
- The **bridge content script** runs only on the configured web-app origin. It carries `window.postMessage` traffic between the page and the extension (`ping`, `session:handoff`, `session:get`, `session:clear`, `netflix:open`) and pushes extension status to the page.
- With the **desktop app** there is no page to hand over a session. The app shows a one-time code from the server, and the popup exchanges it for a session of the same participant (`pairing:create`, `pairing:redeem`). From then on everything above works the same, except that web pages see a paired extension as not connected and cannot give it another room.
- The **Netflix content script** runs the `SyncController` with the `NetflixAdapter`, but only while the room is in Netflix mode and the tab is the room's Netflix tab. A small **page-world script** performs seeks through Netflix's own player object, because setting `currentTime` directly breaks Netflix's player.

Every message crossing a context boundary is validated with Zod (`apps/extension/lib/messages.ts`, `packages/shared/src/extension-protocol.ts`).

## Web app

- Next.js App Router. Pages are server-rendered per request (`connection()`) so that runtime configuration and per-request CSP nonces work with one Docker image across environments.
- Client state is split into Zustand stores: connection, room metadata, participants, playback, screen, peers, call, chat, diagnostics, extension status, and preferences. Only preferences are persisted (`localStorage`). Media streams and peer connections live only in memory.
- Transport and synchronization logic lives in `services/` and the shared packages. Components only render and call services.
