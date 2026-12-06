# Deployment

A production deployment has four pieces:

| Piece             | How it runs                                                                              | Public endpoint                                             |
| ----------------- | ---------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Web app           | Docker image (`infrastructure/docker/web.Dockerfile`), Next.js standalone                | `https://together.example.com`                              |
| Signaling server  | Docker image (`infrastructure/docker/server.Dockerfile`), one self-contained Node bundle | `https://api.together.example.com` (HTTP + WebSocket)       |
| TURN relay        | coturn on a host with a public IP                                                        | `turn:turn.example.com:3478`, `turns:turn.example.com:5349` |
| Browser extension | Built per deployment, then installed unpacked or published                               | —                                                           |

> **Verification status:** the production builds (the server bundle and the Next.js standalone server) were built and run locally, and the end-to-end suite runs against them. The Docker images, the Compose file, CapRover and coturn were **not** exercised here because Docker was not available. Treat the first deployment as a test run.

## 1. Requirements

- **HTTPS for the web app and the server.** Browsers only allow screen capture on secure origins, and a page served over HTTPS can only open secure WebSockets (`wss://`).
- A reverse proxy that supports **WebSocket upgrades** for the server (CapRover, nginx, Caddy and Traefik all do).
- For participants on different networks: a **TURN server** reachable over UDP. TURN traffic cannot go through an HTTP reverse proxy.
- One server instance. Rooms live in memory: a restart ends all rooms, and several instances would not share rooms. See [DECISIONS.md](DECISIONS.md).

## 2. Configuration

Copy `.env.example` to `.env`. In production, set at least:

```env
NODE_ENV=production
PUBLIC_WEB_URL=https://together.example.com
PUBLIC_SOCKET_URL=https://api.together.example.com
SESSION_SECRET=<openssl rand -base64 48>
TRUST_PROXY=true
ALLOWED_EXTENSION_ORIGINS=chrome-extension://<your-extension-id>

TURN_URLS=turn:turn.example.com:3478?transport=udp,turn:turn.example.com:3478?transport=tcp,turns:turn.example.com:5349?transport=tcp
TURN_SHARED_SECRET=<openssl rand -hex 32>
TURN_REALM=turn.example.com
```

- The server refuses to start in production without a `SESSION_SECRET` of at least 32 characters.
- `ALLOWED_ORIGINS` defaults to the origin of `PUBLIC_WEB_URL`.
- In production, extension origins must be listed explicitly; in development any extension origin is accepted.
- The web app reads `PUBLIC_WEB_URL` and `PUBLIC_SOCKET_URL` **at runtime**. The same image works anywhere, and its CSP is generated from them.
- `TURN_SHARED_SECRET` never leaves the server. Browsers receive time-limited credentials (default validity: 1 hour).
- `TRUST_PROXY=true` assumes **exactly one** reverse proxy in front of the server. The client IP for rate limits is then the right-most `X-Forwarded-For` entry, the one that proxy added; entries to its left can be forged by clients. If a CDN sits in front of your proxy (for example Cloudflare in front of CapRover), per-IP limits apply per CDN edge address instead. Leave `TRUST_PROXY=false` when the server is reached directly.

## 3. Docker Compose

```bash
cp .env.example .env            # edit as above
docker compose up -d --build    # web on :3000, server on :4000
docker compose --profile turn up -d coturn   # optional: coturn on this host (Linux, host networking)
```

Put a TLS reverse proxy in front of ports 3000 and 4000. Both containers run as the unprivileged `node` user, restart automatically, and expose health checks:

- server: `GET /health` (liveness) and `GET /ready` (readiness, with room and connection counts)
- web: `GET /robots.txt`

On `SIGTERM` the server stops accepting connections, closes sockets and exits within 10 seconds.

### nginx example

```nginx
server {
  server_name api.together.example.com;
  listen 443 ssl http2;
  # ssl_certificate ...; ssl_certificate_key ...;

  location / {
    proxy_pass http://127.0.0.1:4000;
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_read_timeout 120s;   # longer than the Socket.IO ping interval (20 s)
  }
}

server {
  server_name together.example.com;
  listen 443 ssl http2;
  location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
  }
}
```

### Caddy example

```caddy
together.example.com {
  reverse_proxy 127.0.0.1:3000
}
api.together.example.com {
  reverse_proxy 127.0.0.1:4000   # WebSocket upgrades work automatically
}
```

## 4. CapRover

Create two apps, for example `together-server` and `together-web`.

**Server app**

