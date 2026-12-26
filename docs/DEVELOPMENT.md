# Development

## Prerequisites

- Node.js **22.12 or newer**
- pnpm **12** (`corepack enable` picks the version pinned in `package.json`)
- Google Chrome or Chromium (for the extension and for Playwright's channel option)

## First run

```bash
pnpm install
pnpm dev
```

`pnpm dev` starts:

- the signaling server on http://localhost:4000 (`tsx watch`; it reads `../../.env` if present)
- the web app on http://localhost:3000 (`next dev`, Turbopack)

No `.env` is required: development defaults allow `localhost` origins, generate an ephemeral session secret, and enable the `/harness` page. To change anything, copy `.env.example` to `.env`. Every variable is documented there.

In development the browser talks to the signaling server on port 4000 directly. Production serves both from one origin: the web app proxies `/socket.io` to the server ([DECISIONS.md, D26](DECISIONS.md#d26-one-container-one-origin-for-the-web-app-and-the-signaling-server)). That rewrite is active in `next dev` too, so setting `PUBLIC_SOCKET_URL=http://localhost:3000` reproduces the production path locally.

Screen capture needs a _secure context_. `http://localhost` qualifies; a LAN IP over plain HTTP does not. To test across devices, use HTTPS (see [DEPLOYMENT.md](DEPLOYMENT.md)) or a tunnel.

## Working on the extension

```bash
pnpm dev:extension
```

Run it alongside `pnpm dev`, in a second terminal. WXT builds into `apps/extension/.output/chrome-mv3-dev` and rebuilds on change. Its own dev server (live reload) listens on port **3200**, so it doesn't take the web app's port 3000; WXT's default is also 3000. To use another port, set `WXT_DEV_PORT` in the shell, for example `WXT_DEV_PORT=3300 pnpm dev:extension`. WXT reads its config before loading `apps/extension/.env`, so the variable has no effect in that file.

By default WXT also opens a new Chrome window with the extension loaded. To use your normal profile instead:

1. Open `chrome://extensions` and turn on **Developer mode**.
2. Click **Load unpacked** and pick `apps/extension/.output/chrome-mv3-dev`.
3. After code changes, click the reload icon on the extension card. Content scripts need a page refresh.

The extension talks to the URLs compiled into it. Defaults are `http://localhost:3000` (web) and `http://localhost:4000` (server). To change them, set `WXT_PUBLIC_WEB_URL` and `WXT_PUBLIC_SOCKET_URL` in `apps/extension/.env` (see `apps/extension/.env.example`) or in the environment before building. The bridge content script is injected **only** on the web-app origin. In dev mode it is registered for the web app's host on every port, because WXT's reloader can't parse ports, and it does nothing on any origin other than the web app's (see [DECISIONS.md](DECISIONS.md#d12-the-bridge-content-script-only-runs-on-the-configured-web-origin)).

Debugging:

| Context                | Where to inspect                                                                               |
| ---------------------- | ---------------------------------------------------------------------------------------------- |
| Popup                  | Right-click the popup → Inspect                                                                |
| Background worker      | `chrome://extensions` → Vibe → "service worker"                                                |
| Offscreen session host | `chrome://extensions` → Vibe → "offscreen.html" (listed under _Inspect views_ while it exists) |
| Netflix content script | DevTools on the Netflix tab → Console → choose the "Vibe" context                              |

## Working on the desktop app

The native client for macOS and Windows needs Rust. Prerequisites, commands and permissions are in [DESKTOP.md](DESKTOP.md). `pnpm dev:pair --synthetic` shows two people with test pictures, without any device. Nothing in the other commands on this page needs Rust.

## Sync harness

http://localhost:3000/harness runs the real `SyncController`, socket client and server against a generated silent audio track in an HTML5 media element. Open it in two browser profiles, create a room in one and join with the room id in the other. Then play, pause and seek in either one. The page shows sync phase, drift and revision. It is enabled automatically in development; in production it needs `ENABLE_TEST_HARNESS=true`.

## Quality gates

Run these before pushing. CI should run the same:

```bash
pnpm lint
pnpm typecheck
pnpm test          # Vitest: shared, webrtc, server, extension, web
pnpm build
pnpm format:check  # Prettier
pnpm test:e2e      # Playwright (see TESTING.md)
```

`pnpm check` runs the first four.

## Conventions

- **Strict TypeScript** everywhere (`strict`, `noUncheckedIndexedAccess`, `verbatimModuleSyntax`). `any` is a lint error.
- **Validate at boundaries:** every socket payload, extension message and `postMessage` is parsed with Zod schemas from `@vibe/shared` or `apps/extension/lib/messages.ts`.
- **Keep logic out of components:** transport and synchronization live in `services/` and the shared packages; components render and call services.
- **No duplicate listeners:** adapters attach DOM listeners with an `AbortController`, and every subscription returns an unsubscribe function that callers must use.
- **No secrets in client bundles:** only `PUBLIC_*` (runtime, web) and `WXT_PUBLIC_*` (build-time, extension) values reach browsers.
- **Formatting:** Prettier (`pnpm format`), print width 100.

## Troubleshooting

| Symptom                                                    | Likely cause                                                                                                                                                        |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| "socket handshake rejected" in server logs                 | The page origin is not in `ALLOWED_ORIGINS` (or `PUBLIC_WEB_URL` is wrong).                                                                                         |
| Web app shows "Connecting…" forever                        | `PUBLIC_SOCKET_URL` points to the wrong host, or the CSP blocks it: `connect-src` comes from the socket URL. Behind CapRover: _Websocket Support_ is off.           |
| Viewer stays on "Connecting to …'s stream" across networks | No TURN server configured. See [DEPLOYMENT.md](DEPLOYMENT.md#5-turn-coturn).                                                                                        |
| Netflix setup step "Extension connected" never turns green | The extension was built for a different web origin, or the server rejects its origin. In production, list `chrome-extension://<id>` in `ALLOWED_EXTENSION_ORIGINS`. |
| Shared tab has no audio                                    | In Chrome's picker, choose a _tab_ and keep "Share tab audio" on. Window and screen audio depend on the OS.                                                         |
