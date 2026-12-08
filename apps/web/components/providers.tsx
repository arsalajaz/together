"use client";

import { TooltipProvider } from "@vibe/ui/components/tooltip";
import { ThemeProvider, useTheme } from "next-themes";
import { createContext, useContext, type CSSProperties, type ReactNode } from "react";
import { Toaster } from "sonner";
import type { RuntimeConfig } from "@/lib/config";

const RuntimeConfigContext = createContext<RuntimeConfig | null>(null);

export function useRuntimeConfig(): RuntimeConfig {
  const config = useContext(RuntimeConfigContext);
  if (!config) throw new Error("RuntimeConfigContext is missing");
  return config;
}

/** Sonner's colours, taken from the design tokens. */
const TOASTER_STYLE = {
  "--normal-bg": "var(--popover)",
  "--normal-text": "var(--popover-foreground)",
  "--normal-border": "var(--border)",
  "--border-radius": "var(--radius-xl)",
} as CSSProperties;

function ThemedToaster() {
  const { resolvedTheme } = useTheme();
  return (
    <Toaster
      theme={resolvedTheme === "light" ? "light" : "dark"}
      position="bottom-right"
      closeButton
      style={TOASTER_STYLE}
      toastOptions={{
        classNames: {
          toast: "font-sans shadow-xl backdrop-blur-xl",
          actionButton: "!bg-primary !text-primary-foreground !font-medium !rounded-full",
        },
      }}
    />
  );
}

export function Providers({
  config,
  nonce,
  children,
}: {
  config: RuntimeConfig;
  nonce?: string;
  children: ReactNode;
}) {
  return (
    <RuntimeConfigContext.Provider value={config}>
      <ThemeProvider
        attribute="class"
        defaultTheme="system"
        themes={["light", "dark"]}
        enableSystem
        nonce={nonce}
        disableTransitionOnChange
      >
        <TooltipProvider>
          {children}
          <ThemedToaster />
        </TooltipProvider>
      </ThemeProvider>
    </RuntimeConfigContext.Provider>
  );
}
