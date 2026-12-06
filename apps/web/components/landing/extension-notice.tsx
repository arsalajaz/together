"use client";

import { CheckCircle2Icon, PuzzleIcon } from "lucide-react";
import { useEffect } from "react";
import { detectExtension } from "@/services/extension-service";
import { useExtensionStore } from "@/stores/extension-store";

export function ExtensionNotice() {
  const installed = useExtensionStore((s) => s.installed);
  useEffect(() => {
    void detectExtension();
  }, []);

  if (installed) {
    return (
      <p className="flex items-center gap-2 text-sm text-success" data-testid="extension-installed">
        <CheckCircle2Icon className="size-4" /> The Together extension is installed.
      </p>
    );
  }
  return (
    <div className="flex gap-3 text-sm text-muted-foreground">
      <PuzzleIcon className="mt-0.5 size-4 shrink-0 text-primary" />
      <p>
        Netflix Party and one-click tab sharing need the Together browser extension for Chrome.
        Build it with{" "}
        <code className="rounded bg-muted px-1 py-0.5 text-xs">
          pnpm --filter @together/extension build
        </code>{" "}
        and load{" "}
        <code className="rounded bg-muted px-1 py-0.5 text-xs">
          apps/extension/.output/chrome-mv3
        </code>{" "}
        as an unpacked extension (see{" "}
        <span className="font-medium text-foreground">docs/DEVELOPMENT.md</span>). Viewers watching
        a screen share don’t need it.
      </p>
    </div>
  );
}
