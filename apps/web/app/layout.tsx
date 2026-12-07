import type { Metadata, Viewport } from "next";
import { Figtree, Fraunces } from "next/font/google";
import { headers } from "next/headers";
import { connection } from "next/server";
import type { ReactNode } from "react";
import { Providers } from "@/components/providers";
import { readRuntimeConfig } from "@/lib/config";
import "./globals.css";

// Downloaded at build time and served from this app: no requests to Google at runtime.
const heading = Fraunces({
  subsets: ["latin"],
  axes: ["SOFT", "opsz"],
  variable: "--font-heading",
  display: "swap",
});
const body = Figtree({ subsets: ["latin"], variable: "--font-body", display: "swap" });

export const metadata: Metadata = {
  title: { default: "Together", template: "%s · Together" },
  description:
    "Movie night with friends, wherever they are: a private room to share a screen or sync Netflix, and talk while you watch.",
  referrer: "no-referrer",
};

export const viewport: Viewport = {
  colorScheme: "dark light",
  themeColor: [
    { media: "(prefers-color-scheme: dark)", color: "#140e0b" },
    { media: "(prefers-color-scheme: light)", color: "#fbf6ee" },
  ],
};

export default async function RootLayout({ children }: { children: ReactNode }) {
  // Rendered per request: runtime configuration and CSP nonces cannot be baked in at build time.
  await connection();
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const config = readRuntimeConfig();
  return (
    <html lang="en" className={`${heading.variable} ${body.variable}`} suppressHydrationWarning>
      <body className="min-h-dvh font-sans">
        <Providers config={config} nonce={nonce}>
          {children}
        </Providers>
      </body>
    </html>
  );
}
