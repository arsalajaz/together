# Testing

## Layers

| Layer       | Tool                           | What it covers                                                                                                                                                                                                    |
| ----------- | ------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Unit        | Vitest                         | Schemas, sync engine, drift policy, clock sync, codecs and quality planning, stats parsing, Netflix URL handling and adapter, extension message validation, server room logic, tokens, rate limits, log redaction |
| Integration | Vitest + real Socket.IO server | Several clients against an in-process server: joining, resuming, playback authority, buffering holds, signaling scoping, kicks, presenter rules, extension identity                                               |
| End to end  | Playwright + Chromium          | The production web build and the real server in real browsers: rooms, WebRTC media, sync between browsers, responsive layout, and the real extension loaded into Chromium                                         |
| Manual      | People                         | What automation cannot reach: real Netflix, real desktop capture and system audio, TURN across networks, Docker and CapRover                                                                                      |

## Commands

```bash
pnpm test               # all Vitest suites (turbo)
pnpm --filter @vibe/server test      # one package
pnpm --filter @vibe/shared exec vitest      # watch mode

pnpm test:e2e           # builds the web app, then runs every Playwright project
pnpm --filter @vibe/web exec playwright test e2e/room.spec.ts         # one file
pnpm --filter @vibe/web exec playwright test --project=extension     # extension tests only
pnpm --filter @vibe/web exec playwright show-report                  # after a CI run
```

### First-time Playwright setup

```bash
pnpm --filter @vibe/web exec playwright install chromium
```

The extension tests need **Playwright's bundled Chromium**. Branded Google Chrome ignores `--load-extension`, so those tests cannot use it. The other tests can use an installed Chrome instead (`E2E_CHROME_CHANNEL=chrome`).

For viewer enhancement, run `E2E_CHROME_CHANNEL=chromium pnpm --filter @vibe/web test:e2e e2e/video-enhancement.spec.ts e2e/call.spec.ts --grep 'enhancement|WebSR' --workers=1` after building the web app. The native playback tests always run. WebSR tests require a hardware WebGPU adapter and can skip in Chromium's headless shell. Screen sharing tests check 2× output, toggling, device loss and missing weights. Webcam tests check receiver-only controls, tile swaps, the grid menu and camera restarts. The unit tests in `test/video-enhancement.test.ts` exercise automatic quality selection with simulated frame times.

### End-to-end environment

`apps/web/playwright.config.ts` starts both servers itself:

| Process                                                               | Port                     | Notes                                                                                                     |
| --------------------------------------------------------------------- | ------------------------ | --------------------------------------------------------------------------------------------------------- |
| Signaling server (`tsx src/index.ts`)                                 | 4100 (`E2E_SERVER_PORT`) | `ROOM_MAX_PARTICIPANTS=4`, short reconnect grace, `IP_RATE_LIMIT_SCALE=100` (every browser shares one IP) |
| Web app, standalone production build (`scripts/serve-standalone.mjs`) | 3100 (`E2E_WEB_PORT`)    | `ENABLE_TEST_HARNESS=true`. Set `E2E_WEB_MODE=dev` to use `next dev` instead (no build needed).           |

Chromium runs with:

- `--use-fake-ui-for-media-stream` and `--use-fake-device-for-media-stream`;
- `--auto-select-desktop-capture-source=Entire screen`, which accepts the capture picker automatically and shares a synthetic screen;
- `--autoplay-policy=no-user-gesture-required`.

#### Calls on LiveKit

