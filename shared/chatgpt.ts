import { z } from "zod";

/** Id of the provider that signing in with ChatGPT adds to the settings. */
export const CHATGPT_PROVIDER_ID = "chatgpt";

/** One usage window of a ChatGPT plan. Its length tells the five-hour one from the weekly one. */
export const ChatGptWindowSchema = z.object({
  minutes: z.number().int().positive(),
  usedPercent: z.number().min(0).max(100),
  /** Unix milliseconds. After it the window is empty again. */
  resetAt: z.number().optional(),
});

/** Which accounts serve before the others: every usable "burn_first", then "normal", then "preserve". */
export const ChatGptPrioritySchema = z.enum(["burn_first", "normal", "preserve"]);

export const ChatGptAccountSchema = z.object({
  id: z.string().min(1),
  email: z.string(),
  plan: z.string(),
  priority: ChatGptPrioritySchema,
  state: z.enum(["ready", "limited", "signed_out"]),
  /** Shortest window first. Empty until the first answer from ChatGPT. */
  windows: z.array(ChatGptWindowSchema),
  /** Unix milliseconds; only for "limited". */
  limitedUntil: z.number().optional(),
});

export const ChatGptStateSchema = z.object({
  accounts: z.array(ChatGptAccountSchema),
  /** The account requests go to now. */
  activeId: z.string().optional(),
  login: z.discriminatedUnion("state", [
    z.object({ state: z.literal("idle") }),
    z.object({ state: z.literal("pending"), url: z.string() }),
    z.object({ state: z.literal("error"), error: z.string() }),
  ]),
});

export const ChatGptChangedSchema = z.object({
  type: z.literal("chatgpt.changed"),
  state: ChatGptStateSchema,
});

export type ChatGptWindow = z.infer<typeof ChatGptWindowSchema>;
export type ChatGptPriority = z.infer<typeof ChatGptPrioritySchema>;
export type ChatGptAccount = z.infer<typeof ChatGptAccountSchema>;
export type ChatGptState = z.infer<typeof ChatGptStateSchema>;
