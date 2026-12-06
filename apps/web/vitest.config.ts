import path from "node:path";
import { defineConfig } from "vitest/config";

// Unit tests only. Browser end-to-end tests in e2e/ run with Playwright (`pnpm test:e2e`).
export default defineConfig({
  resolve: { alias: { "@": path.join(import.meta.dirname) } },
  test: {
    include: ["test/**/*.test.ts"],
    environment: "node",
  },
});
