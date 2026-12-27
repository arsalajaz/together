// pnpm package:desktop [--web-url https://vibe.example] [--update-url https://files.example/]
//
// macOS: dist/Vibe.app, as a .zip file and as a disk image to install it from. Windows:
// dist/Vibe/Vibe.exe, as a .zip file and, if NSIS is there, as an installer.
//
// --web-url is the address of the Vibe that the app uses when nothing else is set. It becomes
// part of the program, so it must be public. The default is a local server.
//
// --update-url is the folder on the web where the app looks for newer versions of itself
// (release.mjs). Without it, the app never does.
//
// On a Mac, these variables say how it is signed. Without them it is signed "ad hoc", without an
// identity. Nothing signs the Windows app.
//   VIBE_SIGN_IDENTITY     The name of a certificate in the keychain
//   VIBE_NOTARY_KEY        The file of an App Store Connect API key, to let Apple notarize it.
//   VIBE_NOTARY_KEY_ID     This needs a "Developer ID Application" certificate
//   VIBE_NOTARY_ISSUER
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { binary, buildRelease, desktop, environment, fail, mac } from "./tools.mjs";

const options = process.argv.slice(2).filter((option) => option !== "--");
const given = {};
while (options.length) {
  const option = options.shift();
  if (!["--web-url", "--update-url"].includes(option) || !options.length) {
    fail("Usage: package [--web-url <address>] [--update-url <address>]");
  }
  const text = options.shift();
  const url = URL.canParse(text) ? new URL(text) : null;
  if (!url || !["http:", "https:"].includes(url.protocol) || url.username || url.search) {
    fail(`${option} needs an http:// or https:// address.`);
  }
  given[option] = url;
}
const address = given["--web-url"]?.href;
const updates = given["--update-url"];
if (updates && updates.protocol !== "https:" && updates.hostname !== "127.0.0.1") {
  fail("--update-url needs an https:// address.");
}
if (updates && !updates.pathname.endsWith("/")) updates.pathname += "/";

const env = environment();
// Never whatever happens to be set.
for (const name of ["VIBE_DEFAULT_WEB_URL", "VIBE_UPDATE_URL", "VIBE_UPDATE_KEY"]) delete env[name];
if (address) env.VIBE_DEFAULT_WEB_URL = address;
if (updates) {
  const key = join(desktop, "packaging", "update-key.pub");
  if (!existsSync(key)) {
    fail("There is no key for updates yet: node apps/desktop/scripts/release.mjs new-key <file>");
  }
  env.VIBE_UPDATE_URL = updates.href;
  env.VIBE_UPDATE_KEY = readFileSync(key, "utf8").trim();
}
await buildRelease(env);
if (readFileSync(binary("release")).includes(homedir())) {
  fail(`The app contains the path ${homedir()}, which would tell others about this computer.`);
}

const version = /^version = "(.+)"$/m.exec(readFileSync(join(desktop, "Cargo.toml"), "utf8"))[1];
const dist = join(desktop, "dist");
// release.mjs knows these names.
const name = `Vibe-${version}-${mac ? "macos" : "windows"}-${process.arch}`;
const archive = join(dist, `${name}.zip`);
const installer = join(dist, mac ? `${name}.dmg` : `${name}-setup.exe`);
rmSync(archive, { force: true });
rmSync(installer, { force: true });
const output = mac ? packageForMac() : packageForWindows();
const about = [version, process.arch, address ?? "local server"];
about.push(updates ? `updates from ${updates.host}` : "no updates");
console.info(`\nPackaged ${output} (${about.join(", ")})`);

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
  const identity = env.VIBE_SIGN_IDENTITY;
  if (identity) {
    const entitlements = join(desktop, "packaging", "Vibe.entitlements");
    const hardened = ["--options", "runtime", "--timestamp", "--entitlements", entitlements];
    must("codesign", ["--force", "--sign", identity, ...hardened, app]);
  } else {
    must("codesign", ["--force", "--sign", "-", app]);
  }
  must("codesign", ["--verify", "--strict", app]);
  must(program, ["--version"]);
  const pack = () => must("ditto", ["-c", "-k", "--keepParent", app, archive]);
  pack();
  if (notarize(archive, app)) pack();
  makeDiskImage(app);
  if (identity) must("codesign", ["--sign", identity, "--timestamp", installer]);
  notarize(installer, installer);
  return app;
}

/** Lets Apple check a file, and attaches the answer to what is in it. */
function notarize(file, target) {
  const { VIBE_NOTARY_KEY: key, VIBE_NOTARY_KEY_ID: id, VIBE_NOTARY_ISSUER: issuer } = env;
  if (!key) return false;
  if (!env.VIBE_SIGN_IDENTITY || !id || !issuer) {
    fail("VIBE_NOTARY_KEY also needs VIBE_NOTARY_KEY_ID, VIBE_NOTARY_ISSUER, VIBE_SIGN_IDENTITY.");
  }
  const account = ["--key", key, "--key-id", id, "--issuer", issuer];
  // Ends with an error only if it could not ask.
  const answer = must("xcrun", ["notarytool", "submit", file, ...account, "--wait"]);
  if (!/^\s*status: Accepted$/m.test(answer)) fail(`Apple did not accept it:\n${answer}`);
  must("xcrun", ["stapler", "staple", target]);
  return true;
}

/** Opens as a window with the app, and the folder to drag it to. */
function makeDiskImage(app) {
  const folder = mkdtempSync(join(tmpdir(), "vibe-image-"));
  try {
    // It becomes the root of the image, and is only for this person at first.
    chmodSync(folder, 0o755);
    must("ditto", [app, join(folder, "Vibe.app")]);
    symlinkSync("/Applications", join(folder, "Applications"));
    // Where the Finder keeps the size of the window and the places of the icons.
    cpSync(join(desktop, "packaging", "disk-image.DS_Store"), join(folder, ".DS_Store"));
    const about = ["-volname", "Vibe", "-srcfolder", folder, "-fs", "HFS+", "-format", "ULMO"];
    // The system's virus scanner can hold on to the image while it is being made, above all on
    // the computers of GitHub: "Resource busy". The next try works.
    for (let tries = 1; ; tries++) {
      const made = spawnSync("hdiutil", ["create", "-ov", ...about, installer], {
        encoding: "utf8",
      });
      if (made.status === 0) break;
      if (tries === 5) fail(`hdiutil failed: ${made.stderr || made.error}`);
      spawnSync("sleep", ["3"]);
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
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
  makeInstaller(program);
  return folder;
}

function makeInstaller(program) {
  const programs = process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)";
  const nsis = join(programs, "NSIS", "makensis.exe");
  if (!existsSync(nsis)) {
    console.warn("\nNo installer: it needs NSIS. winget install NSIS.NSIS");
    return;
  }
  const values = {
    VERSION: version,
    // Windows knows only numbers.
    NUMBERS: version.split("-")[0],
    PROGRAM: program,
    ICON: join(desktop, "packaging", "Vibe.ico"),
    OUTPUT: installer,
  };
  const defines = Object.entries(values).map(([name, value]) => `/D${name}=${value}`);
  must(nsis, ["/V2", "/WX", ...defines, join(desktop, "packaging", "windows.nsi")]);
}
