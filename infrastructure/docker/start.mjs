// Entry point of the Together image: runs the signaling server and the web app side by side.
//
// Only the web app listens publicly (PORT, default 3000). It proxies `/socket.io` to the signaling
// server, which listens on 127.0.0.1 inside the container (rewrite in apps/web/next.config.ts).
// SIGTERM and SIGINT are forwarded to both processes. If either one exits on its own, the other is
// stopped and the container exits with an error, so the platform restarts it.
import { spawn } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

/** Must match the rewrite target compiled into the web build (127.0.0.1:4000 by default). */
const SIGNALING_PORT = "4000";
/** Server-only secrets the web process has no use for. */
const SERVER_SECRETS = ["SESSION_SECRET", "TURN_SHARED_SECRET"];

const root = dirname(fileURLToPath(import.meta.url));
const webPort = process.env.PORT || "3000";
if (webPort === SIGNALING_PORT) {
  console.error(`together: PORT=${webPort} is reserved for the internal signaling server.`);
  process.exit(1);
}

const children = new Map();
let stopping = false;
let exitCode = 0;

function start(name, args, env) {
  const child = spawn(process.execPath, args, { cwd: root, env, stdio: "inherit" });
  children.set(name, child);
  child.on("exit", (code, signal) => {
    children.delete(name);
    if (!stopping) {
      console.error(
        `together: ${name} exited (${signal ?? `code ${code}`}); stopping the container.`,
      );
      exitCode = 1;
      stop("SIGTERM");
    }
    if (children.size === 0) process.exit(exitCode);
  });
}

function stop(signal) {
  stopping = true;
  for (const child of children.values()) child.kill(signal);
}

for (const signal of ["SIGTERM", "SIGINT"]) {
  process.on(signal, () => {
    if (!stopping) stop(signal);
  });
}

start("signaling server", ["--enable-source-maps", join(root, "signaling/index.js")], {
  ...process.env,
  SERVER_HOST: "127.0.0.1",
  SERVER_PORT: SIGNALING_PORT,
});

const webEnv = { ...process.env, HOSTNAME: "0.0.0.0", PORT: webPort };
for (const name of SERVER_SECRETS) delete webEnv[name];
start("web app", [join(root, "apps/web/server.js")], webEnv);
