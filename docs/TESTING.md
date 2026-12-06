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
pnpm --filter @together/server test      # one package
pnpm --filter @together/shared exec vitest      # watch mode

pnpm test:e2e           # builds the web app, then runs every Playwright project
pnpm --filter @together/web exec playwright test e2e/room.spec.ts         # one file
pnpm --filter @together/web exec playwright test --project=extension     # extension tests only
pnpm --filter @together/web exec playwright show-report                  # after a CI run
```

### First-time Playwright setup

```bash
pnpm --filter @together/web exec playwright install chromium
```

The extension tests need **Playwright's bundled Chromium**. Branded Google Chrome ignores `--load-extension`, so those tests cannot use it. The other tests can use an installed Chrome instead (`E2E_CHROME_CHANNEL=chrome`).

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

Projects:

| Project     | Files                                 | Notes                                                                                                                                                                                                                                                                     |
| ----------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `chromium`  | every spec except `extension.spec.ts` | Fully parallel                                                                                                                                                                                                                                                            |
| `extension` | `extension.spec.ts`                   | Builds the extension for the test ports into `apps/extension/.output/e2e` and loads it into a persistent Chromium profile. Requests to `https://www.netflix.com/watch/*` are answered with `e2e/fixtures/fake-netflix.html`, so the real Netflix site is never contacted. |

## Automated test inventory

### Unit and integration (Vitest)

