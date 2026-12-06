// Serves the production build the same way the Docker image does: the standalone server plus
// the static assets Next leaves out of `.next/standalone`.
import { spawn } from "node:child_process";
import { cpSync, existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const appDir = join(dirname(fileURLToPath(import.meta.url)), "..");
const standaloneApp = join(appDir, ".next/standalone/apps/web");
if (!existsSync(join(standaloneApp, "server.js"))) {
  console.error("No standalone build found. Run `pnpm --filter @together/web build` first.");
  process.exit(1);
}
cpSync(join(appDir, ".next/static"), join(standaloneApp, ".next/static"), { recursive: true });
if (existsSync(join(appDir, "public")))
  cpSync(join(appDir, "public"), join(standaloneApp, "public"), { recursive: true });

const port = process.argv[2] ?? process.env.WEB_PORT ?? "3000";
const child = spawn(process.execPath, [join(standaloneApp, "server.js")], {
  stdio: "inherit",
  env: { ...process.env, PORT: port, HOSTNAME: process.env.HOSTNAME ?? "127.0.0.1" },
});
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => child.kill(signal));
child.on("exit", (code) => process.exit(code ?? 0));
