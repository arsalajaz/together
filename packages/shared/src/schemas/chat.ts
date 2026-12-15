import { z } from "zod";
import { LIMITS } from "../constants";
import { participantIdSchema, timestampSchema } from "./common";

// Control characters (newlines included: messages are one line) and bidi overrides, which could
// make a message display as something it isn't.
// eslint-disable-next-line no-control-regex
const FORBIDDEN_CHAT_CHARS = /[\u0000-\u001f\u007f-\u009f‪-‮⁦-⁩]/;

export const chatTextSchema = z
  .string()
  .trim()
  .min(1, "Write a message")
  .max(LIMITS.chatMessageMaxLength, `At most ${LIMITS.chatMessageMaxLength} characters`)
  .refine((v) => !FORBIDDEN_CHAT_CHARS.test(v), "Message contains invalid characters");

export const chatMessageIdSchema = z.string().regex(/^[A-Za-z0-9_-]{12}$/, "Invalid message id");

/** A message in the room's chat. Kept in server memory only, and only while the room exists. */
export const chatMessageSchema = z.object({
  id: chatMessageIdSchema,
  participantId: participantIdSchema,
  /** The sender's name when they sent it, so it still reads right after they leave or rename. */
  displayName: z.string(),
  text: z.string(),
  /** Server clock. */
  sentAt: timestampSchema,
});

export type ChatMessage = z.infer<typeof chatMessageSchema>;

export const chatSendRequestSchema = z.object({ text: chatTextSchema });

export type ChatSendRequest = z.infer<typeof chatSendRequestSchema>;

export interface ChatHistoryResponse {
  /** Oldest first, at most `LIMITS.chatHistoryMax`. */
  messages: ChatMessage[];
}