| Package   | File                           | Tests | Highlights                                                                                                                                                                                                                                                                     |
| --------- | ------------------------------ | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| shared    | `test/schemas.test.ts`         | 11    | Ids, display names, media ids and canonical Netflix URLs, settings keys, signaling size limits, bridge envelopes, quality presets                                                                                                                                              |
| shared    | `test/sync.test.ts`            | 19    | Expected position, clock-offset estimation, drift decisions, seek limiter back-off                                                                                                                                                                                             |
| shared    | `test/controller.test.ts`      | 12    | `SyncController` with a fake player: no echo of remote changes, idempotence, stale revisions and concurrent commands, rate and seek drift correction, host-only reverts, sustained-buffering reports, media proposals and navigation (including offering already-loaded media) |
| webrtc    | `test/webrtc.test.ts`          | 11    | Opus SDP munging, codec ordering, encoding plans, upload estimate, connection classification, stats parsing without addresses                                                                                                                                                  |
| server    | `test/room-service.test.ts`    | 40    | Room lifecycle, ownership transfer, limits, locking, kicks, grace periods, playback authority, buffering holds, presenter rules                                                                                                                                                |
| server    | `test/integration.test.ts`     | 16    | Real Socket.IO clients against the app (listed under [Layers](#layers))                                                                                                                                                                                                        |
| server    | `test/security.test.ts`        | 19    | Session tokens (tampering, expiry, revocation), TURN credentials, production config checks, origin allowlist, client-IP resolution behind proxies, STUN derivation, rate limits, log redaction of secrets, SDP and addresses                                                   |
| extension | `test/netflix.test.ts`         | 5     | Netflix URL parsing, safe navigation, page-world message validation                                                                                                                                                                                                            |
| extension | `test/netflix-adapter.test.ts` | 7     | Player selection, title reading, watch-page detection, page bridge timeouts (jsdom)                                                                                                                                                                                            |
| extension | `test/status.test.ts`          | 4     | Netflix context activation, host-only, popup status without secrets, envelope validation                                                                                                                                                                                       |

`socket-client` and `web` have no unit tests of their own. Their behaviour is covered by the server integration tests and the end-to-end suite.

### End to end (Playwright)

| File                   | Tests | Covers                                                                                                                                                                                                                                                                            |
| ---------------------- | ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `landing.spec.ts`      | 6     | Landing page, theme toggle, room creation, invalid and missing rooms, malformed room URL (404)                                                                                                                                                                                    |
| `room.spec.ts`         | 8     | Invitation join, reload resume, reconnecting state and recovery, leave, kick, locked room, full room, mode switch for everyone                                                                                                                                                    |
| `screen-share.spec.ts` | 6     | **Real WebRTC media** from presenter to viewer: decoded frames, resolution and bitrate in stats; viewer controls; stop; viewer reload; late viewer; live quality change                                                                                                           |
| `sync.spec.ts`         | 3     | Two browsers on `/harness` (real `SyncController`, real server, HTML5 media): play, pause and seek both ways; either participant controls; late joiner starts at the room position                                                                                                |
| `responsive.spec.ts`   | 2     | Mobile sheet for the side panel; no horizontal scrolling on small screens                                                                                                                                                                                                         |
| `extension.spec.ts`    | 4     | Real extension: the web app detects it and it joins as the same participant; sync between the extension on a **simulated** Netflix page and a second participant; popup shows the room; a room handed over while the extension is already connected reaches "Connected" and syncs |

### What the automated tests do and do not prove

- ✅ Rooms, sessions, authorization and limits work against the real server.
- ✅ The sync engine keeps two real browsers in sync through the real server.
- ✅ WebRTC media from a synthetic capture source is decoded by a real viewer.
- ✅ The extension builds, loads, hands off sessions, and drives a page that imitates Netflix's structure.
- ❌ Real Netflix: its player object, selectors, DRM behaviour and timing are **not** tested. The fake page only imitates the structure the adapter expects.
- ❌ Real desktop capture, system audio, and the Chrome picker UI.
- ❌ Tab capture from the extension popup. It needs the `activeTab` grant from a real click on the toolbar icon, which Playwright cannot perform.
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
- [ ] Choose 4K60 on a weak machine. The statistics show `qualityLimitationReason` `cpu` or `bandwidth`, and nothing breaks.
- [ ] Three viewers at once. The quality picker's upload estimate is plausible; all viewers play.
- [ ] Viewer on iPhone Safari and on Firefox. Playback, unmute prompt and fullscreen work.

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
| —          | Real Netflix manual plan                                                                              | —                                                              | **Not run**                                           |
| —          | TURN across networks                                                                                  | —                                                              | **Not run**                                           |
| 2026-12-06 | Docker image: Playwright suite against the container (see below)                                      | Docker 29.10 on macOS, `linux/arm64`                           | ✅ 25 browser + 4 extension tests passed              |
| 2026-12-06 | Docker image, `linux/amd64` under emulation: health check, socket handshake and WebSocket connections | Docker 29.10 on macOS                                          | ✅ pass                                               |
| —          | CapRover deployment, GitHub Actions workflow                                                          | —                                                              | **Not run**                                           |

### Testing the Docker image

The Playwright suite can run against the container instead of local processes, which checks the single-origin path (`/socket.io` through the web app) in real browsers:

1. `docker build -f infrastructure/docker/Dockerfile -t together:test .`
2. Start it on port 3100 with the end-to-end settings: `PUBLIC_WEB_URL=http://localhost:3100`, a 32+ character `SESSION_SECRET`, `IP_RATE_LIMIT_SCALE=100`, `ROOM_MAX_PARTICIPANTS=4`, `PARTICIPANT_RECONNECT_GRACE_SECONDS=10`, `ENABLE_TEST_HARNESS=true`.
3. `pnpm --filter @together/web exec playwright test --project=chromium`. Playwright reuses whatever already listens on port 3100. It still starts its own signaling server on port 4100, which the container's pages never use: their CSP only allows the container's origin.
4. The extension tests also need `E2E_SERVER_PORT=3100` (so the extension is built against the container) with a Playwright config that has no `webServer` entries, and `ALLOWED_EXTENSION_ORIGINS=chrome-extension://<id>` on the container. An unpacked extension's id is the first 32 hex digits of the SHA-256 of its absolute folder path, with `0–9a–f` mapped to `a–p`.
