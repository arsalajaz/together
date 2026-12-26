// Shared by the desktop scripts. Plain Node, no shell: works the same on macOS and Windows.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { delimiter, join, resolve } from "node:path";

export const desktop = resolve(import.meta.dirname, "..");
export const repository = resolve(desktop, "../..");
export const mac = process.platform === "darwin";
export const windows = process.platform === "win32";

export function fail(message) {
  console.error(`\n${message}`);
  process.exit(1);
}

if (!mac && !windows) fail("The desktop app is for macOS and Windows.");

/** Whether a program links against an SDK. `undefined` stands for the system's default one. */
function links(sdk) {
  const folder = mkdtempSync(join(tmpdir(), "vibe-sdk-"));
  try {
    const source = join(folder, "main.c");
    writeFileSync(source, "int main(void) { return 0; }\n");
    const env = sdk ? { ...process.env, SDKROOT: sdk } : process.env;
    const args = [source, "-framework", "AppKit", "-o", join(folder, "main")];
    return spawnSync("clang", args, { env, stdio: "ignore" }).status === 0;
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** The environment for Cargo. */
export function environment() {
  const env = { ...process.env };
  // Rustup changes the PATH of new shells only.
  const bin = join(homedir(), ".cargo", "bin");
  const path = Object.keys(env).find((name) => name.toUpperCase() === "PATH") ?? "PATH";
  env[path] = [env[path], bin].filter(Boolean).join(delimiter);
  // After an update, the Command Line Tools can have an SDK that is newer than their linker.
  // Their `MacOSX.sdk` is the one that belongs to it.
  if (mac && !env.SDKROOT && !links()) {
    const root = spawnSync("xcode-select", ["-p"], { encoding: "utf8" }).stdout?.trim();
    const matching = root && join(root, "SDKs", "MacOSX.sdk");
    if (!matching || !existsSync(matching) || !links(matching)) {
      fail("Programs can't be linked. Install the Command Line Tools: xcode-select --install");
    }
    env.SDKROOT = matching;
  }
  return env;
}

const children = new Set();

function stopChildren() {
  for (const child of children) child.kill();
}
// Whatever ends this script also ends what it started.
process.on("exit", stopChildren);
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  process.on(signal, () => process.exit(signal === "SIGINT" ? 130 : 143));
}

/** Starts a program that shares this terminal. */
export function start(command, args, options = {}) {
  const child = spawn(command, args, { stdio: "inherit", cwd: desktop, ...options });
  children.add(child);
  child.done = new Promise((done) => {
    child.on("error", (error) => {
      children.delete(child);
      if (error.code === "ENOENT" && command === "cargo") {
        fail("Rust is missing. Install it from https://rustup.rs, then run this again.");
      }
      console.error(`${command} did not start: ${error.message}`);
      done(1);
    });
    child.on("exit", (code) => {
      children.delete(child);
      done(code ?? 1);
    });
  });
  return child;
}

/** Runs a program and goes on only if it succeeded. */
export async function run(command, args, options) {
  const code = await start(command, args, options).done;
  if (code !== 0) process.exit(code);
}

/** Builds what is handed to others: optimized, and without the folders of this computer. */
export async function buildRelease(env) {
  const about = spawnSync("rustc", ["-vV"], { encoding: "utf8", env, cwd: desktop }).stdout;
  const host = /^host: (.+)$/m.exec(about ?? "")?.[1];
  if (!host) fail("Rust is missing. Install it from https://rustup.rs, then run this again.");
  const cargo = env.CARGO_HOME ?? join(homedir(), ".cargo");
  const neutral = [
    `--remap-path-prefix=${cargo}=/cargo`,
    `--remap-path-prefix=${desktop}=/vibe`,
    `--remap-path-prefix=${homedir()}=/home`,
  ];
  // Joined with the flags in .cargo/config.toml. RUSTFLAGS would replace them.
  const flags = `target.${host}.rustflags=${JSON.stringify(neutral)}`;
  const args = ["build", "--release", "--locked", "-p", "vibe-desktop", "--config", flags];
  await run("cargo", args, { env });
}

export function binary(profile) {
  return join(desktop, "target", profile, windows ? "vibe-desktop.exe" : "vibe-desktop");
}
