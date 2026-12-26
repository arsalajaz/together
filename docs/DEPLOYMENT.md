# Deployment

A production deployment has three pieces, and an optional fourth:

| Piece                                 | How it runs                                                                                        | Public endpoint                                                    |
| ------------------------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| App: web app **and** signaling server | One Docker image (`infrastructure/docker/Dockerfile`), one container, one port                     | `https://vibe.example.com` (pages, plus WebSocket on `/socket.io`) |
| TURN relay                            | coturn on a host with a public IP                                                                  | `turn:turn.example.com:3478`, `turns:turn.example.com:5349`        |
| Browser extension                     | Built per deployment, then installed unpacked or published                                         | —                                                                  |
| LiveKit server (optional)             | LiveKit Cloud or self-hosted, for calls of three or more ([§6](#6-calls-of-three-or-more-livekit)) | `wss://<project>.livekit.cloud`                                    |

Inside the container, `infrastructure/docker/start.mjs` starts two processes:

- the **web app** (Next.js standalone) on `PORT` (default 3000), the only port that is published;
- the **signaling server** (one self-contained Node bundle) on `127.0.0.1:4000`, which nothing outside the container can reach.

The web app proxies `/socket.io` to the signaling server through a rewrite in `apps/web/next.config.ts`, WebSocket upgrades included. Browsers and the extension therefore talk to a single origin. The server's `/health` and `/ready` endpoints stay inside the container. See [DECISIONS.md, D26](DECISIONS.md#d26-one-container-one-origin-for-the-web-app-and-the-signaling-server).

> **Verification status:** the image was built and run locally. Against the `linux/arm64` container, the full end-to-end suite passed: 25 browser tests and 4 extension tests, with the browsers reaching the signaling server only through the web app's origin. Docker Compose, health checks, shutdown and crash handling were exercised too. The `linux/amd64` image, built and run under emulation, passed its health check and a socket smoke test. The GitHub Actions workflow, a real CapRover deployment and coturn were **not** exercised. Treat the first deployment as a test run.

## 1. Requirements

- **HTTPS.** Browsers only allow screen capture on secure origins, and a page served over HTTPS can only open secure WebSockets (`wss://`).
- A reverse proxy in front of the container that supports **WebSocket upgrades** (CapRover, nginx, Caddy and Traefik all do; in CapRover, turn on _Websocket Support_).
- For participants on different networks: a **TURN server** reachable over UDP. TURN traffic cannot go through an HTTP reverse proxy, so it runs outside this container.
- **One container.** Rooms live in the signaling server's memory: a restart ends all rooms, and several containers would not share rooms. Because the web app and the server share the container, **every deployment ends all active rooms**, including deployments that only change the web app. See [DECISIONS.md](DECISIONS.md).

## 2. Configuration

Set these environment variables on the container (in CapRover: _App Configs_ → _Environment Variables_; with Compose: `.env`):

```env
PUBLIC_WEB_URL=https://vibe.example.com
SESSION_SECRET=<openssl rand -base64 48>
TRUST_PROXY=true
ALLOWED_EXTENSION_ORIGINS=chrome-extension://<your-extension-id>

TURN_URLS=turn:turn.example.com:3478?transport=udp,turn:turn.example.com:3478?transport=tcp,turns:turn.example.com:5349?transport=tcp
TURN_SHARED_SECRET=<openssl rand -hex 32>
TURN_REALM=turn.example.com
```

- The image already sets `NODE_ENV=production`.
- **Leave `PUBLIC_SOCKET_URL` unset.** In production it defaults to `PUBLIC_WEB_URL`, because the socket is served from the same origin. Set it only if you run the signaling server somewhere else.
- `PORT` is the public port inside the container (default 3000). Port 4000 is reserved for the internal signaling server.
- The server refuses to start in production without a `SESSION_SECRET` of at least 32 characters. The container then exits, and the logs say why.
- `ALLOWED_ORIGINS` defaults to the origin of `PUBLIC_WEB_URL`.
- In production, extension origins must be listed explicitly; in development any extension origin is accepted.
- Everything is read **at runtime**. The same image works anywhere, and the web app's CSP is generated from these values.
- `SESSION_SECRET`, `TURN_SHARED_SECRET`, `LIVEKIT_API_KEY` and `LIVEKIT_API_SECRET` are passed only to the signaling server process, not to the web app. Browsers receive time-limited TURN credentials (default validity: 1 hour).
- `TRUST_PROXY=true` assumes **exactly one** reverse proxy in front of the container. The client IP for rate limits is then the right-most `X-Forwarded-For` entry, the one that proxy added; entries to its left can be forged by clients. The web app's internal hop to the signaling server passes `X-Forwarded-For` through unchanged, so it does not count as a second proxy. If a CDN sits in front of your proxy (for example Cloudflare in front of CapRover), per-IP limits apply per CDN edge address instead.
- Without a reverse proxy (`TRUST_PROXY=false`, container port reached directly), the signaling server sees every connection coming from the web app on `127.0.0.1`, so all users share one set of per-IP limits. That is fine for a quick local try, not for production.

## 3. Docker Compose

```bash
cp .env.example .env            # edit as above; also set SESSION_SECRET and PUBLIC_WEB_URL
docker compose up -d --build    # the app on :3000 (PUBLISH_PORT changes the host port)
docker compose --profile turn up -d coturn   # optional: coturn on this host (Linux, host networking)
```

The Compose file sets `PUBLIC_SOCKET_URL` to `PUBLIC_WEB_URL`, which overrides the development value from `.env.example`. Put a TLS reverse proxy in front of port 3000.

The container runs as the unprivileged `node` user and restarts automatically. Its health check covers both processes (the server's `/health` and the web app's `/robots.txt`). To see the server's readiness and room counts, ask from inside the container:

```bash
docker compose exec app wget -qO- http://127.0.0.1:4000/ready
```

On `SIGTERM`, both processes receive the signal; the server closes its sockets and exits within 10 seconds. If either process exits on its own, the other is stopped and the container exits with an error, so Docker (or CapRover) restarts it.

### nginx example

```nginx
server {
  server_name vibe.example.com;
  listen 443 ssl http2;
  # ssl_certificate ...; ssl_certificate_key ...;

  location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_read_timeout 120s;   # longer than the Socket.IO ping interval (20 s)
  }
}
```

### Caddy example

```caddy
vibe.example.com {
  reverse_proxy 127.0.0.1:3000   # WebSocket upgrades work automatically
}
```

## 4. CapRover

Create **one** app, for example `vibe`.

1. _HTTP Settings_: enable HTTPS, set **Container HTTP Port** to `3000`, and turn on **Websocket Support**. Without it, rooms stay on "Connecting…".
2. _App Configs_: add the environment variables from section 2 (`TRUST_PROXY=true` is required behind CapRover's nginx). Keep **Instance Count = 1**.
3. _Deployment_: use the GitHub Actions workflow below, or deploy by hand.

### Deploying with GitHub Actions

`.github/workflows/deploy.yml` runs on every push to `main`, except when a push changes only the [desktop app](DESKTOP.md#ci-packaging-and-deployment). You can also start it by hand (_Actions_ → _Deploy (CapRover)_ → _Run workflow_) to pick the platform. It:

1. runs lint, typecheck and the unit tests;
2. builds the image for the chosen platform (`linux/arm64` by default and on every push; `linux/amd64` is the other choice) on a GitHub runner of that architecture, so nothing is emulated;
3. pushes `ghcr.io/<owner>/<repo>/vibe:<commit sha>` and `:latest` to the GitHub Container Registry;
4. deploys the commit's tag to the CapRover app.

One-time setup:

- In the repository, create the **`production` environment** (_Settings_ → _Environments_) with these secrets:

  | Secret               | Value                                                                            |
  | -------------------- | -------------------------------------------------------------------------------- |
  | `CAPROVER_SERVER`    | Your CapRover dashboard URL, e.g. `https://captain.example.com`                  |
  | `CAPROVER_APP_NAME`  | The app's name, e.g. `vibe`                                                      |
  | `CAPROVER_APP_TOKEN` | The app token (_Deployment_ tab → _Method 1: Official CLI_ → _Enable App Token_) |

- **Let CapRover pull from GHCR.** Packages pushed by a workflow are private by default. Either add `ghcr.io` under _Cluster_ → _Docker Registry Configuration_ with your GitHub username and a personal access token (classic) that has `read:packages`, or make the package public on GitHub.

Notes:

- Configuration lives in CapRover, not in the image, so the workflow needs no build arguments.
- `arm64` images build on GitHub's `ubuntu-24.04-arm` runners, which are free for public repositories. If the repository becomes private, check that your plan includes them, or switch the job back to `ubuntu-latest` with `docker/setup-qemu-action` (much slower, because the build is then emulated).
- The Docker layer cache (`type=gha`) skips `pnpm install` when the lockfile and package manifests have not changed.
- **Rollback:** every deployment keeps its own tag. Deploy an older one with `caprover deploy -a vibe -i ghcr.io/<owner>/<repo>/vibe:<older sha>`.
- Only one deployment runs at a time (`concurrency`), and a running one is never cancelled. If several pushes land while one is running, only the newest waits; the ones in between are skipped.
- Every deployment restarts the container and ends every active room, including pushes that only change docs.

### Deploying by hand

From the repository, use the captain-definition path `infrastructure/caprover/captain-definition`. It points at `infrastructure/docker/Dockerfile`, which expects the **repository root** as the build context.

If your CapRover version resolves `dockerfilePath` relative to the captain-definition file rather than the repository root, build and push the image yourself, then deploy it by name:

```bash
docker build -f infrastructure/docker/Dockerfile -t registry.example.com/vibe:1 .
docker push registry.example.com/vibe:1
caprover deploy -a vibe -i registry.example.com/vibe:1
```

Do **not** run coturn as a CapRover app: it needs a large UDP port range and host networking, which Docker Swarm services handle poorly. Run it on the CapRover host outside Swarm (`docker run --network host …`) or on a small separate VM.

## 5. TURN (coturn)

Without TURN, viewers behind symmetric NATs, carrier-grade NAT or strict firewalls cannot connect. `infrastructure/coturn/turnserver.conf` contains a hardened configuration:

- REST-API authentication (`use-auth-secret`): the Vibe server signs short-lived credentials with `TURN_SHARED_SECRET`.
- Relaying to private, loopback and link-local addresses is denied (prevents SSRF into your network).
- No TCP relaying to arbitrary hosts, no admin CLI, per-user and total allocation quotas, a bandwidth cap per session.

### Ports to open (firewall or security group)

| Port        | Protocol    | Purpose                                                                                                          |
| ----------- | ----------- | ---------------------------------------------------------------------------------------------------------------- |
| 3478        | UDP and TCP | STUN/TURN                                                                                                        |
| 5349        | TCP         | TURN over TLS (`turns:`), useful on networks that only allow 443-style traffic                                   |
| 49160–49200 | UDP         | Relay ports (`min-port`/`max-port`; widen for more concurrent viewers: each relayed viewer uses about two ports) |

### Steps

1. Run coturn on a host with a public IP. With Compose: `docker compose --profile turn up -d coturn` (Linux, host networking). The entrypoint (`infrastructure/coturn/entrypoint.sh`) appends `static-auth-secret`, `realm` and `external-ip` from `.env` to a private copy of the config, so the secret never appears on a command line.
2. If the host is behind 1:1 NAT (most cloud VMs), set `TURN_EXTERNAL_IP` to the public IP.
3. For `turns:`, mount a certificate and uncomment `cert`/`pkey` in `turnserver.conf`.
4. Set `TURN_URLS`, `TURN_SHARED_SECRET` and `TURN_REALM` on the Vibe app and restart it. When `STUN_URLS` is empty, the server also hands out `stun:` URLs for the same host.

### Checking TURN

Generate a test credential with the same scheme the server uses:

```bash
node -e 'const c=require("crypto");const u=`${Math.floor(Date.now()/1000)+3600}:test`;console.log(u, c.createHmac("sha1",process.argv[1]).update(u).digest("base64"))' "$TURN_SHARED_SECRET"
```

Enter the URL, username and password in the WebRTC "Trickle ICE" sample page and gather candidates. A `relay` candidate means TURN works. In Vibe, the viewer's statistics overlay shows **Connection: Relayed (TURN)** when a session uses it.

## 6. Calls of three or more (LiveKit)

Optional. Without it every call is peer to peer, which works but costs each member one upload per other member. With it, calls move to the LiveKit server once a third person joins ([CALLS.md](CALLS.md#calls-of-three-or-more-livekit)).

1. Get a LiveKit server: a [LiveKit Cloud](https://cloud.livekit.io) project, or a self-hosted `livekit-server` (it needs its own public UDP/TCP ports and TLS for `wss://`; follow LiveKit's deployment guide, it does not run inside the Vibe container).
2. Create an API key and secret for it.
3. Set on the Vibe app, then restart it:

   ```env
   LIVEKIT_URL=wss://<project>.livekit.cloud
   LIVEKIT_API_KEY=<key>
   LIVEKIT_API_SECRET=<secret>
   LIVEKIT_E2EE=false   # true: encrypt call media end to end, so LiveKit cannot see it
   ```

- All three must be set together; the server refuses to start with only some of them, or with a `LIVEKIT_URL` that is not `wss://` in production. Its start-up log says whether LiveKit is on (never the key or secret).
- The web app reads `LIVEKIT_URL` too, to allow it in its Content Security Policy (`connect-src`; for LiveKit Cloud, any `*.livekit.cloud` host, since it hands browsers regional servers).
- Calls on LiveKit send media through that server: see [SECURITY.md](SECURITY.md#calls-on-livekit) for what it can see. LiveKit Cloud bills by participant minutes; a call is on LiveKit only while it has three or more members (plus 15 s).

## 7. Browser extension

The extension compiles in the web-app and socket URLs, and its bridge content script only runs on that web origin. With the single-origin deployment, **both URLs are the same**. Build it once per deployment:

```bash
WXT_PUBLIC_WEB_URL=https://vibe.example.com \
WXT_PUBLIC_SOCKET_URL=https://vibe.example.com \
pnpm --filter @vibe/extension build      # → apps/extension/.output/chrome-mv3
pnpm --filter @vibe/extension zip        # → apps/extension/.output/vibe-<version>-chrome.zip
```

Extension builds made before the single-origin change request `/socket.io/` with a trailing slash, which the web app answers with a redirect that WebSockets cannot follow. Rebuild and reinstall them.

### Distributing

- **Unpacked (private groups):** share the `chrome-mv3` folder (or the zip, unpacked). Each person opens `chrome://extensions`, turns on Developer mode, and clicks _Load unpacked_.
- **Extension id:** an unpacked extension's id depends on its folder path unless the manifest has a `key`. For a stable id, generate a key pair, put the public key (base64, without PEM headers) in `WXT_EXTENSION_KEY` at build time, and add `chrome-extension://<id>` to `ALLOWED_EXTENSION_ORIGINS` on the server. The id is shown on `chrome://extensions`.
- **Updating:** rebuild with the same URLs and key, replace the folder, and click reload on `chrome://extensions` (or ask each person to). Unpacked extensions do not update automatically.

### Preparing for the Chrome Web Store

- Upload the zip from `pnpm --filter @vibe/extension zip`. The store assigns the id, so put it in `ALLOWED_EXTENSION_ORIGINS`.
- Permission justifications:
  - `storage`: session metadata, display name.
  - `offscreen`: keeps the room connection, tab capture and WebRTC alive outside the popup.
  - `tabCapture`: shares the current tab, only after a click in the popup.
  - `activeTab`: grants tab capture for the tab where the popup was opened.
  - Host access to `https://www.netflix.com/*`: playback sync.
  - The content script on your web origin: the web-app bridge.
- No remote code: everything is bundled at build time, with no `eval` and no CDN scripts.
- Provide a privacy policy. [SECURITY.md](SECURITY.md) describes the data handled.
- Single purpose: watch parties (Netflix sync and tab sharing to a Vibe room).

## 8. Operations

- **Logs** from both processes go to the container's stdout: the signaling server writes structured JSON (pino), the web app writes Next.js's plain-text lines, and the launcher prefixes its own messages with `vibe:`. Tokens, credentials, SDP and ICE candidates are redacted, and room and participant ids are shortened. `LOG_LEVEL=info` is a good default.
- **Restarts** end all active rooms; clients show the room as unavailable. Every deployment is a restart, so deploy during quiet times.
- **Scaling:** one container easily serves many small rooms, because media does not pass through it. Moving beyond one instance requires a shared `RoomRepository` (for example Redis) plus a Socket.IO adapter, and splitting the signaling server back out of this image.
- **Abuse limits:** see `apps/server/src/middleware/rate-limiter.ts`. Leave `IP_RATE_LIMIT_SCALE` at 1 in production.
