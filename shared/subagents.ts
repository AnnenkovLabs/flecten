import { z } from "zod";

const names = ["Milo", "Lumi", "Pip", "Kiki", "Nori", "Bobo"] as const;
export function subagentIdentity(index: number): { name: string; avatar: number } {
  const cycle = Math.floor(index / names.length);
  return {
    name: `${names[index % names.length]}${cycle ? ` ${cycle + 1}` : ""}`,
    avatar: index % names.length,
  };
}

export const SubagentInfoSchema = z.object({
  id: z.string().min(1),
  callId: z.string().min(1),
  name: z.string().min(1),
  avatar: z.number().int().min(0).max(5),
  agent: z.string().min(1),
  prompt: z.string(),
});
export type SubagentInfo = z.infer<typeof SubagentInfoSchema>;
export const SubagentResultSchema = z.object({
  ok: z.boolean(),
  summary: z.string(),
  data: z.unknown().optional(),
  error: z.string().optional(),
  usage: z.object({
    input: z.number(),
    output: z.number(),
    cached: z.number(),
    cost: z.number().optional(),
    reasoning: z.number().optional(),
    cacheWrite: z.number().optional(),
  }),
});
export type SubagentResult = z.infer<typeof SubagentResultSchema>;
export type SubagentEnvelope<T> =
  | { type: "subagent.started"; sessionId: string; subagent: SubagentInfo }
  | { type: "subagent.event"; sessionId: string; id: string; event: T }
  | {
      type: "subagent.finished";
      sessionId: string;
      id: string;
      result: SubagentResult;
      cancelled: boolean;
    };

const participant = z.object({ id: z.string().min(1), name: z.string().min(1) });
export const ChatTargetSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("team") }).strict(),
  z
    .object({ kind: z.literal("direct"), ids: z.tuple([z.string().min(1), z.string().min(1)]) })
    .strict(),
]);
export type ChatTarget = z.infer<typeof ChatTargetSchema>;
export const ChatPostSchema = z
  .object({
    target: ChatTargetSchema,
    text: z
      .string()
      .min(1)
      .max(4000)
      .refine((text) => text.trim().length > 0),
    replyTo: z.string().min(1).optional(),
  })
  .strict();
export type ChatPost = z.infer<typeof ChatPostSchema>;

export const AgentMessageSchema = z.object({
  id: z.string().min(1),
  from: participant,
  to: participant,
  alsoTo: participant.optional(),
  sentAt: z.number().int().nonnegative().max(8_640_000_000_000_000),
  text: z.string().min(1).max(4000),
  replyTo: z.string().optional(),
});
export type AgentMessage = z.infer<typeof AgentMessageSchema>;
/** A user can join an existing dialogue without changing its participants. */
export function dialogue(
  message: AgentMessage,
): [AgentMessage["from"], AgentMessage["from"]] | null {
  if (message.to.id === "team") return null;
  return message.alsoTo ? [message.to, message.alsoTo] : [message.from, message.to];
}
export const SubagentUpdateSchema = z.discriminatedUnion("kind", [
  z.object({ kind: z.literal("message"), message: AgentMessageSchema }),
  z.object({ kind: z.literal("peers"), allowed: z.boolean() }),
  z.object({ kind: z.literal("pause"), paused: z.boolean() }),
  z.object({ kind: z.literal("delete") }),
]);
export type SubagentUpdate = z.infer<typeof SubagentUpdateSchema>;
