import { useCallStore } from "@/stores/call-store";

/**
 * Document Picture-in-Picture (Chrome and Edge 116+): an always-on-top window that can hold
 * any HTML. Not yet in TypeScript's DOM types.
 */
interface DocumentPictureInPicture extends EventTarget {
  requestWindow(options?: { width?: number; height?: number }): Promise<Window>;
  readonly window: Window | null;
}

function documentPictureInPicture(): DocumentPictureInPicture | null {
  if (typeof window === "undefined") return null;
  const api = (window as Window & { documentPictureInPicture?: DocumentPictureInPicture })
    .documentPictureInPicture;
  return api ?? null;
}

export function isPopoutSupported(): boolean {
  return documentPictureInPicture() !== null;
}

const POPOUT_SIZE = { width: 420, height: 300 };

/**
 * Opens the call in a small window that stays on top of other tabs and apps, so the call's
 * cameras stay in view while watching Netflix in another tab. The components render into it
 * through a portal (call-popout.tsx).
 */
export async function openCallPopout(): Promise<void> {
  const api = documentPictureInPicture();
  if (!api) throw new Error("This browser can’t open a picture-in-picture window.");
  const current = useCallStore.getState().popout;
  if (current && !current.closed) {
    current.focus();
    return;
  }
  const popout = await api.requestWindow(POPOUT_SIZE);
  // The call may have ended while the window was opening.
  if (!useCallStore.getState().joined) {
    popout.close();
    return;
  }
  mirrorDocument(popout);
  popout.addEventListener(
    "pagehide",
    () => {
      if (useCallStore.getState().popout === popout) useCallStore.getState().set({ popout: null });
    },
    { once: true },
  );
  useCallStore.getState().set({ popout });
}

export function closeCallPopout(): void {
  const popout = useCallStore.getState().popout;
  if (!popout) return;
  useCallStore.getState().set({ popout: null });
  popout.close();
}

/** Copies the page's styles into the window and keeps its theme (light or dark) in step. */
function mirrorDocument(popout: Window): void {
  const target = popout.document;
  target.title = "Together call";
  for (const sheet of Array.from(document.styleSheets)) {
    try {
      const style = target.createElement("style");
      style.textContent = Array.from(sheet.cssRules, (rule) => rule.cssText).join("\n");
      target.head.append(style);
    } catch {
      // A cross-origin sheet can't be read: link it instead.
      if (!sheet.href) continue;
      const link = target.createElement("link");
      link.rel = "stylesheet";
      link.href = sheet.href;
      target.head.append(link);
    }
  }
  const sync = () => {
    target.documentElement.className = document.documentElement.className;
    const style = document.documentElement.getAttribute("style");
    if (style) target.documentElement.setAttribute("style", style);
    else target.documentElement.removeAttribute("style");
    target.body.className = document.body.className;
  };
  sync();
  const observer = new MutationObserver(sync);
  observer.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["class", "style"],
  });
  popout.addEventListener("pagehide", () => observer.disconnect(), { once: true });
}

/** Automatic picture-in-picture (Chrome 120+). Not yet in TypeScript's MediaSessionAction. */
const AUTO_PICTURE_IN_PICTURE = "enterpictureinpicture" as MediaSessionAction;

/**
 * Lets the browser open the call window by itself when the user switches to another tab
 * during the call (Chrome's automatic picture-in-picture for video calls, where the browser
 * supports and allows it). Returns the cleanup.
 */
export function enableAutoPopout(): () => void {
  if (!isPopoutSupported() || !("mediaSession" in navigator)) return () => undefined;
  try {
    navigator.mediaSession.setActionHandler(AUTO_PICTURE_IN_PICTURE, () => {
      void openCallPopout().catch(() => undefined);
    });
  } catch {
    // This browser doesn't know the action.
    return () => undefined;
  }
  return () => {
    try {
      navigator.mediaSession.setActionHandler(AUTO_PICTURE_IN_PICTURE, null);
    } catch {
      // Ignored: nothing to undo.
    }
  };
}
