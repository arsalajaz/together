"use client";

import { useCallback, useEffect, useRef, useState } from "react";

/** True after `timeoutMs` without pointer/keyboard activity on the element. */
export function useIdle<T extends HTMLElement>(timeoutMs = 3_000) {
  const ref = useRef<T | null>(null);
  const [idle, setIdle] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const wake = useCallback(() => {
    setIdle(false);
    if (timer.current) clearTimeout(timer.current);
    timer.current = setTimeout(() => setIdle(true), timeoutMs);
  }, [timeoutMs]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const events = ["pointermove", "pointerdown", "keydown", "touchstart"] as const;
    events.forEach((e) => el.addEventListener(e, wake, { passive: true }));
    wake();
    return () => {
      events.forEach((e) => el.removeEventListener(e, wake));
      if (timer.current) clearTimeout(timer.current);
    };
  }, [wake]);

  return { ref, idle, wake };
}
