import type { ChildChat } from "../../core/subagents/chat";
import { defineTool } from "../types";
import { chatSchema } from "./schema";

export function agentChatTool(chat: ChildChat) {
  return defineTool({
    name: "agent_chat",
    description:
      "List contacts, send a message, read dialogue history or receive the next message.",
    schema: chatSchema,
    timeoutMs: (args) => (args.timeoutMs ?? 60_000) + 5000,
    execute: async (args, context) => ({
      ok: true,
      output: await chat.execute(args, context.signal),
    }),
  });
}
