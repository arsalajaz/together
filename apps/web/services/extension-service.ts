import {
  sessionGetResponseSchema,
  type ExtensionStatus,
} from "@together/shared/extension-protocol";
import { useExtensionStore } from "@/stores/extension-store";
import { extensionBridge } from "./extension-bridge";

let detecting: Promise<boolean> | null = null;
let subscribed = false;

/** Detects the extension (once per page) and keeps its status in the store. */
export function detectExtension(): Promise<boolean> {
  if (!subscribed) {
    subscribed = true;
    extensionBridge.onStatus((status) =>
      useExtensionStore.getState().set({ installed: true, status }),
    );
  }
  detecting ??= extensionBridge
    .request({ type: "ping" }, 1_500)
    .then((data) => {
      useExtensionStore
        .getState()
        .set({ installed: true, status: (data as ExtensionStatus | null) ?? null });
      return true;
    })
    .catch(() => {
      useExtensionStore.getState().set({ installed: false });
      return false;
    });
  return detecting;
}

/** Shares the participant session so the extension joins as the same participant. */
export async function handOffSession(
  roomId: string,
  sessionToken: string,
  displayName: string,
): Promise<void> {
  if (!(await detectExtension())) return;
  await extensionBridge
    .request({ type: "session:handoff", roomId, sessionToken, displayName })
    .catch(() => undefined);
}

/** Session created from the extension popup for this room, if any. */
export async function sessionFromExtension(
  roomId: string,
): Promise<{ sessionToken: string } | null> {
  if (!(await detectExtension())) return null;
  try {
    const data = await extensionBridge.request({ type: "session:get", roomId });
    const parsed = sessionGetResponseSchema.safeParse(data);
    return parsed.success && parsed.data ? { sessionToken: parsed.data.sessionToken } : null;
  } catch {
    return null;
  }
}

export async function clearExtensionSession(roomId: string): Promise<void> {
  if (!useExtensionStore.getState().installed) return;
  await extensionBridge.request({ type: "session:clear", roomId }).catch(() => undefined);
}

/** Opens Netflix through the extension (focuses an existing tab) or a plain new tab. */
export async function openNetflix(mediaUrl: string | null): Promise<void> {
  if (useExtensionStore.getState().installed) {
    try {
      await extensionBridge.request({ type: "netflix:open", mediaUrl });
      return;
    } catch {
      // Fall through to a regular tab.
    }
  }
  window.open(mediaUrl ?? "https://www.netflix.com/browse", "_blank", "noopener,noreferrer");
}
