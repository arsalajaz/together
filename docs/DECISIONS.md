# Decisions

Each entry records a decision, why it was made, and what it costs. Newest decisions are added at the end.

---

### D1. Monorepo with shared TypeScript source packages

**Decision:** pnpm workspaces and Turborepo. The shared packages (`shared`, `socket-client`, `webrtc`, `ui`) are consumed as TypeScript source, not prebuilt: Next.js uses `transpilePackages`, WXT/Vite bundles them, and tsup bundles the server.

**Why:** a single source of truth for schemas and the sync engine, no build ordering between packages, and instant type feedback across them.

**Cost:** every consumer needs a TypeScript-aware bundler (all of them have one).

### D2. TypeScript pinned to `~6.0`

**Decision:** `typescript` is pinned to `~6.0.3`.

**Why:** `typescript-eslint` 8.x declares support for `typescript >=4.8.4 <6.1.0`. Newer compilers would run lint against an unsupported parser version.

**Revisit:** when `typescript-eslint` widens its peer range.

### D3. One Zod schema per payload, shared by every side

**Decision:** every socket event, acknowledgement, extension message and `postMessage` payload has a Zod schema in `@vibe/shared` or `apps/extension/lib/messages.ts`. Types are inferred from the schemas.

**Why:** the server must not trust clients, and the extension must not trust web pages or other contexts. One definition prevents client and server drifting apart.

### D4. The server is authoritative for playback, with revisions and command ids

**Decision:**

- Clients send commands carrying `baseRevision` and a random `commandId`.
- The server rejects stale commands, ignores duplicates, bumps the revision and broadcasts the new state with its origin.
- Clients apply only newer revisions.

**Why:** concurrent commands (two people pressing play or seek at once) converge deterministically, and clients can recognise their own echoes without guessing.

**Alternative rejected:** peer-to-peer playback messages with last-writer-wins. That approach diverges under concurrent commands and has no recovery after reconnecting.

### D5. Feedback prevention by state comparison plus expectations, and an initialization settle window

**Decision:**

- The `SyncController` turns a player event into a command only if the player now differs from the authoritative (or optimistic) state.
- Events caused by its own actions are matched against recorded expectations.
- For 2 s after a player (re)loads, events are not treated as user actions.

**Why:** players fire many events while loading: Netflix's auto-resume and autoplay, `seeked` after setting the position. Without the settle window, a participant joining could broadcast their resume position to everyone.

**Cost:** a real user action in the first 2 s after a load is not broadcast; the next reconcile pulls the player back to the room state. The end-to-end tests wait 2.5 s for this reason.

### D6. Drift correction by rate where possible, seeks otherwise

**Decision:**

- Under 250 ms: no correction.
- 250 ms to 1 s: ±5 % playback rate with hysteresis, on players that handle rate changes well (Netflix and the HTML5 harness); players that don't get a controlled seek after the drift persists.
- Above 1 s: seek.
- A seek limiter with exponential back-off.

**Why:** seeking interrupts playback (rebuffering, audio glitches). Rate changes are almost imperceptible. The limiter prevents seek oscillation on players that report positions inaccurately.

### D7. Mesh WebRTC, no SFU

