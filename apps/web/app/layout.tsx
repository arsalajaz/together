import type { Metadata, Viewport } from "next";
import { headers } from "next/headers";
import { connection } from "next/server";
import type { ReactNode } from "react";
import { Providers } from "@/components/providers";
import { readRuntimeConfig } from "@/lib/config";
import "./globals.css";

export const metadata: Metadata = {
  title: { default: "Together", template: "%s · Together" },
  description:
    "Private watch parties: synchronized Netflix playback and high-quality screen sharing.",
  referrer: "no-referrer",
};

export const viewport: Viewport = {
  colorScheme: "dark light",
  themeColor: [
    { media: "(prefers-color-scheme: dark)", color: "#16161d" },
    { media: "(prefers-color-scheme: light)", color: "#fbfbfe" },
  ],
};

export default async function RootLayout({ children }: { children: ReactNode }) {
  // Rendered per request: runtime configuration and CSP nonces cannot be baked in at build time.
  await connection();
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const config = readRuntimeConfig();
  return (
    <html lang="en" suppressHydrationWarning>
      <body className="min-h-dvh font-sans">
        <Providers config={config} nonce={nonce}>
          {children}
        </Providers>
      </body>
    </html>
  );
}
