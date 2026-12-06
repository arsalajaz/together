import { existsSync } from "node:fs";
import path from "node:path";
import type { NextConfig } from "next";

const repoRoot = path.join(import.meta.dirname, "../..");

// One `.env` at the repository root configures the whole stack in development. Variables already
// set in the environment win; production containers receive their environment directly.
const rootEnv = path.join(repoRoot, ".env");
if (existsSync(rootEnv)) process.loadEnvFile(rootEnv);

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
};

export default nextConfig;
