"use client";

import { Tooltip } from "@together/ui/components/tooltip";
import { cloneElement, createContext, useContext, type ReactElement } from "react";

/** True inside the call's picture-in-picture window. */
export const InPopoutContext = createContext(false);

/**
 * A tooltip, or a plain `title` inside the picture-in-picture window: tooltips render in the
 * page's own document, which that window can't show.
 */
export function Hint({
  label,
  children,
}: {
  label: string;
  children: ReactElement<{ title?: string }>;
}) {
  const inPopout = useContext(InPopoutContext);
  if (inPopout) return cloneElement(children, { title: label });
  return <Tooltip content={label}>{children}</Tooltip>;
}
