import { defineConfig } from "tsup";

/**
 * Produces a self-contained `dist/index.js` (all dependencies bundled) so the production image
 * needs no node_modules. pino-pretty (development only, loaded by name through a pino transport)
 * stays external and is never used in production.
 */
export default defineConfig({
  entry: ["src/index.ts"],
  format: ["esm"],
  platform: "node",
  target: "node22",
  outDir: "dist",
  clean: true,
  sourcemap: true,
  noExternal: [/.*/],
  external: ["pino-pretty", "bufferutil", "utf-8-validate"],
  // Bundled CommonJS dependencies call require(); provide it in the ESM output.
  banner: {
    js: "import { createRequire as __createRequire } from 'node:module'; const require = __createRequire(import.meta.url);",
  },
});
