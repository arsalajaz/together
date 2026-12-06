import { useCallback, useEffect, useState } from "react";
import { browser } from "wxt/browser";
import { popupMessageSchema, popupStateSchema, type PopupState } from "@/lib/messages";
import { errorText, listen, request } from "@/lib/runtime";

export interface ActiveTab {
  id: number;
  url: string | null;
}

/** Popup view of the background state. The popup holds no session itself. */
export function usePopupState() {
  const [state, setState] = useState<PopupState | null>(null);
  const [tab, setTab] = useState<ActiveTab | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    const unlisten = listen("popup", popupMessageSchema, (message) => setState(message.state));
    request("background", { type: "popup:get-state" })
      .then((data) => setState(popupStateSchema.parse(data)))
      .catch((e: unknown) => setError(errorText(e)));
    // activeTab makes the URL of the tab the popup was opened on readable.
    browser.tabs
      .query({ active: true, currentWindow: true })
      .then(([active]) =>
        setTab(active?.id !== undefined ? { id: active.id, url: active.url ?? null } : null),
      )
      .catch(() => setTab(null));
    return unlisten;
  }, []);

  /** Runs a background request, tracking progress and errors for the UI. */
  const run = useCallback(async (label: string, message: unknown): Promise<unknown> => {
    setBusy(label);
    setError(null);
    try {
      return await request("background", message);
    } catch (e) {
      setError(errorText(e));
      return undefined;
    } finally {
      setBusy(null);
    }
  }, []);

  return { state, tab, error, busy, run, setError };
}
