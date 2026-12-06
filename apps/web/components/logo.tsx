import Link from "next/link";

export function Logo({ compact = false }: { compact?: boolean }) {
  return (
    <Link
      href="/"
      className="flex items-center gap-2 font-semibold tracking-tight"
      aria-label="Together home"
    >
      <svg viewBox="0 0 32 32" className="size-7" aria-hidden="true">
        <rect width="32" height="32" rx="8" className="fill-primary" />
        <circle cx="12.5" cy="16" r="6" fill="none" stroke="white" strokeWidth="2.5" />
        <circle
          cx="19.5"
          cy="16"
          r="6"
          fill="none"
          stroke="white"
          strokeWidth="2.5"
          opacity=".75"
        />
      </svg>
      {!compact && <span>Together</span>}
    </Link>
  );
}
