import { cn } from "@vibe/ui/lib/utils";
import type { CSSProperties } from "react";
import { avatarHue, initials } from "@/lib/format";

/** Initials on a soft colour that is the same for a name everywhere in the app. */
export function Avatar({
  name,
  className,
  dimmed = false,
}: {
  name: string;
  className?: string;
  /** Faded, e.g. while the person is reconnecting. */
  dimmed?: boolean;
}) {
  return (
    <span
      className={cn(
        "flex size-8 shrink-0 items-center justify-center rounded-full text-xs font-semibold select-none",
        "bg-[oklch(0.91_0.055_var(--hue))] text-[oklch(0.45_0.15_var(--hue))]",
        "dark:bg-[oklch(0.36_0.08_var(--hue))] dark:text-[oklch(0.92_0.07_var(--hue))]",
        dimmed && "opacity-50 grayscale",
        className,
      )}
      style={{ "--hue": avatarHue(name) } as CSSProperties}
      aria-hidden="true"
    >
      {initials(name)}
    </span>
  );
}

/** Up to `max` overlapping avatars, then "+N". */
export function AvatarStack({
  names,
  max = 3,
  className,
  avatarClassName,
}: {
  names: string[];
  max?: number;
  className?: string;
  avatarClassName?: string;
}) {
  const shown = names.slice(0, max);
  const more = names.length - shown.length;
  return (
    <span className={cn("flex items-center", className)} aria-hidden="true">
      {shown.map((name, index) => (
        <Avatar
          key={`${name}-${index}`}
          name={name}
          className={cn(
            "size-7 text-[10px] ring-2 ring-card duration-300 animate-in fade-in zoom-in-75",
            index > 0 && "-ml-2",
            avatarClassName,
          )}
        />
      ))}
      {more > 0 && (
        <span
          className={cn(
            "-ml-2 flex size-7 items-center justify-center rounded-full bg-secondary text-[10px] font-semibold text-secondary-foreground ring-2 ring-card",
            avatarClassName,
          )}
        >
          +{more}
        </span>
      )}
    </span>
  );
}
