import { cn } from "@together/ui/lib/utils";
import { avatarHue, initials } from "@/lib/format";

/** Initials on a warm colour that is the same for a name everywhere in the app. */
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
  const hue = avatarHue(name);
  return (
    <span
      className={cn(
        "flex size-8 shrink-0 items-center justify-center rounded-full text-xs font-semibold select-none",
        dimmed && "opacity-50 grayscale",
        className,
      )}
      style={{ backgroundColor: `oklch(0.8 0.1 ${hue})`, color: "oklch(0.25 0.04 50)" }}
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
            "size-7 text-[10px] ring-2 ring-background duration-300 animate-in fade-in zoom-in-75",
            index > 0 && "-ml-2",
            avatarClassName,
          )}
        />
      ))}
      {more > 0 && (
        <span
          className={cn(
            "-ml-2 flex size-7 items-center justify-center rounded-full bg-secondary text-[10px] font-semibold text-secondary-foreground ring-2 ring-background",
            avatarClassName,
          )}
        >
          +{more}
        </span>
      )}
    </span>
  );
}
