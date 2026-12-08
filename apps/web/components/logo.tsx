import { cn } from "@vibe/ui/lib/utils";
import Link from "next/link";

/** The mark alone: a soft play button on a blue tile. */
export function LogoMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" className={cn("size-7", className)} aria-hidden="true">
      <defs>
        <linearGradient id="vibe-logo-tile" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#4aa3ff" />
          <stop offset="1" stopColor="#0066e0" />
        </linearGradient>
      </defs>
      <rect width="32" height="32" rx="9" fill="url(#vibe-logo-tile)" />
      <path
        d="M12.6 10.4c0-1.06 1.16-1.72 2.07-1.17l8.1 4.9c.88.53.88 1.81 0 2.34l-8.1 4.9c-.91.55-2.07-.11-2.07-1.17z"
        fill="#fff"
      />
    </svg>
  );
}

export function Logo({ compact = false, className }: { compact?: boolean; className?: string }) {
  return (
    <Link
      href="/"
      className={cn(
        "flex shrink-0 items-center gap-2 rounded-full outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
        className,
      )}
      aria-label="Vibe home"
    >
      <LogoMark />
      {!compact && <span className="font-display text-xl font-semibold">Vibe</span>}
    </Link>
  );
}
