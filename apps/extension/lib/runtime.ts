import { browser, type Browser } from "wxt/browser";
import type { z } from "zod";
import { envelope, readEnvelope, type Reply, type Target } from "./messages";

const NO_RECEIVER = /Receiving end does not exist|Could not establish connection/i;

export function errorText(error: unknown): string {
  return error instanceof Error
    ? error.message
    : typeof error === "string"
      ? error
      : "Unexpected error";
}

/** Sends a request to another extension context and unwraps its reply. */
export async function request<T = unknown>(to: Target, message: unknown): Promise<T> {
  const reply = (await browser.runtime.sendMessage(envelope(to, message))) as Reply<T> | undefined;
  if (!reply || typeof reply !== "object" || !("ok" in reply))
    throw new Error("No response from the extension.");
  if (!reply.ok) throw new Error(reply.error);
  return reply.data;
}

/** Fire-and-forget message; a missing receiver (e.g. closed popup) is not an error. */
export function notify(to: Target, message: unknown): void {
  browser.runtime.sendMessage(envelope(to, message)).catch((error: unknown) => {
    if (!NO_RECEIVER.test(errorText(error)))
      console.warn("[together] message failed", errorText(error));
  });
}

/** Sends a message to a content script in a tab, ignoring tabs without a listener. */
export async function notifyTab(tabId: number, to: Target, message: unknown): Promise<void> {
  try {
    await browser.tabs.sendMessage(tabId, envelope(to, message));
  } catch (error) {
    if (!NO_RECEIVER.test(errorText(error)))
      console.warn("[together] tab message failed", errorText(error));
  }
}

export function isMissingReceiver(error: unknown): boolean {
  return NO_RECEIVER.test(errorText(error));
}

type Sender = Browser.runtime.MessageSender;

/**
 * Handles validated requests addressed to `to`. Replies with `{ ok, data | error }`.
 * Messages for other contexts are left for their own listeners.
 */
export function serve<S extends z.ZodType>(
  to: Target,
  schema: S,
  handler: (message: z.infer<S>, sender: Sender) => unknown,
): () => void {
  const listener = (
    raw: unknown,
    sender: Sender,
    sendResponse: (reply: Reply) => void,
  ): boolean => {
    if (sender.id !== browser.runtime.id) return false;
    const message = readEnvelope(raw, to, schema);
    if (message === null) return false;
    Promise.resolve()
      .then(() => handler(message, sender))
      .then(
        (data) => sendResponse({ ok: true, data: data ?? null }),
        (error: unknown) => sendResponse({ ok: false, error: errorText(error) }),
      );
    return true;
  };
  browser.runtime.onMessage.addListener(listener);
  return () => browser.runtime.onMessage.removeListener(listener);
}

/** Listens for one-way messages addressed to `to`. */
export function listen<S extends z.ZodType>(
  to: Target,
  schema: S,
  handler: (message: z.infer<S>) => void,
): () => void {
  const listener = (raw: unknown, sender: Sender): false => {
    if (sender.id !== browser.runtime.id) return false;
    const message = readEnvelope(raw, to, schema);
    if (message !== null) handler(message);
    return false;
  };
  browser.runtime.onMessage.addListener(listener);
  return () => browser.runtime.onMessage.removeListener(listener);
}
