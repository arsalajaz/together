# Progress

Status of each development phase from the specification ([SPEC.md §17](SPEC.md)), followed by the MVP acceptance criteria (§18).

**Legend:**

- **Done:** implemented, with the automated tests listed.
- **Done, unverified:** implemented, but it needs manual or external verification that has not happened yet.
- **Not done:** not implemented.

## Latest verification run (2026-12-07)

| Check                                                                        | Result                                                                                                                          |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `pnpm lint` (ESLint, 7 packages)                                             | ✅ pass                                                                                                                         |
| `pnpm typecheck` (strict TypeScript, 7 packages)                             | ✅ pass                                                                                                                         |
| `pnpm test` (Vitest)                                                         | ✅ 197 passed: server 87, shared 43, extension 16, webrtc 17, web 34                                                            |
| `pnpm build` (server bundle, Next.js standalone, extension)                  | ✅ pass                                                                                                                         |
| `pnpm format:check` (Prettier)                                               | ✅ pass                                                                                                                         |
| Playwright end-to-end (production web build, real server, Chromium)          | ✅ 45 passed: landing 8, room 11, screen sharing 7, sync 3, calls 9, responsive 3, extension 4                                  |
| Docker image, `linux/arm64`: the same Playwright suite against the container | ⚠️ not re-run since calls were added. Earlier run: 29 passed; `linux/amd64` (emulated): health check and socket smoke test pass |
| Real Netflix, TURN across networks, real desktop capture and audio, CapRover | ⛔ **not run**; see the [manual checklist](TESTING.md#manual-test-checklist)                                                    |

---

## Phase 1: Project foundation (done)

**Functionality**

- pnpm and Turborepo monorepo:
  - apps: `web` (Next.js 16 App Router), `extension` (WXT, MV3), `server` (Fastify 5 + Socket.IO 4.8);
  - packages: `shared`, `socket-client`, `webrtc`, `ui`.
- Tooling:
  - Strict TypeScript (`noUncheckedIndexedAccess`, `verbatimModuleSyntax`), ESLint with `no-explicit-any`, Prettier (width 100).
  - Root scripts: `dev`, `dev:extension`, `build`, `lint`, `typecheck`, `test`, `test:e2e`, `check`, `format`.
- Design system in `@vibe/ui`:
  - shadcn/ui components on Radix, with Tailwind CSS v4 tokens (oklch, dark-first, light theme) and Lucide icons;
  - shared by the web app and the extension popup.

**Decisions:** D1, D2 ([DECISIONS.md](DECISIONS.md)).

**Limitations:** none specific.

## Phase 2: Rooms and communication (done)

**Functionality**

- **Room creation and invitations:** 128-bit room ids; the invitation link is the room URL. Invalid, missing and locked rooms show clear errors.
- **Participants:**
  - display names, connection status (connected, reconnecting, disconnected), and owner badge;
  - ownership transfer (manual, and automatic when the owner leaves);
  - kicking, locking, and a configurable capacity (2–16, capped by the server).
- **Protocol:** a typed Socket.IO protocol with Zod validation, acknowledgements and error codes for every event, per-socket and per-IP rate limits, and an `Origin` allowlist.
- **Sessions:** HMAC-signed tokens bound to a revocable per-participant nonce, refreshed while connected.
- **Reconnection:**
  - resuming by tab, by browser or through the extension;
  - reconnect grace (300 s by default) and empty-room expiry (30 min).
- **Room interface:** header, participant list, invitation dialog, settings, and leave.

**Files:** `apps/server/src/**`, `packages/shared/src/{schemas,events.ts,errors.ts}`, `packages/socket-client/src/**`, `apps/web/{app,components/room,services,stores}`.

**Tests:**

- server `room-service.test.ts` (40), `integration.test.ts` (16), `security.test.ts` (19);
- shared `schemas.test.ts` (11);
- end-to-end `room.spec.ts` (8) and `landing.spec.ts` (6).

**Decisions:** D3, D4, D9, D16, D21, D22, D24.

**Limitations:** rooms live in memory, on a single instance (D16).

## Phase 3: WebRTC screen sharing (done)

**Functionality**

- **Capture:** `getDisplayMedia` for tab, window or screen, with audio where the platform supports it. The audio track has voice processing off and is stereo.
- **Connections:** signaling relayed and scoped by the server. One-to-many mesh with perfect negotiation and connection ids.
- **Viewer:** remote playback with an autoplay fallback (unmuted, then muted with an unmute prompt, then click to play).
- **Controls:** volume and mute, fullscreen, picture-in-picture, theater mode, and keyboard shortcuts.
- **Stopping:** from the UI, from the browser's own bar, or by the owner.
- **Statistics:** overlay with resolution, frame rate, bitrate, codec, loss, jitter, RTT, and direct vs relayed. Addresses are never shown.

**Files:** `packages/webrtc/src/**`, `apps/web/services/screen-share-service.ts`, `apps/web/components/room/{screen-stage,share-picker,presenter-view,stream-viewer,quality-picker,connection-indicator}.tsx`.

**Tests:**

- webrtc `webrtc.test.ts` (11);
- end-to-end `screen-share.spec.ts` (6). With Chrome's synthetic capture, it asserts that **real decoded frames**, a resolution and a bitrate reach the viewer.

**Decisions:** D7, D8, D23.

**Limitations:** real desktop capture and system audio have not been verified by hand. Glass-to-glass latency has not been measured; the tests only show that media arrives within about a second of clicking share on localhost.

## Phase 4: Streaming quality and reliability (done; TURN unverified)

**Functionality**

- **Quality presets** from 480p30 to 4K60. Choices for priority (balanced, motion, clarity), a bitrate cap, and the codec (auto with hardware-aware ranking, H.264, VP8, VP9, AV1). All of them change live.
- **Adaptive behavior:** encoder parameters are derived from the real capture size, with degradation preferences and content hints. The audio sender has high priority.
- **Recovery:**
  - ICE restart, with up to 5 automatic attempts;
  - a viewer watchdog requests fresh connections when stuck;
  - a manual Retry button;
  - a presenter reconnect grace of 20 s.
- **TURN:**
  - time-limited TURN REST credentials;
  - STUN derived from TURN;
  - a hardened coturn configuration.
- **Presenter switching:** _Invite to present_.
- **Mobile:** viewer layout works on small screens; the side panel becomes a sheet.

**Tests:**

- webrtc unit tests (encoding plans, codec ordering, classification);
- server tests for TURN credentials and ICE configuration;
- end-to-end "viewer who reloads", "late viewer", "presenter changes quality while live";
- end-to-end `responsive.spec.ts` (2).

**Decisions:** D19, D20.

**Limitations:**

- **TURN fallback is configured but unverified.** No test has crossed real NATs.
- iPhone and iPad can view but cannot share (a platform limit). Real mobile browsers have not been tested; only Chromium's mobile viewport has.
- Presenter upload grows linearly with viewers.

## Phase 5: Browser extension (done; popup tab capture unverified)

**Functionality**

- **Popup:** create or join a room (in Netflix mode when opened on netflix.com), invitation copy, participants, Netflix section with sync status, tab sharing with an audio toggle, resync, open the web app, leave.
- **Background worker:** a router with Zod-validated envelopes and the offscreen lifecycle.
- **Offscreen session host:** holds the socket, `chrome.tabCapture` capture, `PresenterSession`, and local audio playback. **Closing the popup does not stop a share.**
- **Web app integration:** a bridge content script injected only on the configured origin, which handles detection, session handoff (the extension joins as the same participant) and opening Netflix.
- **Session recovery:**
  - `chrome.storage.session` holds the metadata;
  - the offscreen document resumes when it starts;
  - it survives service-worker suspension.

**Files:** `apps/extension/**`.

**Tests:**

- extension `status.test.ts` (4) and `netflix.test.ts` (5);
- end-to-end `extension.spec.ts` (4). These load the real extension into Chromium; the extension joins as the same participant and the popup shows the room. One hands over a new room while the extension's socket is still connected after a leave, and checks the popup reaches "Connected" and Netflix sync starts (it used to stay on "Connecting…").
- `wxt dev` mode was checked once with a script that is not part of the suite (2026-12-06). It started WXT's dev server and loaded the dev build into Chromium. The bridge registered, answered on the web origin and ignored another port. WXT's content-script reload step then reloaded the tabs without errors. It used to throw `Hostname cannot include a port` (D12).

**Decisions:** D10, D11, D12.

**Limitations:**

- Tab capture from the popup needs the `activeTab` grant from a real toolbar click, so it has only been checked by code review. It is on the manual checklist.
- Chrome only.

## Phase 6: Netflix integration (done, **unverified on real Netflix**)

**Functionality**

- **`NetflixAdapter`:**
  - player discovery limited to watch pages, robust to element replacement;
  - media id from `/watch/<id>`;
  - title from the overlay, cached;
  - seeks through Netflix's player object from a page-world script, feature-detected.
- **Sync engine:** the shared `SyncController` (the same engine as the harness) handles play, pause, seek and rate. It also covers media matching and navigation, episode transitions, drift correction (rate, then seek), buffering reports, and manual resync.
- **Tab tracking:** only the room's Netflix tab syncs; sync runs only in Netflix mode.

**Files:** `apps/extension/{adapters,lib/netflix*.ts,entrypoints/netflix*.content.ts}`, `packages/shared/src/{playback,sync}/**`.

**Tests:**

- shared `controller.test.ts` (12) and `sync.test.ts` (19);
- extension `netflix-adapter.test.ts` (7);
- end-to-end `sync.spec.ts` (3): two real browsers, the harness and the real server;
- end-to-end `extension.spec.ts` "playback stays in sync … (simulated Netflix page)".

**Decisions:** D5, D6, D13.

**Limitations:**

- **Never run against netflix.com.** The selectors and player object path are assumptions about Netflix's current web player.
- Netflix overlays ("Are you still watching?") pause the room.
- Ads on ad-supported plans cause drift during ad breaks.
- The [manual test plan](NETFLIX_INTEGRATION.md#manual-test-plan) has not been run.

## Phase 7: Unified experience (done)

**Functionality**

- **Modes in one room:** Netflix and Screen Sharing coexist; switching mode affects everyone and needs no rejoin. Switching while presenting asks for confirmation and ends the share.
- **Readiness:** the Netflix panel shows a setup checklist (extension, connected, Netflix open, ready), a per-participant readiness list, now-playing details, play and pause, resync, and open Netflix.
- **Settings:**
  - name;
  - room: capacity, lock, host-only controls, wait for buffering, auto-sync;
  - streaming quality;
  - preferences: theme and diagnostics.

  Non-sensitive preferences persist locally.

- **Notifications and errors:** toasts for joins, leaves, presenter invitations and buffering, plus clear error screens with recovery actions ("Use here", "Try again").
- **Accessibility:**
  - Radix primitives provide keyboard support and focus management;
  - icon buttons have accessible names (32 `aria-label`s);
  - live status regions;
  - keyboard shortcuts in the viewer;
  - reduced-motion support.

**Tests:** end-to-end `room.spec.ts` (mode switch for everyone), `landing.spec.ts` (theme), `responsive.spec.ts`.

**Limitations:** no automated accessibility audit (for example axe) has been run.

## Phase 8: Production readiness (mostly done; deployment unverified)

**Functionality**

- **Security review:** see [SECURITY.md](SECURITY.md). Fixes found during the review:
  - right-most `X-Forwarded-For` (D24);
  - client addresses redacted from request logs;
  - a conditional `upgrade-insecure-requests`;
  - STUN derived from TURN instead of left empty;
  - anchored room-id parsing in the join box.
- **Docker:**
  - one multi-stage image with the server's single-file bundle (D17) and the web app's standalone output (D18), served on one port and one origin (D26);
  - it runs as a non-root user and its health check covers both processes;
  - `docker-compose.yml` with an optional coturn profile.
- **GitHub Actions:** `.github/workflows/deploy.yml` checks the code, builds the image (`arm64` or `amd64`), pushes it to GHCR and deploys it to CapRover.
- **Coturn:** a hardened `turnserver.conf` and an entrypoint that keeps secrets out of command lines.
- **CapRover:** one app; a captain-definition file plus documentation of the workflow and manual deployment.
- **Extension installation:** build per deployment, stable ids, updating, and Chrome Web Store preparation.
- **Production builds:** the server bundle was verified running without `node_modules`; the web app is a standalone build.
- **Documentation:** README plus all documents in `docs/`.

**Tests:** the whole automated suite above. Web unit tests (`apps/web/test/lib.test.ts`) were added in this phase.

**Limitations:**

- The Docker image was built and tested locally (end-to-end suite against the container), but not yet on a Linux host or behind a TLS proxy.
- The GitHub Actions workflow, CapRover and coturn are unverified.
- Manual integration testing (the [TESTING.md checklist](TESTING.md#manual-test-checklist)) has **not** been done.

---

## MVP acceptance criteria (§18)

| #   | Criterion                                                       | Status                                                                                              |
| --- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| 1   | Two users on different networks can join the same private room  | Room joining: ✅ (end-to-end). Across networks: needs a deployment with TURN; **unverified**        |
| 2   | Both see each other's connection status                         | ✅ end-to-end `room.spec.ts`                                                                        |
| 3   | Either participant can initiate screen sharing                  | ✅ implemented (any member when nobody is presenting); end-to-end covers the owner presenting       |
| 4   | The other participant receives video and supported shared audio | Video: ✅ (end-to-end, decoded frames). Audio: implemented; **real tab or system audio unverified** |
| 5   | Viewer needs no extension                                       | ✅ end-to-end viewers use the plain web app                                                         |
| 6   | Configurable quality presets                                    | ✅ end-to-end live quality change; unit tests                                                       |
| 7   | Closing the extension popup does not end tab sharing            | ✅ by design (offscreen session host); **manual check pending**                                     |
| 8   | Direct WebRTC works when the network permits                    | ✅ on localhost and LAN (end-to-end)                                                                |
| 9   | TURN fallback works                                             | ⚠️ configured; **unverified**                                                                       |
| 10  | Both open the same Netflix title                                | ⚠️ implemented; simulated page only; **unverified on Netflix**                                      |
| 11  | Play, pause, seek sync reliably                                 | ✅ harness in two real browsers. Netflix: ⚠️ **unverified**                                         |
| 12  | Netflix drift corrected automatically                           | Engine: ✅ (unit and harness). Netflix: ⚠️ **unverified**                                           |
| 13  | Sustained buffering pauses both participants                    | ✅ server and integration tests; Netflix: ⚠️ **unverified**                                         |
| 14  | Network interruptions need no new room                          | ✅ end-to-end reconnect and reload tests                                                            |
| 15  | Switch between Netflix and Screen Sharing without leaving       | ✅ end-to-end                                                                                       |
| 16  | Unauthorized users cannot manipulate room state                 | ✅ server authorization, integration and security tests                                             |
| 17  | Build and deploy with the provided instructions                 | Builds and Docker image: ✅. Deployment: documented; **CapRover and coturn unverified**             |

Performance targets:

- **Netflix sync within about 500 ms:** the drift policy holds harness playback under 250 ms, but this was not measured on Netflix.
- **Screen-share latency under 1 s:** not measured.

## Calls (added 2026-12-06, after the MVP)

Voice and camera calls for everyone in a room, alongside either mode, as a peer-to-peer WebRTC mesh ([CALLS.md](CALLS.md), [DECISIONS.md D27–D28](DECISIONS.md#d27-audio-and-video-calls-as-a-peer-to-peer-mesh-beside-screen-sharing)).

- **Done:**
  - server call state with join, leave, mute and camera events, a size cap, seat grace on disconnect, and call signaling limited to members;
  - `CallSession` (mesh, perfect negotiation, connection ids, watchdog, rejoin after reconnect, device switching without renegotiation, speaking detection);
  - web UI: _Call_ button, tiles and controls, voices independent of the tiles, call icons in the people list, a "started a call" notice.
- **Tests:** server unit (8) and integration (2), shared schema (1) and webrtc (4) tests. End to end: `call.spec.ts` (3 at the time), run against `next dev`.
- **Unverified:** real devices, echo, more than two people, TURN, Firefox and Safari ([manual checklist](TESTING.md#calls)).

### Call layouts (added 2026-12-06)

A call stage with layouts borrowed from FaceTime, Meet and Zoom ([CALLS.md](CALLS.md#layouts), [DECISIONS.md D29](DECISIONS.md#d29-call-layouts-are-a-personal-view-resolved-by-one-pure-function)).

- **Done:**
  - _Auto_, _Spotlight_ and _Grid_; the two-person FaceTime view with a floating, draggable, swappable self view; pin anyone (or the content) big;
  - a tile strip on any side or hidden, resizable; content (a share or the watch party) as a tile when someone is pinned, with the share's sound kept playing;
  - full screen of the whole stage, also from the shared screen's own button, with menus, dialogs and selects rendered inside it; _Present_ and _Stop_ in the call controls; a compact presenter view on the stage, with the stream settings in a dialog;
  - a picture-in-picture window (Document Picture-in-Picture) with automatic opening on tab switch where Chrome allows it.
- **Tests:** 21 web unit tests for the layout rules; 4 more end-to-end tests in `call.spec.ts` (including real full screen), run against the production build.
- **Unverified:** automatic picture-in-picture and touch dragging ([manual checklist](TESTING.md#calls)).

### Background noise reduction (added 2026-12-06)

_Reduce background noise_ in the call's device menu, on by default: RNNoise in an AudioWorklet cleans the microphone before it is sent ([CALLS.md](CALLS.md#background-noise-reduction), [DECISIONS.md D30](DECISIONS.md#d30-background-noise-reduction-with-rnnoise-in-an-audioworklet-on-by-default)).

- **Done:** `NoiseReducer` (`packages/webrtc`), switched in and out of the call with `replaceTrack` (no renegotiation), surviving microphone switches; falls back to the plain microphone when it cannot run; the choice is remembered; files copied into `public/rnnoise/` at build time; `'wasm-unsafe-eval'` in the CSP.
- **Tests:** 1 end-to-end test in `call.spec.ts` that measures the noise at the receiving side with the option on, off and on again. Removing `'wasm-unsafe-eval'` from the CSP was checked by hand: the call kept the plain microphone and the option turned off.
- **Unverified:** real microphones and noise, how natural voices sound with both suppressors, Firefox and Safari ([manual checklist](TESTING.md#calls)).

## Friendlier design (added 2026-12-07)

A warm "movie night" redesign aimed at people who have never used a watch party before ([DECISIONS.md D31](DECISIONS.md#d31-a-warm-plain-language-interface-that-asks-before-it-surprises)).

- **Done:**
  - warm light and dark themes, display and body fonts, a new logo and icon, and couch illustrations for empty, error and 404 pages;
  - a landing page that explains the app (how it works, the two ways to watch, privacy), with errors shown next to the field instead of as toasts, and an `/extension` page that says who needs the extension;
  - an invitation page that says who invited you and what the room is doing (new `room:preview` event), and reports closed, locked or full rooms before asking for a name;
  - in the room: a welcome card with the link while you are alone; a share picker that recommends a browser tab; quality as three plain choices; Netflix setup steps first until you are ready; a calmer header (people button, more menu with settings, theme and keyboard shortcuts); settings in _You_, _Room_ and _Advanced_ tabs; connection details only on request;
  - a call lobby with camera preview, microphone meter and device choice, camera off by default;
  - confirmations before leaving while sharing or in a call, and before switching modes while sharing;
  - quiet notices for arrivals and departures; toasts only for a call starting or an invitation to share; friendlier error messages everywhere.
- **Tests:** 1 server test for `room:preview`; 3 web unit tests (avatar colours, people counts, quality choices); 7 new end-to-end tests (name required, extension page, welcome card and notices, leave confirmation, more menu and shortcuts, call lobby, mode-switch confirmation) and the existing ones updated. The end-to-end helpers now close every browser context a test opened; left open, they kept rooms and cameras running and slowed later tests enough to stall video.
- **Unverified:** screen readers, and the look on real phones and in Safari and Firefox.

## Vibe: rename and living-room redesign (added 2026-12-07)

Together is now **Vibe**, with an interface modelled on FaceTime, SharePlay and Apple TV ([DECISIONS.md D32](DECISIONS.md#d32-vibe-a-living-room-not-a-meeting-room)).

- **Done:**
  - the rename everywhere: product name, `@vibe/*` packages, `VibeClient`, storage keys (old preferences carried over), the extension, Docker, the deploy image and the docs;
  - new design tokens in `@vibe/ui` (system type, soft-blue accent, warm off-white and charcoal themes, a `glass` surface), pill buttons, softer dialogs, menus and tabs, a new logo and icon, and the theme following the device;
  - the living-room illustration (`public/images/living-room.webp`, about 50 KB) on the landing page, the idle room, the invitation page, and the error and 404 pages, replacing the couch drawings;
  - the room: a floating header (logo, room named after the people in it, faces, Invite, Leave room, More), the "Better together" greeting with _Share your screen_ and _Watch Netflix_, sound and quality under a collapsed _Settings_, a floating people panel instead of the sidebar, and a floating dock (people, microphone and camera to start or join a call, Netflix back 10 s, play or pause, and forward 10 s);
  - while something is on: no illustration, and the header and dock fade when the pointer rests; the call's controls are the same dock, with a FaceTime-style off state and one _Share screen_ button;
  - plainer words throughout ("What are we watching?", "Video quality", "Join Sarah", "Leave room").
- **Tests:** web unit tests for names in sentences and room names; end-to-end tests updated for the people panel, the dock and the More menu; a new check that the theme follows the device; the Netflix sync test now also skips forward and plays from the dock. All 42 Chromium and 4 extension end-to-end tests pass.
- **Unverified:** the look in Safari and Firefox and on real phones, screen readers, and how the faded controls feel during a long film.

## Calls of three or more on LiveKit, and chat (added 2026-12-14)

With a LiveKit server configured, a call moves to it once a third person joins, and back to peer to peer 15 s after it drops to two ([CALLS.md](CALLS.md#calls-of-three-or-more-livekit), [DECISIONS.md D33](DECISIONS.md#d33-calls-of-three-or-more-move-to-livekit-when-it-is-configured)). Each room also has a plain text chat kept only in server memory ([ARCHITECTURE.md](ARCHITECTURE.md#chat), [D34](DECISIONS.md#d34-a-plain-text-chat-kept-only-in-the-servers-memory)).

- **Done:**
  - server: `transport` in the call state, decided by the server; LiveKit configuration (all three variables or none); HS256 access tokens signed in-house (2 minutes, camera and microphone only, one LiveKit room per call session); `RemoveParticipant` when someone leaves the call; optional E2EE with a key per call; secrets kept out of the web process and the logs;
  - `SfuLink` (`packages/webrtc/src/sfu.ts`) and `CallSession` switching each person make before break, with `livekit-client` loaded only when needed and an E2EE worker; the route of each person in the diagnostics; a notice when LiveKit cannot be reached;
  - the web app's CSP allows the LiveKit server (`*.livekit.cloud` for LiveKit Cloud) and the E2EE worker;
  - chat: `chat:send`, `chat:history` and `chat:message`, the last 100 messages per room, its own rate limit, never logged; a chat button with an unread count in the header, a floating chat panel in the people panel's place, and a notice with _Reply_ for messages that arrive while it is closed.
- **Tests:** server unit (11 LiveKit and chat), security (5) and integration (3) tests; shared schema (3), webrtc (1) and web (2) tests. End to end: `chat.spec.ts` (3) and `livekit.spec.ts` (1, against LiveKit Cloud with E2EE off and on; skipped without `LIVEKIT_*`). `call.spec.ts` still passes.
- **Unverified:** more than three people on LiveKit, a self-hosted LiveKit server, real devices during the switch, LiveKit's own reconnection after a network change, Firefox and Safari ([manual checklist](TESTING.md#calls)).

## Remaining work

1. Run the [Netflix manual test plan](NETFLIX_INTEGRATION.md#manual-test-plan) and fix selector or player-API differences.
2. Deploy to CapRover with the GitHub Actions workflow; set up coturn and verify a relayed connection across networks.
3. Work through the [manual checklist](TESTING.md#manual-test-checklist): real capture and audio, popup tab capture, mobile viewers, Firefox and Safari viewers.
4. Measure screen-share latency and Netflix sync accuracy, and record the numbers here.
5. Optional: an automated accessibility audit, a per-room "relay only" privacy option, and a persistent `RoomRepository` for restarts.
