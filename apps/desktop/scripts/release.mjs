// What a release needs besides the packages. Runs on any system, also on Linux.
//
//   node apps/desktop/scripts/release.mjs new-key <file>
//     Once: makes the key that signs updates. The private half goes into <file>, which belongs in
//     a safe place outside of the repository, the public half into packaging/update-key.pub.
//
//   node apps/desktop/scripts/release.mjs check-tag <tag>
//     Fails if the tag is not that of the version in Cargo.toml.
//
//   node apps/desktop/scripts/release.mjs list <folder>
//     Writes <folder>/latest.json, the signed list of the packages in it. The private key is in
//     VIBE_UPDATE_PRIVATE_KEY. crates/vibe-update/src/release.rs reads the list.
import {
  createHash,
  createPrivateKey,
  createPublicKey,
  generateKeyPairSync,
  sign,
} from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";

const desktop = resolve(import.meta.dirname, "..");
const repository = resolve(desktop, "../..");
const publicKey = join(desktop, "packaging", "update-key.pub");
const read = (...path) => readFileSync(join(desktop, ...path), "utf8");
const version = /^version = "(.+)"$/m.exec(read("Cargo.toml"))[1];

function fail(message) {
  console.error(`\n${message}`);
  process.exit(1);
}

/** The 32 bytes that the app has, in Base64. */
function publicHalf(key) {
  const { x } = createPublicKey(key).export({ format: "jwk" });
  return Buffer.from(x, "base64url").toString("base64");
}

function newKey(file) {
  const path = resolve(file);
  if (!relative(repository, path).startsWith("..")) {
    fail("Keep the private key outside of the repository.");
  }
  if (existsSync(publicKey)) {
    fail(
      `${publicKey} is there already.\n` +
        "Apps that are installed trust only that key. With another one, they never update again.",
    );
  }
  const { privateKey } = generateKeyPairSync("ed25519");
  const text = privateKey.export({ type: "pkcs8", format: "pem" });
  // Never over another one, and for nobody else on this computer.
  writeFileSync(path, text, { flag: "wx", mode: 0o600 });
  writeFileSync(publicKey, `${publicHalf(privateKey)}\n`);
  console.info(`The private key is in ${path}. Keep a copy: without it there are no updates.`);
  console.info("Save its text as the secret VIBE_UPDATE_PRIVATE_KEY of the repository on GitHub.");
  console.info(`Commit ${relative(repository, publicKey)}.`);
}

function checkTag(tag) {
  const right = `desktop-v${version}`;
  if (tag !== right) fail(`The tag is ${tag}, but Cargo.toml has version ${version}: ${right}`);
}

/** What the app replaces itself with, what people install it from, and the oldest system. */
const KINDS = [
  {
    system: "macos",
    update: ".zip",
    installer: ".dmg",
    minimumSystem: () =>
      /LSMinimumSystemVersion<\/key>\s*<string>(.+)</.exec(read("packaging", "Info.plist"))[1],
  },
  {
    system: "windows",
    update: "-setup.exe",
    installer: "-setup.exe",
    minimumSystem: () => `10.0.${/AtLeastBuild} (\d+)/.exec(read("packaging", "windows.nsi"))[1]}`,
  },
];

function list(folder) {
  const secret = process.env.VIBE_UPDATE_PRIVATE_KEY;
  if (!secret) fail("VIBE_UPDATE_PRIVATE_KEY is not set.");
  const key = createPrivateKey(secret);
  if (publicHalf(key) !== readFileSync(publicKey, "utf8").trim()) {
    fail("VIBE_UPDATE_PRIVATE_KEY does not belong to packaging/update-key.pub.");
  }
  const files = {};
  const there = readdirSync(folder);
  for (const { system, update, installer, minimumSystem } of KINDS) {
    for (const arch of ["arm64", "x64"]) {
      const name = `Vibe-${version}-${system}-${arch}`;
      if (!there.includes(name + update)) continue;
      if (!there.includes(name + installer)) fail(`${name}${installer} is missing.`);
      const bytes = readFileSync(join(folder, name + update));
      files[`${system}-${arch}`] = {
        name: name + update,
        size: bytes.length,
        sha256: createHash("sha256").update(bytes).digest("hex"),
        minimumSystem: minimumSystem(),
        installer: name + installer,
      };
    }
  }
  if (!Object.keys(files).length) fail(`No packages of version ${version} in ${folder}.`);
  const signed = JSON.stringify({ format: 1, version, files });
  const signature = sign(null, Buffer.from(signed), key).toString("base64");
  writeFileSync(join(folder, "latest.json"), `${JSON.stringify({ signed, signature })}\n`);
  console.info(`Version ${version} for ${Object.keys(files).join(" and ")}`);
}

const [command, argument, ...rest] = process.argv.slice(2);
const commands = { "new-key": newKey, "check-tag": checkTag, list };
if (!Object.hasOwn(commands, command ?? "") || !argument || rest.length) {
  fail("Usage: release new-key <file> | check-tag <tag> | list <folder>");
}
commands[command](argument);
