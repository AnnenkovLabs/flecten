import { z } from "zod";
import { MoveFileSchema, MoveIdSchema } from "./moves";
import { QuestionAnswerSchema } from "./question";
import { REASONING_EFFORTS } from "./reasoning-effort";

/** Set on a chat another chat started: who runs it and which model it was given. */
export const StartedBySchema = z.object({ chat: z.string().min(1), model: z.string().min(1) });
export type StartedBy = z.infer<typeof StartedBySchema>;

export const CHAT_OPERATIONS = [
  "models",
  "start",
  "list",
  "read",
  "send",
  "answer",
  "stop",
  "apply",
  "computers",
] as const;

export const ChatsArgsSchema = z
  .object({
    operation: z.enum(CHAT_OPERATIONS),
    id: z.string().min(1).optional().describe("Chat id from start or list"),
    title: z.string().trim().min(1).max(72).optional().describe("Name of the chat in the sidebar"),
    brief: z
      .string()
      .trim()
      .min(1)
      .optional()
      .describe("The whole task, for a reader who saw none of this chat"),
    model: z
      .string()
      .min(1)
      .optional()
      .describe("Exact provider/model address from the list below or from models"),
    reasoning: z.enum(REASONING_EFFORTS).optional(),
    sandbox: z.boolean().optional().describe("Give the chat its own git worktree and branch"),
    message: z.string().trim().min(1).optional(),
    questionId: z.string().min(1).optional(),
    answers: QuestionAnswerSchema.array().min(1).max(6).optional(),
    query: z.string().trim().min(1).max(200).optional().describe("Filters models or list by text"),
    computer: z
      .string()
      .trim()
      .min(1)
      .max(80)
      .optional()
      .describe("Another computer, by the name computers prints"),
    folder: z
      .string()
      .min(1)
      .max(4096)
      .optional()
      .describe("start on another computer: a folder of its list, for work on another project"),
  })
  .strict();
export type ChatsArgs = z.infer<typeof ChatsArgsSchema>;

/** `data` of a `chats` result about one chat; the interface opens the chat from it. */
export const ChatResultSchema = z.object({
  kind: z.literal("chat"),
  sessionId: z.string(),
  title: z.string(),
  model: z.string().optional(),
  /** Set for a chat on another computer; `cwd` is its folder there. */
  computer: z.object({ id: z.string(), name: z.string() }).optional(),
  cwd: z.string().optional(),
});
export type ChatResult = z.infer<typeof ChatResultSchema>;

const Policy = z.enum(["deny", "auto", "ask", "allow"]);

/** What the leading chat may do on its computer: a chat it leads elsewhere gets no more. */
export const LedAccessSchema = z.object({
  permissions: z.object({
    read: Policy,
    write: Policy,
    shell: Policy,
    network: Policy,
    mcp: Policy,
    skill: Policy,
    externalPath: Policy,
    destructive: Policy,
  }),
  sandbox: z.object({ enabled: z.boolean(), allowNetwork: z.boolean() }),
});
export type LedAccess = z.infer<typeof LedAccessSchema>;

const ChatId = z.string().min(1).max(200);
const Commit = z.string().regex(/^([0-9a-f]{40}|[0-9a-f]{64})$/);

/** A git bundle with code only: `work` is the commit that holds a folder as it was. */
export const CodeSchema = z.object({ id: MoveIdSchema, file: MoveFileSchema, work: Commit });
export type Code = z.infer<typeof CodeSchema>;

/** `chats.led`: the `chats` tool of a chat that lives on another computer, run on this one. */
export const LedCommandSchema = z.object({
  leader: z.object({ id: ChatId, title: z.string().max(200), computer: z.string().min(1).max(80) }),
  args: ChatsArgsSchema,
  /** Needed to start a chat. */
  access: LedAccessSchema.optional(),
  /** The id the started chat gets. */
  chat: ChatId.optional(),
  /** With `stop`: the chat and its sandbox are removed. */
  drop: z.boolean().optional(),
  /** With `drop`: what landed in a folder made for the chat, to be taken out of it again. */
  unland: Commit.optional(),
});
export type LedCommand = z.infer<typeof LedCommandSchema>;

export const LedNewsSchema = z.object({
  /** What the leading chat is woken with; null when there is nothing new. */
  prompt: z.string().nullable(),
  /** The states the prompt covers; `chats.led.heard` marks exactly these as delivered. */
  chats: z.array(z.object({ chat: ChatId, state: z.string(), news: z.string() })),
  /** Every chat of the leader there; `sandbox` says whether its sandbox still exists. */
  states: z.array(z.object({ chat: ChatId, state: z.string(), sandbox: z.boolean() })),
});
export type LedNews = z.infer<typeof LedNewsSchema>;
