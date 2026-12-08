"use client";

import { Button } from "@vibe/ui/components/button";
import { Tooltip } from "@vibe/ui/components/tooltip";
import { MoonIcon, SunIcon } from "lucide-react";
import { useTheme } from "next-themes";

export function ThemeToggle() {
  const { resolvedTheme, setTheme } = useTheme();
  const dark = resolvedTheme !== "light";
  return (
    // The tooltip only renders once opened, after hydration, so it may read the theme.
    <Tooltip content={dark ? "Light theme" : "Dark theme"}>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label="Toggle theme"
        data-testid="theme-toggle"
        onClick={() => setTheme(dark ? "light" : "dark")}
      >
        {/* The server can't know the theme, so both icons render and CSS picks one:
            choosing in JS would make the server and client HTML differ. */}
        <SunIcon className="hidden dark:block" />
        <MoonIcon className="dark:hidden" />
      </Button>
    </Tooltip>
  );
}