1. _HTTP Settings_: enable HTTPS, set **Container HTTP Port** to `4000`, and turn on **Websocket Support**.
2. _App Configs_: add the environment variables from section 2 (`TRUST_PROXY=true` is required behind CapRover's nginx). Keep **Instance Count = 1**.
3. _Deployment_: deploy from the repository with the captain-definition path `infrastructure/caprover/server/captain-definition`. It points at `infrastructure/docker/server.Dockerfile`, which expects the **repository root** as the build context.

**Web app**

1. _HTTP Settings_: enable HTTPS and set **Container HTTP Port** to `3000`.
2. _App Configs_: `PUBLIC_WEB_URL` and `PUBLIC_SOCKET_URL`.
3. _Deployment_: captain-definition path `infrastructure/caprover/web/captain-definition`.

If your CapRover version resolves `dockerfilePath` relative to the captain-definition file rather than the repository root, use the image method instead. Build and push the images yourself, then deploy by image name:

```bash
docker build -f infrastructure/docker/server.Dockerfile -t registry.example.com/together-server:1 .
docker build -f infrastructure/docker/web.Dockerfile    -t registry.example.com/together-web:1 .
docker push registry.example.com/together-server:1 && docker push registry.example.com/together-web:1
caprover deploy -a together-server -i registry.example.com/together-server:1
caprover deploy -a together-web    -i registry.example.com/together-web:1
```

Do **not** run coturn as a CapRover app: it needs a large UDP port range and host networking, which Docker Swarm services handle poorly. Run it on the CapRover host outside Swarm (`docker run --network host …`) or on a small separate VM.

## 5. TURN (coturn)

Without TURN, viewers behind symmetric NATs, carrier-grade NAT or strict firewalls cannot connect. `infrastructure/coturn/turnserver.conf` contains a hardened configuration:

- REST-API authentication (`use-auth-secret`): the Together server signs short-lived credentials with `TURN_SHARED_SECRET`.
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
4. Set `TURN_URLS`, `TURN_SHARED_SECRET` and `TURN_REALM` for the Together server and restart it. When `STUN_URLS` is empty, the server also hands out `stun:` URLs for the same host.

### Checking TURN

Generate a test credential with the same scheme the server uses:

```bash
node -e 'const c=require("crypto");const u=`${Math.floor(Date.now()/1000)+3600}:test`;console.log(u, c.createHmac("sha1",process.argv[1]).update(u).digest("base64"))' "$TURN_SHARED_SECRET"
```

Enter the URL, username and password in the WebRTC "Trickle ICE" sample page and gather candidates. A `relay` candidate means TURN works. In Together, the viewer's statistics overlay shows **Connection: Relayed (TURN)** when a session uses it.

## 6. Browser extension

The extension compiles in the web-app and server URLs, and its bridge content script only runs on that web origin. **Build it once per deployment:**

```bash
WXT_PUBLIC_WEB_URL=https://together.example.com \
WXT_PUBLIC_SOCKET_URL=https://api.together.example.com \
pnpm --filter @together/extension build      # → apps/extension/.output/chrome-mv3
pnpm --filter @together/extension zip        # → apps/extension/.output/together-<version>-chrome.zip
```

### Distributing

- **Unpacked (private groups):** share the `chrome-mv3` folder (or the zip, unpacked). Each person opens `chrome://extensions`, turns on Developer mode, and clicks _Load unpacked_.
- **Extension id:** an unpacked extension's id depends on its folder path unless the manifest has a `key`. For a stable id, generate a key pair, put the public key (base64, without PEM headers) in `WXT_EXTENSION_KEY` at build time, and add `chrome-extension://<id>` to `ALLOWED_EXTENSION_ORIGINS` on the server. The id is shown on `chrome://extensions`.
- **Updating:** rebuild with the same URLs and key, replace the folder, and click reload on `chrome://extensions` (or ask each person to). Unpacked extensions do not update automatically.

### Preparing for the Chrome Web Store

- Upload the zip from `pnpm --filter @together/extension zip`. The store assigns the id, so put it in `ALLOWED_EXTENSION_ORIGINS`.
- Permission justifications:
  - `storage`: session metadata, display name.
  - `offscreen`: keeps the room connection, tab capture and WebRTC alive outside the popup.
  - `tabCapture`: shares the current tab, only after a click in the popup.
  - `activeTab`: grants tab capture for the tab where the popup was opened.
  - Host access to `https://www.netflix.com/*`: playback sync.
  - The content script on your web origin: the web-app bridge.
- No remote code: everything is bundled at build time, with no `eval` and no CDN scripts.
- Provide a privacy policy. [SECURITY.md](SECURITY.md) describes the data handled.
- Single purpose: watch parties (Netflix sync and tab sharing to a Together room).

## 7. Operations

- **Logs** are structured JSON (pino) on stdout. Tokens, credentials, SDP and ICE candidates are redacted, and room and participant ids are shortened. `LOG_LEVEL=info` is a good default.
- **Restarts** end all active rooms; clients show the room as unavailable. Deploy during quiet times.
- **Scaling:** one instance easily serves many small rooms, because media does not pass through it. Moving beyond one instance requires a shared `RoomRepository` (for example Redis) plus a Socket.IO adapter.
- **Abuse limits:** see `apps/server/src/middleware/rate-limiter.ts`. Leave `IP_RATE_LIMIT_SCALE` at 1 in production.
