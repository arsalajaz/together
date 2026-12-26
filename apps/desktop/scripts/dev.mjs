// pnpm dev:desktop   the app, against a server that is running already
// pnpm dev:native    a local server, then the app
// pnpm dev:pair      a local server, then the app twice, for Alice and Bob
//
// Options: --synthetic uses test pictures and tones in place of devices; --release runs an
// optimized build; everything else goes to the app (see `vibe-desktop --help`).
import { setTimeout as wait } from "node:timers/promises";
import { join } from "node:path";
import { binary, environment, fail, repository, run, start } from "./tools.mjs";

const [mode, ...options] = process.argv.slice(2);
if (!["desktop", "native", "pair"].includes(mode)) fail("Use desktop, native or pair.");
const release = options.includes("--release");
const forApp = options.filter((option) => option !== "--release" && option !== "--");

const local = "http://localhost:4000";
const server = process.env.VIBE_SERVER_URL ?? process.env.VIBE_WEB_URL ?? local;

async function isReady() {
  try {
    const response = await fetch(new URL("/ready", local), { signal: AbortSignal.timeout(1_000) });
    return response.ok;
  } catch {
    return false;
  }
}

/** Ends the server when this script is gone, even if it was killed. */
const WITH_ITS_PARENT = "data:text/javascript,process.stdin.on('end',()=>process.exit()).resume()";

async function startServer() {
  if (server !== local) {
    fail(
      `VIBE_SERVER_URL or VIBE_WEB_URL is set: use "pnpm dev:desktop" to run against ${server}.`,
    );
  }
  if (await isReady()) {
    console.info(`Using the server that runs on ${local}.`);
    return;
  }
  console.info(`Starting a server on ${local}…`);
  const child = start(
    process.execPath,
    // The same as in `pnpm dev`, without reloading: that would end every room.
    // It reads `.env` itself: nothing from there reaches the app.
    [
      "--env-file-if-exists=../../.env",
      "--import",
      WITH_ITS_PARENT,
      "--import",
      "tsx",
      "src/index.ts",
    ],
    { cwd: join(repository, "apps/server"), stdio: ["pipe", "inherit", "inherit"] },
  );
  let gone = false;
  child.done.then(() => (gone = true));
  for (const deadline = Date.now() + 30_000; !(await isReady()); await wait(150)) {
    if (gone) fail("The server ended. Run `pnpm install` first, and see its message above.");
    if (Date.now() > deadline) fail("The server did not become ready.");
  }
}

const env = environment();
const build = ["build", "--locked", "-p", "vibe-desktop", "--features", "synthetic"];
if (release) build.push("--release");
await run("cargo", build, { env });
if (mode !== "desktop") await startServer();

const people = mode === "pair" ? ["Alice", "Bob"] : [];
const program = binary(release ? "release" : "debug");
const apps = people.length
  ? people.map((name, place) =>
      start(program, ["--profile", name, "--place", String(place), ...forApp]),
    )
  : [start(program, forApp)];
if (people.length) {
  console.info("Alice starts a room and copies the invitation. Bob pastes it and joins.");
}
const codes = await Promise.all(apps.map((app) => app.done));
process.exit(codes.find((code) => code !== 0) ?? 0);
