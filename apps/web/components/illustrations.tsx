import { cn } from "@together/ui/lib/utils";

/**
 * The app's one illustration: a living room at movie night, seen from behind the sofa.
 * `together` shows two friends watching a sunset film; `empty` is the same room with the
 * screen off and nobody on the sofa (closed rooms, errors, pages that don't exist).
 * Decorative: always hidden from assistive technology.
 */
export function CouchScene({
  variant = "together",
  className,
}: {
  variant?: "together" | "empty";
  className?: string;
}) {
  const on = variant === "together";
  // Gradient ids are per variant: both variants may be on one page.
  const id = (name: string) => `couch-${variant}-${name}`;
  return (
    <svg
      viewBox="0 0 320 200"
      className={cn("h-auto w-full", className)}
      aria-hidden="true"
      focusable="false"
    >
      <defs>
        <radialGradient id={id("glow")} cx="0.5" cy="0.5" r="0.5">
          <stop offset="0" stopColor="#f9ac46" stopOpacity={on ? 0.45 : 0.12} />
          <stop offset="1" stopColor="#f9ac46" stopOpacity="0" />
        </radialGradient>
        <linearGradient id={id("screen")} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#f9ac46" />
          <stop offset="0.55" stopColor="#ee6a4a" />
          <stop offset="1" stopColor="#6b3a6e" />
        </linearGradient>
        <linearGradient id={id("lamp")} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#f9ac46" stopOpacity="0.55" />
          <stop offset="1" stopColor="#f9ac46" stopOpacity="0" />
        </linearGradient>
        <clipPath id={id("clip")}>
          <rect x="97" y="25" width="126" height="70" rx="5" />
        </clipPath>
      </defs>

      {/* Light from the screen on the wall */}
      <ellipse cx="160" cy="62" rx="130" ry="70" fill={`url(#${id("glow")})`} />

      {/* Floor lamp */}
      <path d="M22 66 L46 66 L54 46 L14 46 Z" fill="#f9ac46" />
      <path d="M20 66 L48 66 L70 176 L-2 176 Z" fill={`url(#${id("lamp")})`} />
      <rect x="32.5" y="66" width="3" height="108" rx="1.5" className="fill-muted-foreground/60" />
      <ellipse cx="34" cy="176" rx="14" ry="3.5" className="fill-muted-foreground/60" />

      {/* Screen */}
      <rect x="90" y="18" width="140" height="84" rx="10" className="fill-stage" />
      <rect
        x="90.5"
        y="18.5"
        width="139"
        height="83"
        rx="9.5"
        fill="none"
        className="stroke-foreground/15"
      />
      {on ? (
        <g clipPath={`url(#${id("clip")})`}>
          <rect x="97" y="25" width="126" height="70" fill={`url(#${id("screen")})`} />
          <circle cx="160" cy="72" r="15" fill="#ffe3a3" opacity="0.95" />
          <path
            d="M97 95 L97 79 Q118 68 140 77 T 182 74 T 223 78 L223 95 Z"
            fill="#52294f"
            opacity="0.9"
          />
          <path d="M97 95 L97 86 Q130 78 160 86 T 223 84 L223 95 Z" fill="#3a1f3d" />
        </g>
      ) : (
        <rect x="97" y="25" width="126" height="70" rx="5" className="fill-foreground/[0.06]" />
      )}
      <rect x="150" y="102" width="20" height="6" rx="2" className="fill-stage" />

      {/* Two friends, from behind */}
      {on && (
        <g>
          <circle cx="132" cy="113" r="14" fill="#3b2418" />
          <path d="M120 106 Q132 94 145 107 Q134 101 120 106 Z" fill="#2a1810" />
          <circle cx="186" cy="111" r="14.5" fill="#8a5530" />
          <circle cx="196" cy="100" r="6" fill="#8a5530" />
        </g>
      )}

      {/* Sofa */}
      <ellipse cx="160" cy="182" rx="128" ry="7" className="fill-foreground/10" />
      <rect x="62" y="120" width="196" height="50" rx="18" fill="#b5563d" />
      <rect x="70" y="126" width="88" height="20" rx="10" fill="#c96a4f" opacity="0.55" />
      <rect x="162" y="126" width="88" height="20" rx="10" fill="#c96a4f" opacity="0.55" />
      <rect x="46" y="132" width="32" height="42" rx="13" fill="#9c4632" />
      <rect x="242" y="132" width="32" height="42" rx="13" fill="#9c4632" />
      <rect x="66" y="172" width="8" height="8" rx="2" fill="#5a2e22" />
      <rect x="246" y="172" width="8" height="8" rx="2" fill="#5a2e22" />

      {/* Popcorn on the armrest */}
      {on && (
        <g>
          <circle cx="250" cy="113" r="5" fill="#ffe9c4" />
          <circle cx="257" cy="110" r="5.5" fill="#fff3dc" />
          <circle cx="264" cy="114" r="5" fill="#ffe9c4" />
          <path d="M245 115 L269 115 L265 134 L249 134 Z" fill="#fff3e6" />
          <path d="M251 115 L254 115 L253.4 134 L251.6 134 Z" fill="#ee6a4a" />
          <path d="M258.5 115 L261.5 115 L260.4 134 L258.6 134 Z" fill="#ee6a4a" />
        </g>
      )}
    </svg>
  );
}
