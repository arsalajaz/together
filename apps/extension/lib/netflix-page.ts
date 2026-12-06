/**
 * Protocol between the Netflix content script (isolated world) and the page-world script that
 * talks to Netflix's own player. Details are JSON strings so they cross worlds reliably.
 */
export const PAGE_REQUEST_EVENT = "together:netflix-request";
export const PAGE_RESPONSE_EVENT = "together:netflix-response";

export type PageAction = "probe" | "seek";

export interface PageRequestDetail {
  id: string;
  action: PageAction;
  /** Seek target in milliseconds. */
  timeMs?: number;
}

export interface PageResponseDetail {
  id: string;
  ok: boolean;
  error?: string;
}

export function parsePageRequest(detail: unknown): PageRequestDetail | null {
  if (typeof detail !== "string" || detail.length > 512) return null;
  try {
    const value = JSON.parse(detail) as Partial<PageRequestDetail>;
    if (typeof value.id !== "string" || (value.action !== "probe" && value.action !== "seek"))
      return null;
    if (
      value.action === "seek" &&
      (typeof value.timeMs !== "number" || !Number.isFinite(value.timeMs) || value.timeMs < 0)
    )
      return null;
    return { id: value.id, action: value.action, timeMs: value.timeMs };
  } catch {
    return null;
  }
}

export function parsePageResponse(detail: unknown): PageResponseDetail | null {
  if (typeof detail !== "string" || detail.length > 512) return null;
  try {
    const value = JSON.parse(detail) as Partial<PageResponseDetail>;
    if (typeof value.id !== "string" || typeof value.ok !== "boolean") return null;
    return {
      id: value.id,
      ok: value.ok,
      error: typeof value.error === "string" ? value.error.slice(0, 200) : undefined,
    };
  } catch {
    return null;
  }
}