`e2e/livekit.spec.ts` needs a real LiveKit server (LiveKit Cloud's free tier works, or `livekit-server --dev` locally with `LIVEKIT_URL=ws://localhost:7880`, key `devkey`, secret `secret`). Export only the LiveKit variables, since the rest of a development `.env` (origins, public URLs) would point the test servers at the wrong ports:

```bash
export LIVEKIT_URL=wss://<project>.livekit.cloud LIVEKIT_API_KEY=<key> LIVEKIT_API_SECRET=<secret>
# or pick them out of the root .env:
set -a; eval "$(grep -E '^LIVEKIT_(URL|API_KEY|API_SECRET|E2EE)=' .env)"; set +a
pnpm --filter @vibe/web exec playwright test e2e/livekit.spec.ts
LIVEKIT_E2EE=true pnpm --filter @vibe/web exec playwright test e2e/livekit.spec.ts
```

`playwright.config.ts` passes them to the signaling server, and `LIVEKIT_URL` to the web app for its CSP. Without them the test is skipped. Each run uses a few minutes of LiveKit participant time.

Projects:

| Project     | Files                                            | Notes                                                                                                                                                                                                                                                                                                     |
| ----------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chromium`  | every spec except those below                    | Fully parallel                                                                                                                                                                                                                                                                                            |
| `extension` | `extension.spec.ts`, `desktop-extension.spec.ts` | Builds the extension for the test ports into `apps/extension/.output/e2e` (once, in `extension.setup.ts`) and loads it into a persistent Chromium profile. Requests to `https://www.netflix.com/watch/*` are answered with `e2e/fixtures/fake-netflix.html`, so the real Netflix site is never contacted. |

## Automated test inventory

### Unit and integration (Vitest)

| Package   | File                                                      | Tests | Highlights                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --------- | --------------------------------------------------------- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| shared    | `test/schemas.test.ts`                                    | 17    | Ids, display names, media ids and canonical Netflix URLs, settings keys, signaling size limits, bridge envelopes, quality presets, call payloads, call size and transport, chat messages, pairing codes as people type them                                                                                                                                                                                                                                                    |
| shared    | `test/sync.test.ts`                                       | 19    | Expected position, clock-offset estimation, drift decisions, seek limiter back-off                                                                                                                                                                                                                                                                                                                                                                                             |
| shared    | `test/controller.test.ts`                                 | 12    | `SyncController` with a fake player: no echo of remote changes, idempotence, stale revisions and concurrent commands, rate and seek drift correction, host-only reverts, sustained-buffering reports, media proposals and navigation (including offering already-loaded media)                                                                                                                                                                                                 |
| webrtc    | `test/call-quality.test.ts`, `test/call-recovery.test.ts` | 22    | Sustained loss, low-bandwidth video, recovery, layout, signaling compatibility and rejoining                                                                                                                                                                                                                                                                                                                                                                                   |
| webrtc    | `test/webrtc.test.ts`                                     | 18    | Opus SDP munging, codec ordering, encoding plans, upload estimate, connection classification, stats parsing without addresses, call camera tiers and offerer choice, which transport shows each person during a switch                                                                                                                                                                                                                                                         |
| server    | `test/room-service.test.ts`                               | 72    | Room lifecycle, the invitation preview, ownership transfer, limits, locking, kicks, grace periods, playback authority, buffering holds, presenter rules, calls (start/end, flags, size cap, web only, seat grace, removal, signaling rules), the move to LiveKit and back, LiveKit access and removal, one E2EE key per call, chat (history cap, names, deleted with the room), the desktop app's extension (one-time codes, one person with two clients, both ways to end it) |
| server    | `test/integration.test.ts`                                | 25    | Real Socket.IO clients against the app (listed under [Layers](#layers)), including call signaling relayed only between members, a call of three moving to LiveKit, chat relay, history, validation and rate limit, an extension that joins with a code                                                                                                                                                                                                                         |
| server    | `test/security.test.ts`                                   | 27    | Session tokens (tampering, expiry, revocation, limited to one role), who may exchange a pairing code, TURN credentials, production config checks, origin allowlist, client-IP resolution behind proxies, STUN derivation, rate limits, log redaction of secrets, SDP and addresses, LiveKit config, LiveKit tokens (format, signature, grants) and the participant removal request                                                                                             |
| extension | `test/netflix.test.ts`                                    | 5     | Netflix URL parsing, safe navigation, page-world message validation                                                                                                                                                                                                                                                                                                                                                                                                            |
| extension | `test/netflix-adapter.test.ts`                            | 7     | Player selection, title reading, watch-page detection, page bridge timeouts (jsdom)                                                                                                                                                                                                                                                                                                                                                                                            |
| extension | `test/status.test.ts`                                     | 6     | Netflix context activation, host-only, popup status without secrets, what web pages learn about an extension that belongs to the desktop app, envelope validation                                                                                                                                                                                                                                                                                                              |
| web       | `test/lib.test.ts`                                        | 17    | Runtime config, room links, formatting, avatar colours and people counts, quality choices, silent WAV, error messages, LiveKit hosts allowed by the CSP                                                                                                                                                                                                                                                                                                                        |
| web       | `test/call-layout.test.ts`                                | 23    | Call layouts: the two-person view and swap, your video settings, the automatic grid, spotlight following the speaker, content beside the cameras, pins, grid sizing, corner snapping, strip limits, what the stage shows                                                                                                                                                                                                                                                       |

`socket-client` has no unit tests of its own. Its behaviour is covered by the server integration tests and the end-to-end suite.

### End to end (Playwright)

| File                        | Tests | Covers                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --------------------------- | ----- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `landing.spec.ts`           | 9     | Landing page, the theme following the device (and the toggle's choice kept), room creation, a name is asked for inline, invalid and missing rooms (missing rooms reported before the name), the extension page, malformed room URL (404)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `room.spec.ts`              | 11    | Invitation page (host and activity) and join, reload resume, reconnecting state and recovery, leave, kick, locked room and full room (reported before the name, and retry after unlocking), mode switch for everyone, the welcome card and arrival notices, confirming before leaving during a call, the more menu (settings, appearance, keyboard shortcuts with `?`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `screen-share.spec.ts`      | 7     | **Real WebRTC media** from presenter to viewer: decoded frames, resolution and bitrate in stats; viewer controls; stop; viewer reload; late viewer; live quality change (simple choices and the detailed controls); switching to Netflix while sharing asks first (from the More menu)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `sync.spec.ts`              | 3     | Two browsers on `/harness` (real `SyncController`, real server, HTML5 media): play, pause and seek both ways; either participant controls; late joiner starts at the room position                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `call.spec.ts`              | 9     | **Lobby:** camera preview off until turned on, microphone meter, joining from it. **Real WebRTC calls** between two browsers with fake devices: decoded camera frames and arriving audio both ways, mute and camera state reach the other side, camera back on without renegotiation, leave; a call next to a live screen share; a reload gives the seat up. **Noise reduction:** on by default, it removes white noise mixed into the microphone (measured at the other side) while the beeps pass; off lets the noise through; on again mid-call; the choice kept for the next call; no CSP errors. **Layouts:** the two-person view, swapping, dragging the floating tile to a corner, minimizing it, grid, spotlight, strip left, bottom and hidden, resizing it, choices kept for the next call; a share beside the cameras, a person shown big with the share as a playing tile, presenting and stopping from the call; full screen of the stage with the stream settings dialog, a quality select and the layout menu working inside it; the picture-in-picture window |
| `chat.spec.ts`              | 3     | Two people chat: messages in order, your own marked, the unread count and a notice while the chat is closed, nothing unread while it is open; the chat survives a reload and a late joiner gets the history (not as unread); the chat and the people panel take turns, and Escape closes the chat                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `livekit.spec.ts`           | 1     | **Skipped unless `LIVEKIT_*` is set** ([Calls on LiveKit](#calls-on-livekit)). Three browsers: a call of two stays peer to peer; the third member moves everyone to LiveKit, where each person's decoded camera and audio arrive from both others; when the third leaves, the two go back to peer to peer and still see and hear each other                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `responsive.spec.ts`        | 3     | The people panel stays closed on phones until opened, and fits; the room header and dock keep every control on a 360 px screen during a call; no horizontal scrolling on small screens                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `extension.spec.ts`         | 4     | Real extension: the web app detects it and it joins as the same participant; sync between the extension on a **simulated** Netflix page and a second participant, including skip and play from the room’s dock; popup shows the room; a room handed over while the extension is already connected reaches "Connected" and syncs                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `desktop-extension.spec.ts` | 6     | **Skipped unless `VIBE_DESKTOP_PEER` is set** ([DESKTOP.md](DESKTOP.md#automated-tests)). The real extension and the desktop app's engine: a code connects them and a room of two stays one of two; play, skip and pause from the app reach both simulated players, and a late one goes to the room's title; ending it from either side and starting again; host-only controls; a web page cannot take the extension over; **real tab capture** of one of two tabs: its picture and tone arrive in a browser and in a second desktop engine, the other tab's tone does not, and stopping on either side releases the capture; one person never shares twice                                                                                                                                                                                                                                                                                                                                                                                                                   |

### What the automated tests do and do not prove

- ✅ Rooms, sessions, authorization and limits work against the real server.
- ✅ The sync engine keeps two real browsers in sync through the real server.
- ✅ WebRTC media from a synthetic capture source is decoded by a real viewer.
- ✅ Calls: fake camera and microphone media flows both ways between two real browsers, alongside a screen share.
- ✅ Calls on LiveKit (when run with `LIVEKIT_*`): three real browsers through a real LiveKit server, with and without E2EE, and the switch back to peer to peer.
- ✅ Chat between real browsers through the real server, including history and unread counts.
- ✅ Background noise reduction runs in the production build under the real CSP and lowers steady noise by more than 30 dB at the receiving side, while a tone passes.
- ✅ Call layouts: every layout rule (unit tests), and the stage, strip, floating tile, menus and picture-in-picture window in a real browser.
- ✅ The extension builds, loads, hands off sessions, and drives a page that imitates Netflix's structure.
- ❌ Real Netflix: its player object, selectors, DRM behaviour and timing are **not** tested. The fake page only imitates the structure the adapter expects.
- ❌ Real desktop capture, system audio, and the Chrome picker UI.
- ❌ Real cameras and microphones, permission prompts, echo with speakers, peer-to-peer calls with more than two people, and LiveKit calls with more than three or on a self-hosted LiveKit server.
- ❌ Automatic picture-in-picture when switching tabs, and dragging on touch screens.
- ❌ The click on the extension's toolbar icon that allows a tab to be captured (`activeTab`). Playwright cannot perform it. `desktop-extension.spec.ts` captures a real tab with Chrome's `--allowlisted-extension-id` in its place.
- ❌ TURN relaying and connections across different networks.
- ⚠️ The Docker image was tested by hand, not by CI: the end-to-end suite passed against the running container (see the results log). CapRover deployment and the GitHub Actions workflow are untested.
- ❌ Browsers other than Chromium.

## Manual test checklist

Record the browser and OS versions, the date and the results in the log below when you run these.

### Screen sharing

- [ ] Share a **tab** with audio (video with sound). The viewer hears it; the presenter still hears the tab locally.
- [ ] Share a **window**. Video arrives; audio is absent on macOS (expected).
- [ ] Share the **entire screen** with system audio on Windows; on macOS 14.2 or later with recent Chrome.
- [ ] Stop with the browser's own "Stop sharing" bar. Viewers return to idle.
- [ ] _Change source_ while live. Viewers keep watching without reconnecting.
- [ ] Switch priority to _Clarity_ on a page of text and to _Motion_ on a video. Check the statistics overlay.
- [ ] Turn _Enhance_ on and off while watching subtitles, dark scenes and fast motion. Check the active mode under _Connection details_, listen for audio drift and verify that picture-in-picture keeps playing the original video.
- [ ] Choose 4K60 on a weak machine. The statistics show `qualityLimitationReason` `cpu` or `bandwidth`, and nothing breaks.
- [ ] Three viewers at once. The quality picker's upload estimate is plausible; all viewers play.
- [ ] Viewer on iPhone Safari and on Firefox. Playback, unmute prompt and fullscreen work.

### Calls

- [ ] Two people join with real cameras and microphones (Chrome, headphones). Both see and hear each other; the speaking ring follows whoever talks.
- [ ] Without headphones, with a Netflix tab or a shared tab playing: note how much of the show echoes to the others.
- [ ] Deny the camera permission, then join. The call starts with the microphone only and a notice explains why; turning the camera on later asks again.
- [ ] Mute and camera off: the others see the muted icon and initials; the camera light goes off.
- [ ] Switch microphone and camera from the arrow menu while talking. The others notice only a short glitch.
- [ ] _Reduce background noise_ with a real microphone: talk while typing, with a fan on, or with a dog barking. The others hear the voice but hardly the noise. Turn it off: they hear both. Note whether the voice sounds natural with it on (RNNoise runs on top of the browser's own suppression), and that switching microphones keeps it working.
- [ ] Unplug the camera during a call. The tile switches to initials and nothing breaks.
- [ ] Four people (or more) at once: everyone sees everyone; note CPU use and quality. With LiveKit configured, _Show connection details_ shows the call "via LiveKit".
- [ ] With LiveKit: a third person joins a call of two. Nobody hears a gap or sees a tile go blank while the call moves; it goes back to peer to peer about 15 s after someone leaves. Repeat with `LIVEKIT_E2EE=true`.
- [ ] Turn Wi-Fi off for 5–10 s during a call. The call recovers without anyone rejoining.
- [ ] A call while screen sharing and in Netflix mode: voices keep playing in theater mode and full screen.
- [ ] Layouts in a call of two: the other person fills the stage and you float in a corner; clicking your tile swaps; dragging it snaps to each corner (also by touch on a phone).
- [ ] Full screen during a share with the strip on the right: the strip, the floating tile, the controls and the layout menu stay usable; `f` in the shared screen does the same; Escape leaves.
- [ ] Netflix mode: _Picture-in-picture_ opens the call on top of the Netflix tab; mute and leave work from it. Switch tabs without clicking it: note whether Chrome opens it by itself.
- [ ] Three or four people: _Auto_ shows a grid; in _Spotlight_ the big tile follows whoever talks, without flickering when two talk at once.
- [ ] Firefox and iPhone Safari as call members.

- [ ] Chat in a room of three: messages arrive in order, the notice and badge appear while it is closed, long words wrap, and an emoji-only message shows fine.

### Call quality

For repeatable browser calls with real Linux packet loss, use the [call lab](CALL-LAB.md). The default comparison runs the original, current and working builds in isolated networks and generates a local report.

The WebRTC tests exercise startup probing, sustained congestion, slow recovery, a lost rejoin acknowledgement and independent sender and receiver limits. The Chromium suite in `apps/web/e2e/call-quality.spec.ts` uses real browser media with synthetic devices. It injects loss into the statistics returned to the app for deterministic tests. It checks actual sender parameters and decoded video, including the full preset on a healthy link, thumbnail and hidden tile requests, voice during a pause, and restoration of the screen share after leaving the call.

For field validation use a network conditioner that affects UDP media. Run the same conversation in both directions, with and without a share, and record the following from **Show connection details**.

- [ ] Start on a stable connection. Confirm a large camera uses the normal limits, with no warning during initial bandwidth probing. Compare actual bitrate, frame rate and audio concealment with a baseline build.
- [ ] Limit one uplink to 500 kbps, then 200 kbps. Separately limit one downlink. Check which camera becomes smaller, and verify the unaffected links keep their quality.
- [ ] Try 3%, 6% and 10% loss and bursts of jitter. Compare speech interruptions, time frozen and recovery after restoring connectivity. Check that a manual camera-off choice survives recovery.
- [ ] Test a Wi-Fi to mobile handoff and a temporary signaling outage. Verify speech can resume without another Join click.
- [ ] Repeat with a web share, an extension tab capture, picture-in-picture and a LiveKit group. Confirm that hiding a tile preserves its voice and that switching to Audio only leaves the shared screen playing.

### TURN and networks

- [ ] Presenter on home Wi-Fi, viewer on mobile data (CGNAT). The stream connects; the statistics show _Relayed (TURN)_.
- [ ] Same test with `TURN_URLS` empty. The viewer stays on "Connecting" and then shows _Failed_ with Retry (expected without TURN).
- [ ] Block UDP on the viewer side. The connection uses `turn:…?transport=tcp` or `turns:`.

### Extension

- [ ] Popup → _Create room_ on a normal tab. The room opens and the web app shows the extension as connected.
- [ ] Popup → _Share this tab_ with audio. Viewers see and hear the tab, and the tab stays audible locally.
- [ ] Close the popup while sharing. The share continues. Reopen and stop it.
- [ ] Leave Chrome idle for 10 minutes while in a room (service worker suspended). The room is still connected.
- [ ] Reload the extension from `chrome://extensions`. Reloading the room page restores the connection.

### Netflix

Follow the [manual test plan in NETFLIX_INTEGRATION.md](NETFLIX_INTEGRATION.md#manual-test-plan).

### Deployment

- [x] `docker compose up -d --build`; the container reports healthy; `/socket.io` answers through the web app's port (2026-12-06, Docker Desktop on macOS, not yet on a Linux host).
- [ ] Behind nginx or Caddy with TLS: WebSocket upgrade works (the browser's network tab shows `101 Switching Protocols` for `/socket.io?…`).
- [ ] CapRover: the GitHub Actions workflow builds, pushes and deploys the image; rooms connect (Websocket Support on).
- [ ] coturn: `turnutils_uclient` or the Trickle ICE page produces a `relay` candidate.
- [ ] A production extension build against the deployed URLs, with its id in `ALLOWED_EXTENSION_ORIGINS`.

## Results log

| Date       | What                                                                                                  | Environment                                                    | Result                                                |
| ---------- | ----------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- | ----------------------------------------------------- |
| 2026-12-06 | `pnpm lint`, `typecheck`, `test`, `build`, and the full Playwright suite                              | macOS (Darwin 25.6), Node 22, Playwright 1.65 bundled Chromium | See [PROGRESS.md](PROGRESS.md) for the latest numbers |
| 2026-12-14 | `livekit.spec.ts` against LiveKit Cloud, with E2EE off (once) and on (twice)                          | macOS (Darwin 25.6), Playwright bundled Chromium               | ✅ pass                                               |
| —          | Real Netflix manual plan                                                                              | —                                                              | **Not run**                                           |
| —          | TURN across networks                                                                                  | —                                                              | **Not run**                                           |
| 2026-12-06 | Docker image: Playwright suite against the container (see below)                                      | Docker 29.10 on macOS, `linux/arm64`                           | ✅ 25 browser + 4 extension tests passed              |
| 2026-12-06 | Docker image, `linux/amd64` under emulation: health check, socket handshake and WebSocket connections | Docker 29.10 on macOS                                          | ✅ pass                                               |
| —          | CapRover deployment, GitHub Actions workflow                                                          | —                                                              | **Not run**                                           |

### Testing the Docker image

The Playwright suite can run against the container instead of local processes, which checks the single-origin path (`/socket.io` through the web app) in real browsers:

1. `docker build -f infrastructure/docker/Dockerfile -t vibe:test .`
2. Start it on port 3100 with the end-to-end settings: `PUBLIC_WEB_URL=http://localhost:3100`, a 32+ character `SESSION_SECRET`, `IP_RATE_LIMIT_SCALE=100`, `ROOM_MAX_PARTICIPANTS=4`, `PARTICIPANT_RECONNECT_GRACE_SECONDS=10`, `ENABLE_TEST_HARNESS=true`.
3. `pnpm --filter @vibe/web exec playwright test --project=chromium`. Playwright reuses whatever already listens on port 3100. It still starts its own signaling server on port 4100, which the container's pages never use: their CSP only allows the container's origin.
4. The extension tests also need `E2E_SERVER_PORT=3100` (so the extension is built against the container) with a Playwright config that has no `webServer` entries, and `ALLOWED_EXTENSION_ORIGINS=chrome-extension://<id>` on the container. An unpacked extension's id is the first 32 hex digits of the SHA-256 of its absolute folder path, with `0–9a–f` mapped to `a–p`.
