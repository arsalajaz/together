import { browser } from "wxt/browser";
import { z } from "zod";
import { roomIdSchema, sessionTokenSchema } from "@vibe/shared";

/**
 * Session metadata kept in `storage.session` (memory only, cleared when the browser closes, not
 * readable by content scripts). This is all the extension persists to restore its state after
 * the service worker or offscreen document restarts.
 */
const persistedSchema = z.object({
  session: z
    .object({
      roomId: roomIdSchema,
      sessionToken: sessionTokenSchema,
      /** Connected with a code from the Vibe app, whose person this extension acts for. */
      paired: z.boolean().default(false),
    })
    .nullable()
    .default(null),
  netflixTabId: z.number().int().nullable().default(null),
  sharingTabId: z.number().int().nullable().default(null),
  bridgeTabIds: z.array(z.number().int()).default([]),
});

export type Persisted = z.infer<typeof persistedSchema>;
const KEY = "vibe";

export async function loadPersisted(): Promise<Persisted> {
  const raw = (await browser.storage.session.get(KEY))[KEY];
  const parsed = persistedSchema.safeParse(raw ?? {});
  return parsed.success ? parsed.data : persistedSchema.parse({});
}

export async function savePersisted(patch: Partial<Persisted>): Promise<Persisted> {
  const next = { ...(await loadPersisted()), ...patch };
  await browser.storage.session.set({ [KEY]: next });
  return next;
}

/** Non-sensitive popup preference. */
export async function loadDisplayName(): Promise<string> {
  const raw = (await browser.storage.local.get("displayName")).displayName;
  return typeof raw === "string" ? raw.slice(0, 32) : "";
}

export async function saveDisplayName(displayName: string): Promise<void> {
  await browser.storage.local.set({ displayName });
}
