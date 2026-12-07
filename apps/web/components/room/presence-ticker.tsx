"use client";

import { useEffect, useRef, useState } from "react";
import { Avatar } from "@/components/avatar";
import { useRoomClient } from "@/hooks/use-room";

interface Notice {
  id: number;
  name: string;
  text: string;
}

const SHOWN_MS = 3_500;
const MAX_SHOWN = 3;

/**
 * Quiet arrivals and departures: a small pill under the header that fades away, instead of a
 * toast in the corner for every person.
 */
export function PresenceTicker() {
  const client = useRoomClient();
  const [notices, setNotices] = useState<Notice[]>([]);
  const nextId = useRef(0);

  useEffect(() => {
    const timers = new Set<ReturnType<typeof setTimeout>>();
    const push = (name: string, text: string) => {
      const id = nextId.current++;
      setNotices((current) => [...current, { id, name, text }].slice(-MAX_SHOWN));
      const timer = setTimeout(() => {
        timers.delete(timer);
        setNotices((current) => current.filter((n) => n.id !== id));
      }, SHOWN_MS);
      timers.add(timer);
    };
    const offs = [
      client.onServer("participant:joined", ({ participant }) =>
        push(participant.displayName, "joined"),
      ),
      client.onServer("participant:left", ({ displayName, reason }) =>
        push(
          displayName,
          reason === "removed" ? "was removed" : reason === "timeout" ? "lost connection" : "left",
        ),
      ),
    ];
    return () => {
      offs.forEach((off) => off());
      timers.forEach(clearTimeout);
    };
  }, [client]);

  return (
    <div
      className="pointer-events-none absolute inset-x-0 top-16 z-30 flex flex-col items-center gap-1.5"
      role="status"
      aria-live="polite"
      data-testid="presence-ticker"
    >
      {notices.map((notice) => (
        <span
          key={notice.id}
          className="flex items-center gap-2 rounded-full border bg-popover/95 py-1 pr-3.5 pl-1 text-sm shadow-lg backdrop-blur duration-300 animate-in fade-in slide-in-from-top-2"
        >
          <Avatar name={notice.name} className="size-6 text-[10px]" />
          <span>
            <span className="font-medium">{notice.name}</span> {notice.text}
          </span>
        </span>
      ))}
    </div>
  );
}
