import { cn } from "@vibe/ui/lib/utils";
import Image from "next/image";

/**
 * The app's one illustration: friends on a sofa in a warm living room, watching a sunset on TV.
 * It fades into the page at the bottom, so text can sit on its lower part. `dim` turns the lights
 * down (closed rooms, errors, pages that don't exist). Decorative: hidden from assistive
 * technology. Size and position it with `className`; the picture covers that box.
 *
 * The file is a pre-compressed WebP (about 50 KB), served as-is rather than through the image
 * optimizer.
 */
export function LivingRoom({
  className,
  dim = false,
  preload = false,
}: {
  className?: string;
  dim?: boolean;
  /** Above the fold on first load: fetch it straight away. */
  preload?: boolean;
}) {
  return (
    <div
      className={cn("pointer-events-none overflow-hidden select-none", className)}
      aria-hidden="true"
    >
      <Image
        src="/images/living-room.webp"
        alt=""
        width={1672}
        height={941}
        unoptimized
        preload={preload}
        draggable={false}
        className={cn(
          "size-full object-cover object-[50%_0%] duration-700 ease-out animate-in fade-in",
          "[mask-image:linear-gradient(to_bottom,#000_40%,transparent_97%)]",
          "dark:brightness-[0.62] dark:saturate-[0.85]",
          dim && "opacity-55 grayscale-[0.6] dark:opacity-40",
        )}
      />
    </div>
  );
}
