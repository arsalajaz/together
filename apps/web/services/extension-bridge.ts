import {
  EXTENSION_SOURCE,
  PAGE_SOURCE,
  extensionEnvelopeSchema,
  type ExtensionStatus,
  type PageRequest,
} from "@together/shared/extension-protocol";

type Pending = {
  resolve: (value: unknown) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
};

/**
 * Talks to the Together extension through window.postMessage. The extension's bridge content
 * script only runs on trusted Together origins and validates every message.
 */
class ExtensionBridge {
  private readonly pending = new Map<string, Pending>();
  private readonly statusListeners = new Set<(status: ExtensionStatus) => void>();
  private listening = false;
  private counter = 0;

  private ensureListening(): void {
    if (this.listening || typeof window === "undefined") return;
    this.listening = true;
    window.addEventListener("message", (event: MessageEvent) => {
      if (event.source !== window || event.origin !== window.location.origin) return;
      const data = event.data as { source?: unknown } | null;
      if (!data || data.source !== EXTENSION_SOURCE) return;
      const parsed = extensionEnvelopeSchema.safeParse(data);
      if (!parsed.success) return;
      const envelope = parsed.data;
      if (envelope.kind === "status") {
        this.statusListeners.forEach((listener) => listener(envelope.status));
        return;
      }
      const pending = this.pending.get(envelope.requestId);
      if (!pending) return;
      this.pending.delete(envelope.requestId);
      clearTimeout(pending.timer);
      if (envelope.response.ok) pending.resolve(envelope.response.data);
      else pending.reject(new Error(envelope.response.error));
    });
  }

  request(request: PageRequest, timeoutMs = 2_000): Promise<unknown> {
    this.ensureListening();
    const requestId = `${Date.now().toString(36)}-${++this.counter}`;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(requestId);
        reject(new Error("The extension did not respond."));
      }, timeoutMs);
      this.pending.set(requestId, { resolve, reject, timer });
      window.postMessage({ source: PAGE_SOURCE, requestId, request }, window.location.origin);
    });
  }

  onStatus(listener: (status: ExtensionStatus) => void): () => void {
    this.ensureListening();
    this.statusListeners.add(listener);
    return () => this.statusListeners.delete(listener);
  }
}

export const extensionBridge = new ExtensionBridge();
