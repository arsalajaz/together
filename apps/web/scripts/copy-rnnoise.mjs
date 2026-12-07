// Copies RNNoise's AudioWorklet and WebAssembly builds (background noise reduction in calls) into
// public/rnnoise, where the browser loads them. Runs before `next dev` and `next build`; the copies
// are not committed. They are resolved through @together/webrtc, which depends on the library,
// so the files always match the version its code was written for.
import { copyFileSync, mkdirSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const appDir = join(dirname(fileURLToPath(import.meta.url)), "..");
const webrtc = createRequire(join(appDir, "../../packages/webrtc/package.json"));
const library = "@sapphi-red/web-noise-suppressor";
const outDir = join(appDir, "public/rnnoise");

const files = {
  "rnnoise-worklet.js": webrtc.resolve(`${library}/rnnoiseWorklet.js`),
  "rnnoise.wasm": webrtc.resolve(`${library}/rnnoise.wasm`),
  "rnnoise_simd.wasm": webrtc.resolve(`${library}/rnnoise_simd.wasm`),
};
// The package root, from a file at dist/<name>.
const packageDir = join(dirname(files["rnnoise.wasm"]), "..");

mkdirSync(outDir, { recursive: true });
for (const [name, source] of Object.entries(files)) copyFileSync(source, join(outDir, name));
copyFileSync(join(packageDir, "LICENSE"), join(outDir, "LICENSE"));
