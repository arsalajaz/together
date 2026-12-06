import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "wxt";

/** Trusted web-app origin: the only site the bridge content script runs on. */
function webOrigin(): URL {
  return new URL(process.env.WXT_PUBLIC_WEB_URL ?? "http://localhost:3000");
}

/**
 * Match pattern for the bridge content script. Builds use the exact origin. In `wxt` dev, WXT
 * registers content scripts itself and reloads matching tabs with a pattern parser that rejects
 * ports, so dev uses the port-free form (Chrome applies it to every port of the host). The bridge
 * still checks `location.origin` at runtime and does nothing on any other origin.
 */
function bridgeMatch(dev: boolean): string {
  const origin = webOrigin();
  return dev ? `${origin.protocol}//${origin.hostname}/*` : `${origin.origin}/*`;
}

export default defineConfig({
  // Separate output directories let tests build against other URLs without touching dev builds.
  outDir: process.env.WXT_OUT_DIR ?? ".output",
  // WXT's dev server defaults to port 3000, which the web app uses.
  dev: { server: { port: Number(process.env.WXT_DEV_PORT ?? 3200) } },
  modules: ["@wxt-dev/module-react"],
  manifestVersion: 3,
  manifest: () => ({
    name: "Together",
    description: "Watch Netflix in sync with friends and share browser tabs to a Together room.",
    minimum_chrome_version: "116",
    // storage: session metadata; offscreen: socket, capture and WebRTC host;
    // tabCapture + activeTab: share the tab the popup was opened on, after a click.
    permissions: ["storage", "offscreen", "tabCapture", "activeTab"],
    host_permissions: ["https://www.netflix.com/*"],
    action: { default_title: "Together" },
    // Optional fixed key for a stable extension id (see docs/DEPLOYMENT.md).
    ...(process.env.WXT_EXTENSION_KEY ? { key: process.env.WXT_EXTENSION_KEY } : {}),
  }),
  hooks: {
    // Point the bridge at the configured origin. Setting it on the entrypoint (not the generated
    // manifest) also covers dev mode, where WXT registers content scripts from these options.
    "entrypoints:resolved": (wxt, entrypoints) => {
      for (const entry of entrypoints) {
        if (entry.type === "content-script" && entry.name === "webapp-bridge")
          entry.options.matches = [bridgeMatch(wxt.config.command === "serve")];
      }
    },
  },
  vite: () => ({ plugins: [tailwindcss()] }),
});
