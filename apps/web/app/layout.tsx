import type { Metadata, Viewport } from "next";
import { Inter } from "next/font/google";
import { headers } from "next/headers";
import { connection } from "next/server";
import type { ReactNode } from "react";
import { Providers } from "@/components/providers";
import { readRuntimeConfig } from "@/lib/config";
import "./globals.css";

// The fallback after the system font (SF Pro on Apple devices): downloaded at build time and
// served from this app, never from Google. Not preloaded, so devices with SF Pro never fetch it.
const body = Inter({
  subsets: ["latin"],
  variable: "--font-body",
  display: "swap",
  preload: false,
});

export const metadata: Metadata = {
  title: { default: "Vibe", template: "%s · Vibe" },
  description:
    "Your living room, wherever you are: a private room to watch something with friends, share a screen or sync Netflix, and talk while you watch.",
  referrer: "no-referrer",
};

export const viewport: Viewport = {
  colorScheme: "dark light",
  themeColor: [
    { media: "(prefers-color-scheme: dark)", color: "#101012" },
    { media: "(prefers-color-scheme: light)", color: "#faf6f4" },
  ],
};

export default async function RootLayout({ children }: { children: ReactNode }) {
  // Rendered per request: runtime configuration and CSP nonces cannot be baked in at build time.
  await connection();
  const nonce = (await headers()).get("x-nonce") ?? undefined;
  const config = readRuntimeConfig();
  return (
    <html lang="en" className={body.variable} suppressHydrationWarning>
      <body className="min-h-dvh font-sans">
        <Providers config={config} nonce={nonce}>
          {children}
        </Providers>
      </body>
    </html>
  );
}