> **Amended by [D33](#d33-calls-of-three-or-more-move-to-livekit-when-it-is-configured):** calls of three or more can go through a LiveKit server. Screen sharing is still a mesh.

**Decision:** the presenter keeps one peer connection per viewer.

**Why:** the specification forbids the server from proxying media. Rooms are small (2–16), and a mesh needs no media server.

**Cost:** presenter upload grows linearly with viewers. This is documented in [WEBRTC.md](WEBRTC.md#bandwidth) and shown as an estimate in the quality picker.

### D8. Connection ids for every peer pair

**Decision:** the presenter assigns each peer connection a random `connectionId`. Signaling for any other id is ignored, and a viewer that loses its connection asks for a fresh one instead of renegotiating.

**Why:** without them, reloads and reconnections can mix candidates and answers from dead connections into new ones. The result is a connection stuck in "Connecting" that is hard to reproduce.

### D9. Participants can have one web client and one extension client

**Decision:** a participant identity can be connected through the web app and the extension at the same time. Signaling and presenting address a specific client (`{ participantId, client }`).

**Why:** Netflix sync needs the extension, but people use the room UI in the web app. Treating them as two participants would double-count people, show two entries, and make host-only and ownership confusing.

**How:** the web app hands its session token to the extension through the bridge content script (`session:handoff`), and the extension resumes as the same participant with client kind `extension`.

### D10. An offscreen document is the extension's session host

**Decision:** the extension's room socket, tab capture, peer connections and local audio playback live in an offscreen document. The MV3 service worker only routes messages and manages the offscreen document's lifecycle.

**Why:**

- MV3 service workers are suspended after about 30 s idle and cannot hold WebRTC or media streams.
- Popups close as soon as focus leaves.
- The offscreen document (reasons `USER_MEDIA` and `WEB_RTC`) survives both.

**Cost:** an extra context and message hop. Chrome may still close offscreen documents in some situations, so the background re-creates the document and resumes the session from `chrome.storage.session`.

### D11. `chrome.storage.session` for extension session metadata

**Decision:** room id, session token, Netflix tab id and sharing tab id are stored in `chrome.storage.session`.

**Why:** it is memory-only (cleared when the browser closes), not readable by content scripts by default, and survives service-worker restarts. `chrome.storage.local` would persist tokens on disk for no benefit.

### D12. The bridge content script only runs on the configured web origin

**Decision:** the content script that connects the web app and the extension is registered only for `WXT_PUBLIC_WEB_URL`'s origin. A WXT `entrypoints:resolved` hook in `wxt.config.ts` sets its match pattern. The script itself returns immediately unless `location.origin` is exactly that origin, and the background also checks the sender's origin.

In `wxt dev` only, the pattern leaves out the port (`http://localhost/*` rather than `http://localhost:3000/*`). WXT's dev reloader parses content-script patterns with a library that rejects ports, and throws `Invalid match pattern … Hostname cannot include a port` on every background start. Chrome applies a pattern without a port to every port, so the script also loads on other ports of the same host in dev, where the runtime origin check stops it. Production builds keep the exact origin, port included.

**Why:** no other website should be able to talk to the extension or obtain session tokens.

**Cost:** the extension must be built for each deployment (documented in [DEPLOYMENT.md](DEPLOYMENT.md#7-browser-extension)).

### D13. Netflix seeks go through the page's player object

**Decision:** seeks are performed by a MAIN-world content script that calls Netflix's own player API (`window.netflix…videoPlayer…seek`). That API is feature-detected and every failure is reported. Play, pause and rate use the `<video>` element.

**Why:** setting `currentTime` directly on Netflix's video element is known to break its player. The player object is only reachable from the page world.

**Cost:** it depends on an undocumented interface that may change. It is isolated in one file, and the sync status reports when it disappears. **Not yet verified on real Netflix.**

### D14. Web app: runtime configuration and per-request rendering

**Decision:**

- Pages call `connection()` and are rendered per request.
- The socket URL and the CSP are read from environment variables at runtime, not inlined at build time.

**Why:** one Docker image works for every deployment, and a fresh CSP nonce is required per request anyway.

**Cost:** no static prerendering. The pages are small, so this is negligible.

### D15. CSP allows inline styles

**Decision:** `style-src 'self' 'unsafe-inline'`; scripts use nonces with `'strict-dynamic'`.

**Why:** Radix/shadcn primitives set positioning through `style` attributes, which nonces cannot cover. Inline styles are a far smaller risk than inline scripts, which remain blocked.

### D16. In-memory rooms, single server instance

**Decision:** rooms live in a `Map` behind the synchronous `RoomRepository` interface. The server must run as exactly one instance.

**Why:**

- The product is for small private groups, and rooms are short-lived.
- No database means nothing to secure, back up or migrate.
- Playback authority needs per-room serialization, which a single process gives for free.

**Cost:** a restart ends all rooms, and no horizontal scaling. Moving to several instances would need:

- persisted rooms (a write-through Redis implementation of `RoomRepository`);
- the Socket.IO Redis adapter;
- per-room ownership through sticky sessions or a distributed lock.

### D17. Server bundled into a single file

**Decision:** tsup bundles the server and all its dependencies (`noExternal: [/.*/]`) into `dist/index.js`. A `createRequire` banner covers CommonJS dependencies. Optional native addons (`bufferutil`, `utf-8-validate`) and `pino-pretty` are left out.

**Why:** the runtime image needs no `node_modules` and no workspace links, so it is smaller and starts faster. This was verified by running the bundle in production mode with no `node_modules` present.

### D18. Web app served from Next.js standalone output

**Decision:** `output: "standalone"`. `scripts/serve-standalone.mjs` copies `.next/static` and `public` next to the standalone server and starts it. `pnpm start`, the end-to-end tests and the Docker image all run the same standalone `server.js`; the image starts it through its launcher (D26).

**Why:** `next start` does not support standalone output. Using one serving path everywhere means the tests exercise what is deployed.

### D19. STUN derived from TURN; no third-party default

**Decision:** when `STUN_URLS` is empty, the server derives `stun:` URLs from the configured `turn:` URLs. No public STUN server (for example Google's) is configured by default.

**Why:** a self-hosted, privacy-focused app shouldn't silently send participants' addresses to a third party. coturn answers STUN on the same port, so configuring TURN gives STUN for free.

**Cost:** without any TURN or STUN configuration, only same-network connections work. This is documented in `.env.example` and [DEPLOYMENT.md](DEPLOYMENT.md).

### D20. No forced TURN relay

**Decision:** `iceTransportPolicy` stays `"all"`.

**Why:** forcing relays would hide IP addresses from peers, but it adds latency, doubles bandwidth through your server, and makes the app unusable without TURN. Address exposure is documented instead ([SECURITY.md](SECURITY.md#network-address-exposure-important)).

**Revisit:** a per-room "relay only" option would be easy to add.

### D21. Per-IP rate-limit scale for tests

**Decision:** `IP_RATE_LIMIT_SCALE` (1–1000, default 1) multiplies the per-IP limits.

**Why:** the end-to-end suite runs many browsers from one IP and would otherwise hit the room-creation limit. Production keeps the default.

### D22. `participantLimit` in room state

**Decision:** the public room state includes the server's highest allowed capacity (`ROOM_PARTICIPANT_LIMIT`).

**Why:** the settings dialog offers only capacities the server will accept, instead of hard-coding a maximum that could differ from the deployment.

### D23. Web app shares "Browser tab / Window / Entire screen"; the extension shares "this tab"

_The web app's three buttons were replaced by one "Share your screen" that leaves the choice to the browser's picker ([D32](#d32-vibe-a-living-room-not-a-meeting-room))._

**Decision:** the web app uses `getDisplayMedia` with a surface hint and the browser's picker. The extension shares the current tab directly through `chrome.tabCapture`.

**Why:**

- `getDisplayMedia` works without the extension and covers windows and screens.
- `tabCapture` gives the one-click "share this tab" flow from the popup, and keeps working with the popup closed.
- Capturing the Vibe tab itself is excluded (`selfBrowserSurface: "exclude"`) to avoid a feedback loop.

### D24. Client IP from the right-most `X-Forwarded-For` entry

**Decision:** with `TRUST_PROXY=true`, the client IP used for per-IP limits is the last `X-Forwarded-For` entry.

**Why:** reverse proxies such as nginx (`$proxy_add_x_forwarded_for`) append to whatever header the client sent, so the left-most entry can be forged to bypass rate limits. The right-most entry was written by the trusted proxy.

**Cost:** this assumes exactly one proxy hop. Behind a CDN plus a proxy, the limits apply per CDN edge address. This is documented in [DEPLOYMENT.md](DEPLOYMENT.md#2-configuration).

### D25. Out of scope, deliberately

> **Amended by [D27](#d27-audio-and-video-calls-as-a-peer-to-peer-mesh-beside-screen-sharing):** voice and webcams were added later as calls. **Amended by [D34](#d34-a-plain-text-chat-kept-only-in-the-servers-memory):** a plain text chat was added later.

Chat, accounts, public rooms, analytics, recording, downloads, other streaming services and native apps are excluded by the specification. Voice and webcams were excluded too until D27.

### D26. One container, one origin for the web app and the signaling server

**Decision:**

- A single Docker image (`infrastructure/docker/Dockerfile`) contains the Next.js standalone server and the server bundle. A small launcher (`infrastructure/docker/start.mjs`) starts both, forwards `SIGTERM`/`SIGINT`, and exits with an error if either process stops, so the platform restarts the container.
- Only the web app's port is published. The signaling server listens on `127.0.0.1:4000` inside the container.
- The web app proxies `/socket.io` to it with a Next.js rewrite (`apps/web/next.config.ts`). Next.js forwards WebSocket upgrades on rewrites to external URLs, so no extra proxy process is needed.
- Clients request `/socket.io?…` without the trailing slash (`addTrailingSlash: false` in `@vibe/socket-client`). Next.js answers `/socket.io/` with a 308 redirect, which a WebSocket upgrade cannot follow. The server accepts both forms, so tests and older clients that send the slash still connect directly.
- In production the web app's socket URL defaults to `PUBLIC_WEB_URL`, so a deployment needs no `PUBLIC_SOCKET_URL`.

**Why:**

- One CapRover app, one domain, one certificate and one deployment instead of two. CapRover and most PaaS hosts route a single HTTP port per app, which rules out two ports in one container.
- Same-origin sockets need no CORS, and the server's default allowed origin (the web origin) already matches.
- The server's `/health` and `/ready` (room counts) are no longer reachable from the internet.
- Next.js's proxy does not add an `X-Forwarded-For` entry, so the right-most entry is still the one written by the outer reverse proxy, and D24 holds unchanged. This was verified against the running container.

**Cost:**

- **Every deployment restarts the signaling server and ends all active rooms**, even one that only changes the web app. Before, the web app could be redeployed on its own.
- A crash of either process restarts both.
- Running the container without a reverse proxy makes every socket appear to come from `127.0.0.1`, so all users share the per-IP limits.
- Same-origin `GET` requests carry no `Origin` header, so Socket.IO's HTTP long-polling handshake would be rejected in production. This does not matter today: clients use WebSocket, which always sends `Origin`, and Socket.IO does not fall back to polling unless `tryAllTransports` is set. Enabling polling would need an origin check that accepts `Sec-Fetch-Site: same-origin`.

**Revisit:** if rooms must survive deployments, split the server back out (D16 lists what several instances would need).

### D27. Audio and video calls as a peer-to-peer mesh beside screen sharing

> **Amended by [D33](#d33-calls-of-three-or-more-move-to-livekit-when-it-is-configured):** with LiveKit configured, calls of three or more move to it.

**Decision:**

- Every room has one call, independent of the viewing mode. Members connect in a full mesh: one peer connection per pair, sending microphone and camera both ways. At most 8 members.
- Call connections are separate from screen-sharing connections, even between the same two people.
- Calls reuse the `webrtc:*` signaling events, the connection ids of D8 and `PeerSession`. The call has its own `sessionId`; the server relays call signaling only between the web clients of call members.
- In each pair, the member with the smaller participant id offers and owns the connection id; the other answers and asks for a fresh connection when needed.
- Both media lines exist from the start, so mute, camera and device changes only replace tracks.
- Only the web client joins calls; the extension never does.
- Details: [CALLS.md](CALLS.md).

**Why:**

- The specification forbids the server from handling media (D7). Calls are wanted for small private groups, where a mesh needs no media server and no new infrastructure. The existing STUN/TURN setup covers calls too.
- Separate connections keep the two features independent: a share can start, stop, change codec or renegotiate without touching anyone's call, and the reverse. Reusing the share's connections would couple their directions, codecs and lifecycles.
- Reusing the signaling path keeps one set of validation, size limits, rate limits and log redaction, and an already proven recovery model.
- A deterministic offerer per pair means a single connection id owner, as with presenter and viewer, so stale messages can never mix into a new connection.

**Cost:**

- Each member's upload and encoder work grows with the call size. The camera bitrate and resolution step down as the call grows, and the call is capped at 8.
- Two connections between two people in a call while one of them shares.
- Peers see each other's IP addresses, as with screen sharing.
- The extension cannot hold a call: a participant using only the extension (no web app tab) cannot join.
- Supersedes the "no microphone or camera" stance of D25: `Permissions-Policy` now allows both for the app's own origin, and they are requested only after a click.

**Alternatives rejected:** an SFU (needs a media server, conflicts with D7; the LiveKit experiment is kept on a separate branch); sharing connections with screen sharing (see Why).

### D28. Call seats survive short disconnects; reloads give them up

**Decision:** when a call member's web client disconnects, the server keeps their seat for `CALL_RECONNECT_GRACE_SECONDS` (default 20 s). The client reclaims it with `call:join` after reconnecting. A page that goes away sends `call:leave`; a reloaded page that finds its participant still seated without a local call leaves for it.

**Why:** peer connections often survive a short signaling outage. Removing the member at once would make everyone tear down working media and reconnect. A reload, on the other hand, has lost its media and must not rejoin without a click, so it should not hold a seat (others would see a frozen tile until the grace ends).

**Cost:** after a real network loss the others may see a _Reconnecting_ tile for up to the grace period.

### D29. Call layouts are a personal view, resolved by one pure function

**Decision:**

- Each person arranges the call for their own screen: layout (_Auto_, _Spotlight_, _Grid_), the strip's side and size, their own video (floating, a tile or hidden) and the floating tile's corner are browser preferences. A pin (who is shown big) lasts for the call. Nothing about layouts goes to the server.
- One pure function, `resolveCallLayout()` (`apps/web/lib/call-layout.ts`), turns the call's members, the room's content, these choices and the last speaker into the main item, the strip and the floating tile. Components only draw its result.
- _Auto_ follows the common pattern: content big while there is some, FaceTime's view for two people, a grid from three.
- Full screen applies to the whole call stage, never to a single video, so a chosen layout survives full screen. The shared screen's own full-screen control does the same while in a call.
- The pop-out window uses Document Picture-in-Picture, with React rendering into it through a portal.

**Why:**

- What one person wants big (a friend's face, the shared screen) says nothing about what the others want. Keeping layouts local needs no new events, no server state and no permission rules.
- A pure function makes every rule testable without a browser and keeps the many combinations (pins, content, call size, self view) consistent.
- Native video picture-in-picture shows a single video; a call needs several, and controls. Document Picture-in-Picture can show the real call UI on top of a Netflix tab.

**Cost:**

- Nobody can spotlight someone for everyone, as Meet or Zoom hosts can.
- The pop-out window works in Chrome and Edge only.
- Notifications are not visible while the stage is in full screen.

**Alternatives rejected:** synced layouts or a host spotlight (needs server state and moderation rules for a small private group); full screen of individual tiles (loses the layout and the controls).

### D30. Background noise reduction with RNNoise in an AudioWorklet, on by default

**Decision:**

- _Reduce background noise_ runs RNNoise (`@sapphi-red/web-noise-suppressor`, WebAssembly) in an AudioWorklet between the microphone and the peer connections. The peers receive its output track; mute, the self view and device ids keep using the captured track.
- It is on by default and remembered per browser. The browser's own noise suppression stays on underneath, so turning RNNoise on or off never recaptures the microphone.
- The call starts with the plain microphone and switches once RNNoise has loaded. Any failure sends the plain microphone and turns the option off.
- The CSP adds `'wasm-unsafe-eval'`.

**Why:**

- The browser's noise suppression handles steady noise only; sudden sounds (typing, dogs, dishes) are what people notice in calls. Meet, Zoom and Discord all clean the voice by default.
- RNNoise is small (about 150 kB), free (BSD) and fast enough to run on the audio thread, where background tabs do not slow it down. In the end-to-end test it lowers steady noise by more than 30 dB while a tone passes.
- Keeping the browser's suppression avoids recapturing the microphone on every toggle (a gap in the sound, and no suppression at all if RNNoise then failed).
- Its fixed delay of about 25 ms is well below what people notice as sound lagging the picture; receivers still sync voice and camera as before.

**Cost:**

- Two suppressors in a row may sound slightly more processed than RNNoise alone; not yet compared with real microphones ([TESTING.md](TESTING.md#calls)).
- About 220 kB more to download when a call starts, and a little CPU on the audio thread.
- `'wasm-unsafe-eval'` widens the CSP to compiling WebAssembly (not JavaScript `eval()`).
- It does not remove other voices or the show playing from your speakers.

**Alternatives rejected:** DeepFilterNet or GTCRN (better on some noise, heavier and newer in the browser); Krisp (commercial SDK); turning the browser's suppression off while RNNoise runs (needs a new capture per toggle; can be revisited after listening tests).

### D31. A warm, plain-language interface that asks before it surprises

**Decision:**

- A cosy "movie night" look: warm light and dark themes, a serif display face (Fraunces) with a rounded sans (Figtree), self-hosted through `next/font`. The extension's popup picks up the same colours through `@vibe/ui`.
- Plain words instead of technical ones in the main flow (bitrate, codecs, drift and connection statistics move behind _Settings → Advanced → Show connection details_). Screen-sharing quality is three choices (_Data saver_, _Sharp_, _Best_) with the detailed controls one click away.
- The invitation page shows who invited you and what the room is doing (`room:preview`), and reports a closed, locked or full room before asking for a name.
- Calls start in a lobby with a camera preview, a microphone meter and device pickers. The camera is off by default; the microphone is on.
- Actions that affect other people ask first: leaving while sharing or in a call, and switching modes while sharing. The mode tabs only switch on a click or Enter, never on focus.
- Arrivals and departures appear as a small notice under the header that fades away. Toasts are kept for things you might act on: a call starting, an invitation to share.

**Why:** people new to watch parties should not meet jargon, a cold technical look or surprises that affect the whole room. Most of these choices follow what people already know from FaceTime, Meet and Discord.

**Cost:** `room:preview` tells anyone with the link the host's display name and the room's size and activity before they join ([SECURITY.md](SECURITY.md#known-risks-and-limitations)). The lobby adds one step before a call. The two fonts add about 140 kB to the first visit (cached afterwards).

### D32. Vibe: a living room, not a meeting room

**Decision:** the app is renamed from Together to Vibe (product name, `@vibe/*` packages, `VibeClient`, storage keys, the extension's name, the Docker image and the TURN realm default), and the interface moves from D31's "movie night" look to a calmer one modelled on FaceTime, SharePlay and Apple TV:

- **Look.** System type (SF Pro on Apple devices, a self-hosted Inter elsewhere), one soft-blue accent (`#007AFF`, `#0A84FF` in dark), tonal surfaces instead of borders, translucent "glass" for anything that floats over content, 12 to 20 px corners and 200 to 300 ms transitions. The light theme is a warm off-white (`#FAF6F4`) rather than `#F5F5F7`, so the living-room illustration fades into the page without a seam; the dark theme is a neutral charcoal (`#101012`). The theme follows the device until someone picks one. Secondary text is `#6E6E73` in light mode, one step darker than Apple's `#86868B`, to meet WCAG AA on this background.
- **The room while nothing is on** is the illustration, a personal greeting ("Better together. Sarah is here. Let’s watch something.") and two actions: _Share your screen_ and _Watch Netflix_. What to share is left to the browser's own picker (opened on the tab pane, where sound works best), which replaces D23's three buttons; sound is on and quality automatic, both under a collapsed _Settings_.
- **People** are faces in the header that open a small floating panel ("In this room"), instead of a permanent sidebar. It starts open on wide screens while nothing is on, and closed on phones and while watching or in a call.
- **Controls** live in a floating dock: people, then the microphone and camera (which open the call lobby; "Join Sarah" while a call is going on), then back 10 s, play or pause, and forward 10 s for the whole room in Netflix mode. In a call the call's controls are the dock. Switching between screen sharing and Netflix is the _Watch Netflix_ card, or the More menu while something is on.
- **Watching.** Once something is shared, or the call starts, the illustration goes and the header and dock fade out after 3 seconds without pointer movement. They stay clickable and focusable while faded, and come back on any movement.
- **Words.** "What are we watching?", "Video quality", "Watch Netflix", "Leave room", "Join Sarah", rooms named after the people in them ("Arsal & Sarah’s room").

**Why:** the previous interface read as a technical control panel: tabs, windows, screens, sound and quality all had to be decided before anything could be watched, and a sidebar took a fifth of the screen to list two people. A watch party is about spending time with someone; the room should feel like a place, with one obvious thing to do.

**Cost:**

- Saved preferences move from `together:preferences` to `vibe:preferences` (read once from the old key, then moved). Room sessions saved under `together:session:` are not carried over: someone in a room during the upgrade is asked for their name again.
- The page-to-extension message sources changed (`vibe:page`, `vibe:extension`), so the web app and the extension must be updated together: an extension built before the rename doesn't talk to the renamed web app.
- The deploy workflow pushes `ghcr.io/<owner>/<repo>/vibe` instead of `.../together`: a new package on GitHub, private by default, that CapRover must be able to pull.
- Choosing a window or the whole screen now happens in the browser's picker rather than in the app.

### D33. Calls of three or more move to LiveKit when it is configured

**Decision:**

- A call stays a peer-to-peer mesh (D27) while it has two members. When a LiveKit server is configured (`LIVEKIT_URL`, `LIVEKIT_API_KEY`, `LIVEKIT_API_SECRET`), the server moves the call to it as soon as a third member joins (`transport: "livekit"` in the call state), and back to the mesh once the call has had fewer than three members for 15 s. Without LiveKit nothing changes.
- The whole call switches at once; clients switch each person's media **make before break**: the old route is closed only once that person's media flows on the new one.
- The Vibe server signs the LiveKit tokens itself (HS256 JWT, 2 minutes, camera and microphone only, one LiveKit room per call session, named after the session id) and removes people from the LiveKit room when they leave the call. It calls LiveKit's Twirp API directly instead of using `livekit-server-sdk`.
- Optional end-to-end encryption (`LIVEKIT_E2EE`) with a random key per call, sent only to members with their access.
- The web app loads `livekit-client` only when a call first moves to LiveKit.
- Details: [CALLS.md](CALLS.md#calls-of-three-or-more-livekit).

**Why:**

- In a mesh every member uploads and encodes their camera once per other member. From three people that costs more upload and CPU than many home connections and laptops have, and the camera has to step down to compensate. An SFU makes each member's cost constant: one upload, however big the call.
- Two people gain nothing from an SFU: the mesh is one connection, with lower latency and no third party. Keeping small calls peer to peer keeps D7's "media never leaves the participants" for the common case.
- The 15 s delay before going back avoids switching twice when someone reloads or drops out briefly.
- Signing tokens and removing participants are two small HTTP/JWT operations; doing them by hand avoids a dependency with its own JWT library and protobuf client, and keeps the secret's handling in one short file.
- Make before break means nobody loses sound or picture while the call switches.

**Cost:**

- A third party, whoever runs the LiveKit server, receives everyone's media and IP address in calls of three or more, and can see and hear them unless E2EE is on ([SECURITY.md](SECURITY.md#calls-on-livekit)). This is a deliberate exception to D7's "the server never handles media", opted into by configuring LiveKit.
- Two transports to keep working, plus the switch between them, in `CallSession`.
- About 630 kB more JavaScript (before compression) downloaded the first time a call moves to LiveKit.
- A removed member's token stays valid for at most 2 minutes. They are removed from the LiveKit room at once, but could rejoin it with the same token within that window.
- The LiveKit end-to-end test needs a real LiveKit server, so it is skipped unless `LIVEKIT_*` is set.

**Alternatives rejected:** an SFU for every call, including calls of two (higher latency and a third party for no gain); a self-hosted SFU required by Vibe's own image (heavier deployment; LiveKit stays optional and either cloud or self-hosted); deciding the transport on each client (members could disagree); break before make (a gap in sound and picture on every switch).

### D34. A plain text chat, kept only in the server's memory

**Decision:** each room has a text chat. Messages (one line, at most 500 characters) are stored in the room's in-memory record, the last 100 per room, and sent to everyone in the room. They are never written to disk or logged, and disappear when the room is deleted or the server restarts. Someone who joins or reconnects gets the stored history. There are no reactions, edits, deletions, attachments, link previews or private messages.

**Why:** people watching together want to say something without unmuting or joining a call. Keeping it in memory matches the rest of the room state (D16) and keeps Vibe free of any stored user content.

**Cost:** a restart loses the chat with the rooms. The server operator could still read messages in memory while the room exists. Messages carry the sender's display name at the time they were sent. The extension does not show the chat.

### D35. A native desktop app beside the web app, with GPUI, wgpu and libwebrtc

**Decision:** `apps/desktop` is a native client for macOS and Windows in Rust: [GPUI](https://github.com/zed-industries/gpui) for the interface, wgpu for the video, the `libwebrtc` bindings of the LiveKit Rust SDK for media, and a small Socket.IO client of its own. It speaks the existing protocol as `client: "web"`. At first it covered rooms of two with sharing, a call and chat; what it does today is in [DESKTOP.md](DESKTOP.md). Measurements and what is still unproven are there too.

**Why:** the [brief](DESKTOP-MVP.md) asks for a native client that works with the existing rooms and with people in a browser. These parts are published releases (three of the WebRTC crates with small changes, D36), they ran the whole path from capture to picture in tests here, and `libwebrtc` is the engine that Chrome uses, so both clients negotiate alike.

**Cost:** a second client that has to follow every change of the protocol, in a second language and with its own CI. On Windows, GPUI cannot show a GPU texture, so the picture takes a detour through memory; whether that is fast enough has to be measured on a Windows computer.

**Alternatives rejected:** `rust_socketio` (a lost acknowledgement never times out, and a refused handshake looks like a connection); a fork or patches of GPUI (excluded by the brief). **Open:** Iced's shader primitive, to be compared if the detour is too slow on Windows.

### D36. The desktop app talks to LiveKit with the official SDK, on the app's own engine

**Decision:** calls of three or more (D33) work in the desktop app through the `livekit` crate. Three crates of that SDK (`webrtc-sys`, `libwebrtc`, `livekit`) are kept as changed copies in `apps/desktop/vendor`, pinned to one release, with every difference marked `Vibe:` and listed in the [README](../apps/desktop/vendor/README.md) there. The change to `livekit` lets a room use a peer connection factory that already exists.

**Why:**

- LiveKit's protocol has reconnection, simulcast, layer selection and frame encryption. A second implementation of it would have to follow every server release, and encryption is the last thing to write twice.
- Left alone, the SDK makes an engine per process with its own microphone and speakers. While a call moves, both ways are open for a moment. Two engines would mean two microphones, an echo cancellation that knows only half of what is played, and no noise filter on one of them.

**Cost:** an update of the SDK means applying the changes again; the README has the commands. The app grows by the SDK's own client and its protobuf types.

**Alternatives rejected:** the SDK unchanged, for the reasons above; writing the protocol by hand; making the desktop app always connect directly, which would leave it alone in a call that the server has moved.

### D37. The desktop app connects the extension with a code

**Decision:** Netflix stays in the browser, and the extension joins the room as the desktop app's second client (D9). The app shows a code of eight characters from the server; the person types it into the extension's popup, and the server gives the extension a session of the same participant that is good only for the role `extension`. Either side can end it. While it lasts, web pages cannot use the extension or see that room.

**Why:**

- Netflix needs a browser with its content protection and the person's own sign-in. A player inside the app would need a protected browser engine, and the person's password a second time.
- The bridge of D12 needs a page of the web app. A page that joined the room to hand its session over would be a second person, and would end the app's own connection if it used the app's session.
- With a code, nothing secret is in an address, on disk or on the clipboard longer than its five minutes. The server already knows both sides, so nothing on the computer has to listen for a browser.

**Cost:** three more socket events, a claim in the token, and a code to type once per room and browser start. The same connection shares a single browser tab, which an app cannot capture by itself. A production server has to list the extension in `ALLOWED_EXTENSION_ORIGINS`, and the extension has to be built for the same server.

**Alternatives rejected:** a link that opens the browser with the session in it (it would stay in the history); Chrome's native messaging (it needs an installer that registers a program with every browser, and there is no installer); a small web server in the app (every page and program on the computer can reach it).

### D38. The desktop app updates itself, from signed releases on GitHub

**Decision:** a tag builds a disk image for macOS and an installer (NSIS, per person) for Windows and drafts a release on GitHub. Installed apps read `latest.json` of the newest published release, get the file for their system while nobody is in a room, and put it in place when somebody quits them. The list is signed with an Ed25519 key of our own. The code is the crate `vibe-update`; the steps are in [DESKTOP.md](DESKTOP.md#releasing).

**Why:**

- With a signature of our own, neither GitHub, a stolen account nor the network can give people another program, and it works without a certificate from Apple or Microsoft, which cost money and are about the system's warnings.
- The version and the checksums are what is signed, not only the files. Otherwise an old release with known problems could be offered as a new one.
- Vibe's own server restarts with every deployment, which ends all rooms, and would have to carry every download.
- Everything it needs was in the app already: `reqwest` and `semver` from the LiveKit client, `aws-lc-rs` from TLS.

**Cost:** whoever loses the private key has to ask everybody to install by hand. GitHub sees the network addresses of the apps that look for updates; this can be turned off in the settings. Without a certificate, macOS asks for its permissions again after every update.

**Alternatives rejected:** Sparkle and WinSparkle (two frameworks, one of them to be loaded by an app that is a single program today); Velopack and `cargo-packager` (a tool and a format of their own for what is a few hundred lines here); an MSI (made for administrators); Vibe's own server, for the reason above.
