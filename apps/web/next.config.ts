import { existsSync } from "node:fs";
import path from "node:path";
import type { NextConfig } from "next";

const repoRoot = path.join(import.meta.dirname, "../..");

// One `.env` at the repository root configures the whole stack in development. Variables already
// set in the environment win; production containers receive their environment directly.
const rootEnv = path.join(repoRoot, ".env");
if (existsSync(rootEnv)) process.loadEnvFile(rootEnv);

// The signaling server as seen from this process. `/socket.io` on the web origin is proxied to it,
// WebSocket upgrades included, so one domain serves both (docs/DECISIONS.md, D26). Rewrites are
// fixed at build time: the Docker image runs the server on 127.0.0.1:4000 next to the web app.
const socketUpstream = `http://127.0.0.1:${process.env.SERVER_PORT ?? 4000}`;

const nextConfig: NextConfig = {
  output: "standalone",
  // Trace workspace packages from the monorepo root for the standalone build.
  outputFileTracingRoot: repoRoot,
  poweredByHeader: false,
  reactStrictMode: true,
  transpilePackages: [
    "@together/shared",
    "@together/socket-client",
    "@together/ui",
    "@together/webrtc",
  ],
  // `/socket.io` is SOCKET_PATH in @together/shared (not imported: this file runs before the
  // workspace packages are transpiled). Clients request it without a trailing slash.
  async rewrites() {
    return [{ source: "/socket.io", destination: `${socketUpstream}/socket.io` }];
  },
};

export default nextConfig;
