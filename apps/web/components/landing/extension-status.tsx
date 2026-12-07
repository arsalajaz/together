"use client";

import { CheckCircle2Icon } from "lucide-react";
import { useEffect } from "react";
import { detectExtension } from "@/services/extension-service";
import { useExtensionStore } from "@/stores/extension-store";

/** "You already have it", once detected. Nothing while unknown or missing. */
export function ExtensionStatus() {
  const installed = useExtensionStore((s) => s.installed);
  useEffect(() => {
    void detectExtension();
  }, []);
  if (!installed) return null;
  return (
    <p
      className="flex items-center gap-2 rounded-xl border border-success/30 bg-success/10 px-4 py-3 text-sm font-medium text-success"
      data-testid="extension-installed"
    >
      <CheckCircle2Icon className="size-4 shrink-0" /> You already have the Together extension in
      this browser. You’re all set.
    </p>
  );
}
