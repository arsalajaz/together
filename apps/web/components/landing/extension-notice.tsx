"use client";

import { ArrowRightIcon, CheckCircle2Icon } from "lucide-react";
import Link from "next/link";
import { useEffect } from "react";
import { detectExtension } from "@/services/extension-service";
import { useExtensionStore } from "@/stores/extension-store";

/** Under the Netflix Party card: installed, or where to read about getting it. */
export function ExtensionNotice() {
  const installed = useExtensionStore((s) => s.installed);
  useEffect(() => {
    void detectExtension();
  }, []);

  if (installed) {
    return (
      <p
        className="flex items-center gap-1.5 text-sm font-medium text-success"
        data-testid="extension-installed"
      >
        <CheckCircle2Icon className="size-4" /> You have the extension
      </p>
    );
  }
  return (
    <Link
      href="/extension"
      className="group flex w-fit items-center gap-1 text-sm font-medium text-primary underline-offset-4 hover:underline"
      data-testid="extension-learn-more"
    >
      Needs the Together extension for Chrome
      <ArrowRightIcon className="size-3.5 transition-transform group-hover:translate-x-0.5" />
    </Link>
  );
}
