import { cn } from "@together/ui/lib/utils";
import Link from "next/link";

/** The mark alone: two overlapping circles (two people, one view) on a warm tile. */
export function LogoMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" className={cn("size-7", className)} aria-hidden="true">
      <defs>
        <linearGradient id="together-logo-tile" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#f9ac46" />
          <stop offset="1" stopColor="#ee6a4a" />
        </linearGradient>
      </defs>
      <rect width="32" height="32" rx="9" fill="url(#together-logo-tile)" />
      <circle cx="12.5" cy="16" r="6" fill="none" stroke="#23140b" strokeWidth="2.5" />
      <circle cx="19.5" cy="16" r="6" fill="none" stroke="#23140b" strokeWidth="2.5" opacity=".7" />
    </svg>
  );
}

export function Logo({ compact = false }: { compact?: boolean }) {
  return (
    <Link
      href="/"
      className="flex shrink-0 items-center gap-2 rounded-lg outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
      aria-label="Together home"
    >
      <LogoMark />
      {!compact && (
        <span className="font-display text-xl font-semibold tracking-tight">Together</span>
      )}
    </Link>
  );
}
