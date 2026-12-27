// Installs what package.mjs made on Windows, updates it while it runs, and removes it again.
// Only for CI: it would do the same to the Vibe of whoever starts it.
import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, readdirSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { desktop, fail, windows } from "./tools.mjs";

if (!windows || !process.env.CI) fail("This is for CI on Windows only.");

const dist = join(desktop, "dist");
const setup = readdirSync(dist).find((name) => name.endsWith("-setup.exe"));
if (!setup) fail("There is no installer. Run package.mjs first.");
const folder = join(process.env.LOCALAPPDATA, "Programs", "Vibe");
const program = join(folder, "Vibe.exe");
const shortcut = join(process.env.APPDATA, "Microsoft/Windows/Start Menu/Programs/Vibe.lnk");
const entry = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Vibe";

function ensure(fact, what) {
  if (!fact) fail(`Wrong: ${what}`);
  console.info(`ok: ${what}`);
}
const run = (command, ...args) => spawnSync(command, args, { encoding: "utf8", timeout: 90_000 });
const install = (...args) => run(join(dist, setup), "/S", ...args).status;
const isListed = () => run("reg", "query", entry, "/v", "DisplayVersion").status === 0;
const isNew = () => statSync(program).size === statSync(join(dist, "Vibe", "Vibe.exe")).size;

ensure(install() === 0, "it installs without a window");
ensure(isNew() && run(program, "--version").status === 0, "the app is there and starts");
ensure(existsSync(shortcut), "it is in the Start menu");
ensure(isListed(), "Windows lists it as installed");

// In place of an older version that takes three seconds to end.
rmSync(shortcut);
copyFileSync(process.execPath, program);
const old = spawn(program, ["-e", "setTimeout(() => {}, 3000)"], { stdio: "ignore" });
const ended = new Promise((done) => old.on("exit", done));
await new Promise((started, failed) => old.on("spawn", started).on("error", failed));
ensure(!isNew(), "an older version runs");
ensure(install("/UPDATE") === 0, "the update waits until the app has ended");
await ended;
ensure(isNew(), "the new version is there");
ensure(!existsSync(shortcut), "a shortcut that somebody removed stays away");

run(join(folder, "Uninstall.exe"), "/S");
// It goes on in a copy of itself.
for (let tries = 0; existsSync(folder) && tries < 60; tries++) await wait(250);
ensure(!existsSync(folder) && !isListed(), "nothing is left of it");
