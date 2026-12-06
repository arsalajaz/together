"use client";

import { Button } from "@together/ui/components/button";
import { Tooltip } from "@together/ui/components/tooltip";
import { MoonIcon, SunIcon } from "lucide-react";
import { useTheme } from "next-themes";

export function ThemeToggle() {
  const { resolvedTheme, setTheme } = useTheme();
  const dark = resolvedTheme !== "light";
  return (
    <Tooltip content={dark ? "Light theme" : "Dark theme"}>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label="Toggle theme"
        data-testid="theme-toggle"
        onClick={() => setTheme(dark ? "light" : "dark")}
      >
        {dark ? <SunIcon /> : <MoonIcon />}
      </Button>
    </Tooltip>
  );
}
