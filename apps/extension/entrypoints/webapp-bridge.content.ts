import {
  EXTENSION_SOURCE,
  pageEnvelopeSchema,
  type ExtensionEnvelope,
} from "@together/shared/extension-protocol";
import { WEB_ORIGIN } from "@/lib/config";
import { bridgeMessageSchema } from "@/lib/messages";
import { errorText, listen, request } from "@/lib/runtime";

/**
 * Bridge between the Together web app and the extension. Injected only on the configured web-app
 * origin (see wxt.config.ts); validates every message in both directions.
 */
export default defineContentScript({
  // Replaced with the configured origin by the entrypoints:resolved hook in wxt.config.ts.
  matches: ["http://localhost:3000/*"],
  runAt: "document_start",
  main(ctx) {
    if (location.origin !== WEB_ORIGIN) return;
    const post = (message: ExtensionEnvelope) => window.postMessage(message, WEB_ORIGIN);

    ctx.addEventListener(window, "message", (event: MessageEvent) => {
      if (event.source !== window || event.origin !== WEB_ORIGIN) return;
      const parsed = pageEnvelopeSchema.safeParse(event.data);
      if (!parsed.success) return;
      const { requestId, request: pageRequest } = parsed.data;
      request("background", { type: "bridge:request", request: pageRequest }).then(
        (data) =>
          post({
            source: EXTENSION_SOURCE,
            kind: "response",
            requestId,
            response: { ok: true, data },
          }),
        (error: unknown) =>
          post({
            source: EXTENSION_SOURCE,
            kind: "response",
            requestId,
            response: { ok: false, error: errorText(error) },
          }),
      );
    });

    const unlisten = listen("bridge", bridgeMessageSchema, (message) =>
      post({ source: EXTENSION_SOURCE, kind: "status", status: message.status }),
    );
    ctx.onInvalidated(unlisten);
  },
});
