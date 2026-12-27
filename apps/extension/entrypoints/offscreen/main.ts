import { offscreenRequestSchema } from "@/lib/messages";
import { request, serve } from "@/lib/runtime";
import { SessionHost } from "./session-host";

// The offscreen document is the extension's long-lived session host: it keeps the room
// connection, tab capture and WebRTC peer connections alive independently of the popup and
// of service-worker suspension.
const host = new SessionHost();
serve("offscreen", offscreenRequestSchema, (message) => host.handle(message));

// Ask the background for a session to restore (after a crash, an update or a worker restart).
void request<{ roomId: string; sessionToken: string; paired: boolean } | null>("background", {
  type: "offscreen:ready",
})
  .then((session) => {
    if (session) return host.handle({ type: "session:resume", ...session });
  })
  .catch((error: unknown) => console.warn("[vibe] could not restore the session", error));
