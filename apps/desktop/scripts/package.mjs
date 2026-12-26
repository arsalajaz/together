// pnpm package:desktop [--web-url https://vibe.example]
//
// macOS: dist/Vibe.app, signed "ad hoc", without an identity. Windows: dist/Vibe/Vibe.exe. Both
// also as a .zip file to pass on.
// For internal use: neither is signed for distribution.
//
// --web-url is the address of the Vibe that the app uses when nothing else is set. It becomes
// part of the program, so it must be public. The default is a local server.
import { spawnSync } from "node:child_process";
import { copyFileSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { binary, buildRelease, desktop, environment, fail, mac } from "./tools.mjs";

const options = process.argv.slice(2).filter((option) => option !== "--");
let address;
while (options.length) {
  const option = options.shift();
  if (option !== "--web-url" || !options.length) fail("Usage: package [--web-url <address>]");
  address = options.shift();
}
if (address !== undefined) {
  const url = URL.canParse(address) ? new URL(address) : null;
  if (!url || !["http:", "https:"].includes(url.protocol) || url.username || url.search) {
    fail("--web-url needs an http:// or https:// address.");
  }
}

const env = environment();
if (address) env.VIBE_DEFAULT_WEB_URL = address;
else delete env.VIBE_DEFAULT_WEB_URL;
await buildRelease(env);
if (readFileSync(binary("release")).includes(homedir())) {
  fail(`The app contains the path ${homedir()}, which would tell others about this computer.`);
}

const version = /^version = "(.+)"$/m.exec(readFileSync(join(desktop, "Cargo.toml"), "utf8"))[1];
const dist = join(desktop, "dist");
const name = `Vibe-${version}-${mac ? "macos" : "windows"}-${process.arch}.zip`;
const archive = join(dist, name);
rmSync(archive, { force: true });
const output = mac ? packageForMac() : packageForWindows();
console.info(`\nPackaged ${output} (${version}, ${process.arch}, ${address ?? "local server"})`);

function must(command, args) {
  const result = spawnSync(command, args, { encoding: "utf8", env });
  if (result.status !== 0) fail(`${command} failed: ${result.stderr || result.error}`);
  return result.stdout;
}

function packageForMac() {
  const app = join(dist, "Vibe.app");
  rmSync(app, { recursive: true, force: true });
  const contents = join(app, "Contents");
  mkdirSync(join(contents, "MacOS"), { recursive: true });
  mkdirSync(join(contents, "Resources"));
  const program = join(contents, "MacOS", "Vibe");
  copyFileSync(binary("release"), program);
  cpSync(join(desktop, "packaging", "Vibe.icns"), join(contents, "Resources", "Vibe.icns"));
  const info = readFileSync(join(desktop, "packaging", "Info.plist"), "utf8");
  writeFileSync(join(contents, "Info.plist"), info.replaceAll("$VERSION", version));
  must("plutil", ["-lint", join(contents, "Info.plist")]);
  // Everything it needs must be part of the system: nothing else is in the bundle.
  const foreign = must("otool", ["-L", program])
    .split("\n")
    .slice(1)
    .map((line) => line.trim())
    .filter((line) => line && !/^(\/System\/Library|\/usr\/lib)\//.test(line));
  if (foreign.length) fail(`The app needs libraries that are not in it:\n${foreign.join("\n")}`);
  must("codesign", ["--force", "--sign", "-", app]);
  must("codesign", ["--verify", "--strict", app]);
  must(program, ["--version"]);
  must("ditto", ["-c", "-k", "--keepParent", app, archive]);
  return app;
}

function packageForWindows() {
  // The C++ runtime is linked in (.cargo/config.toml); the rest belongs to Windows.
  const folder = join(dist, "Vibe");
  rmSync(folder, { recursive: true, force: true });
  mkdirSync(folder, { recursive: true });
  const program = join(folder, "Vibe.exe");
  copyFileSync(binary("release"), program);
  // Fails if Windows cannot load it.
  must(program, ["--version"]);
  // The `tar` that comes with Windows; one from Git may be first in the PATH and has no zip.
  const tar = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
  must(tar, ["-a", "-c", "-f", archive, "-C", dist, "Vibe"]);
  return folder;
}
