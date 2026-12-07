import { cn } from "@together/ui/lib/utils";
import { MicIcon, MonitorUpIcon, PhoneOffIcon, VideoIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Avatar } from "@/components/avatar";

/** A stylised room on movie night, for the landing page. Decorative only. */
export function RoomPreview({ className }: { className?: string }) {
  return (
    <div className={cn("relative", className)} aria-hidden="true">
      <div className="absolute -inset-8 rounded-[3rem] bg-primary/15 blur-3xl" />
      <div className="relative overflow-hidden rounded-2xl border bg-card shadow-2xl shadow-black/20">
        <div className="flex items-center gap-3 border-b px-4 py-3">
          <span className="flex gap-1.5">
            <span className="size-2.5 rounded-full bg-foreground/15" />
            <span className="size-2.5 rounded-full bg-foreground/15" />
            <span className="size-2.5 rounded-full bg-foreground/15" />
          </span>
          <span className="truncate text-sm font-medium">Friday movie night</span>
          <span className="ml-auto flex items-center">
            {["Maya", "Sam", "Jo"].map((name, index) => (
              <Avatar
                key={name}
                name={name}
                className={cn("size-6 text-[9px] ring-2 ring-card", index > 0 && "-ml-1.5")}
              />
            ))}
          </span>
        </div>

        <div className="relative aspect-video bg-stage">
          <MovieFrame />
          <div className="absolute inset-x-0 bottom-0 flex items-center gap-3 bg-gradient-to-t from-black/60 to-transparent px-4 pt-10 pb-3">
            <span className="h-1 flex-1 overflow-hidden rounded-full bg-white/25">
              <span className="block h-full w-2/5 rounded-full bg-primary" />
            </span>
            <span className="font-mono text-[10px] text-white/80 tabular-nums">42:17</span>
          </div>
          <div className="absolute top-3 right-3 flex flex-col gap-2">
            <CameraTile name="Maya" speaking />
            <CameraTile name="Sam" />
          </div>
          <span className="absolute top-3 left-3 rounded-full bg-black/45 px-2.5 py-1 text-[10px] font-medium text-white backdrop-blur-sm">
            Jo is sharing a tab
          </span>
        </div>

        <div className="flex items-center justify-center gap-2 px-4 py-3">
          <ControlDot>
            <MicIcon />
          </ControlDot>
          <ControlDot>
            <VideoIcon />
          </ControlDot>
          <ControlDot>
            <MonitorUpIcon />
          </ControlDot>
          <span className="ml-2 flex size-8 items-center justify-center rounded-full bg-destructive text-white [&_svg]:size-3.5">
            <PhoneOffIcon />
          </span>
        </div>
      </div>

      <span className="absolute -bottom-4 left-4 flex items-center gap-2 rounded-full border bg-popover px-3 py-1.5 text-xs font-medium shadow-lg sm:-left-4">
        <Avatar name="Priya" className="size-5 text-[8px]" />
        Priya joined
      </span>
    </div>
  );
}

function CameraTile({ name, speaking = false }: { name: string; speaking?: boolean }) {
  return (
    <span
      className={cn(
        "flex h-12 w-16 items-center justify-center rounded-lg bg-card/90 ring-2 backdrop-blur-sm sm:h-14 sm:w-20",
        speaking ? "ring-success" : "ring-transparent",
      )}
    >
      <Avatar name={name} className="size-7 text-[10px] sm:size-8" />
    </span>
  );
}

function ControlDot({ children }: { children: ReactNode }) {
  return (
    <span className="flex size-8 items-center justify-center rounded-full bg-secondary text-secondary-foreground [&_svg]:size-3.5">
      {children}
    </span>
  );
}

/** A sunset over hills: "the film". */
function MovieFrame() {
  return (
    <svg viewBox="0 0 320 180" className="size-full" preserveAspectRatio="xMidYMid slice">
      <defs>
        <linearGradient id="preview-sky" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#4a2a5a" />
          <stop offset="0.45" stopColor="#ee6a4a" />
          <stop offset="0.8" stopColor="#f9ac46" />
        </linearGradient>
      </defs>
      <rect width="320" height="180" fill="url(#preview-sky)" />
      <circle cx="190" cy="118" r="34" fill="#ffe3a3" opacity="0.95" />
      <path
        d="M0 180 L0 120 Q40 98 80 114 T 160 108 T 240 116 T 320 104 L320 180 Z"
        fill="#7a3550"
      />
      <path d="M0 180 L0 140 Q60 124 120 138 T 230 134 T 320 130 L320 180 Z" fill="#52294f" />
      <path d="M0 180 L0 158 Q80 146 160 158 T 320 152 L320 180 Z" fill="#2e1630" />
      <path
        d="M84 52 q4 -4 8 0 q4 -4 8 0 M120 40 q3 -3 6 0 q3 -3 6 0"
        fill="none"
        stroke="#2e1630"
        strokeWidth="1.5"
        strokeLinecap="round"
        opacity="0.6"
      />
    </svg>
  );
}
