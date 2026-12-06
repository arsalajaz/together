import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "wxt";

/** Trusted web-app origin: the only site the bridge content script runs on. */
function webOrigin(): string {
  const url = process.env.WXT_PUBLIC_WEB_URL ?? "http://localhost:3000";
  return new URL(url).origin;
}

export default defineConfig({
  // Separate output directories let tests build against other URLs without touching dev builds.
  outDir: process.env.WXT_OUT_DIR ?? ".output",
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
    // Content-script matches are static manifest data: point the bridge at the configured origin.
    "build:manifestGenerated": (_wxt, manifest) => {
      for (const script of manifest.content_scripts ?? []) {
        if (script.js?.some((file) => file.includes("webapp-bridge")))
          script.matches = [`${webOrigin()}/*`];
      }
    },
  },
  vite: () => ({ plugins: [tailwindcss()] }),
});
