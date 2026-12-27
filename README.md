# Vibe

Self-hosted watch parties for small groups. One private room, two ways to watch:

- **Netflix Party:** everyone plays Netflix in their own browser, on their own account. A Chrome extension keeps play, pause, seek, rate and the current title in sync. No video passes through Vibe.
- **Screen Sharing:** one person shares a browser tab, a window or their whole screen, with audio where the browser supports it. It goes to everyone else over peer-to-peer WebRTC. Viewers need only a browser; the extension is optional.

A room can switch between the two modes at any time without anyone rejoining. Either way, people can talk and see each other in the room's **call** (voice and camera, peer to peer; calls of three or more can go through an optional [LiveKit](https://livekit.io) server), and write in its **chat** (plain text, kept only in the server's memory while the room exists).

> The original product specification is kept in [docs/SPEC.md](docs/SPEC.md).

## Status

| Area                                                                         | State                                                                                                                                                                |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Rooms, invitations, participants, reconnection                               | Implemented. Unit, integration and browser end-to-end tests pass.                                                                                                    |
| Browser screen sharing (WebRTC)                                              | Implemented. End-to-end tests confirm real video frames reach the viewer, using Chrome's synthetic capture.                                                          |
| Audio and video calls (WebRTC mesh)                                          | Implemented. End-to-end tests confirm camera frames and microphone audio flow both ways, using Chrome's fake devices. Real devices and echo need a manual test.      |
| Calls of three or more on LiveKit (optional)                                 | Implemented. An end-to-end test runs three browsers through a real LiveKit server (skipped unless `LIVEKIT_*` is set), with and without E2EE.                        |
| Text chat (in memory)                                                        | Implemented. Unit, integration and browser end-to-end tests pass.                                                                                                    |
| Playback sync engine                                                         | Implemented. Tested with unit tests and an HTML5 test harness in two real browsers.                                                                                  |
| Chrome extension (popup, background, offscreen session, tab capture, bridge) | Implemented. End-to-end tests load the real extension. Tab capture is tested, but not the click on the toolbar button that allows it.                                |
| Netflix integration                                                          | Implemented. Tested only against a **simulated** Netflix page: **not yet verified on real Netflix**. See [docs/NETFLIX_INTEGRATION.md](docs/NETFLIX_INTEGRATION.md). |
| TURN relay, real desktop capture, system audio, cross-network use            | Configured and documented. These need the manual tests in [docs/TESTING.md](docs/TESTING.md).                                                                        |
| Docker image and CapRover                                                    | One image serves the web app and the signaling server on one port. Built and tested locally (end-to-end suite against the container). CapRover deployment untested.  |

Details are in [docs/PROGRESS.md](docs/PROGRESS.md).

## Quick start (development)

Requirements: Node.js ≥ 22.12, pnpm 12 (`corepack enable`), and Chrome or Chromium for the extension.

```bash
pnpm install
pnpm dev                 # signaling server on :4000, web app on :3000
```

Open http://localhost:3000, create a room, and open the invitation link in another browser profile.

To use the extension (needed for Netflix Party; optional for viewers):

```bash
pnpm dev:extension       # builds into apps/extension/.output/chrome-mv3-dev and rebuilds on change
```

Then open `chrome://extensions`, turn on **Developer mode**, click **Load unpacked** and select `apps/extension/.output/chrome-mv3-dev`. The setup guide is [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

No configuration is needed locally. Copy `.env.example` to `.env` only to change the defaults.

## Commands

| Command                        | What it does                                                                               |
| ------------------------------ | ------------------------------------------------------------------------------------------ |
| `pnpm dev`                     | Server and web app in watch mode                                                           |
| `pnpm dev:extension`           | Extension in watch mode (WXT)                                                              |
| `pnpm build`                   | Production builds of every package                                                         |
| `pnpm lint` / `pnpm typecheck` | ESLint / TypeScript across the monorepo                                                    |
| `pnpm test`                    | Unit and integration tests (Vitest)                                                        |
| `pnpm test:e2e`                | Builds the web app, then runs the Playwright browser tests (server, web app and extension) |
| `pnpm check`                   | Lint, typecheck, test and build                                                            |
| `pnpm dev:native`              | The native desktop app with a local server ([docs/DESKTOP.md](docs/DESKTOP.md))            |

## Repository layout

```text
apps/
  web/          Next.js app: landing page, room UI, sync test harness (/harness)
  extension/    WXT Chrome MV3 extension: popup, background, offscreen session host, Netflix integration
  server/       Fastify + Socket.IO signaling and room server (in-memory rooms)
  desktop/      Native app for macOS and Windows, in Rust (a Cargo workspace, not a pnpm package)
packages/
  shared/       Types, Zod schemas, socket events, sync engine (SyncController, clock, drift)
  socket-client/ Typed Socket.IO client with session resume, clock sync and acknowledgements
  webrtc/       Capture, perfect-negotiation peer sessions, quality control, stats
  ui/           shadcn/ui components and design tokens (Tailwind CSS v4)
infrastructure/
  docker/       Dockerfile and launcher: web app + signaling server in one container
  coturn/       TURN server configuration
  caprover/     captain-definition file
.github/workflows/deploy.yml   Build the image, push it to GHCR and deploy it to CapRover
.github/workflows/desktop*.yml Check, package and release the desktop app; never deploys
docs/           Architecture, development, deployment, security, testing, decisions, progress
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md): components, data flow, room and session model
- [Development](docs/DEVELOPMENT.md): local setup, extension development, conventions
- [Deployment](docs/DEPLOYMENT.md): the single-container image, Docker Compose, reverse proxies, CapRover and GitHub Actions, Coturn, extension builds
- [WebRTC](docs/WEBRTC.md): signaling, quality, TURN, statistics
- [Calls](docs/CALLS.md): voice and camera calls, mesh, LiveKit for three or more, recovery, privacy
- [Desktop app](docs/DESKTOP.md): the native client for macOS and Windows, commands, permissions, measurements, manual test matrix
- [Netflix integration](docs/NETFLIX_INTEGRATION.md): approach, lifecycle handling, limitations, manual test plan
- [Security and privacy](docs/SECURITY.md)
- [Testing](docs/TESTING.md): automated coverage and the manual test checklist
- [Decisions](docs/DECISIONS.md) and [Progress](docs/PROGRESS.md)

## Privacy in one paragraph

Vibe never proxies, records or stores media. The server only relays signaling messages and keeps room state in memory. Netflix credentials, cookies and video are never touched. Peer-to-peer connections can reveal each participant's network address to the other peers, and a TURN relay operator can see connection metadata (never content: WebRTC media is encrypted). See [docs/SECURITY.md](docs/SECURITY.md).

## Out of scope

Chat, accounts, public rooms, analytics, recording, downloads, DRM circumvention, other streaming services and native apps. These are intentionally not part of this MVP. (Voice and webcams were added later as calls: [docs/CALLS.md](docs/CALLS.md); a native desktop app is in progress: [docs/DESKTOP.md](docs/DESKTOP.md).)
