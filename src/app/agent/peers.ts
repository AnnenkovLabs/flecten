import { z } from "zod";
import chatPeers from "../../../prompts/agent-tools/chats_working_nearby.md" with { type: "text" };
import chatMessage from "../../../prompts/agent-tools/message_another_chat.md" with {
  type: "text",
};
import { defineTool, type Tool } from "../../tools/types";
import { both, ChatId } from "./chat/common";
import { callingChat } from "./chat/history";
import type { AgentHost } from "./host";

/** Messaging between chats that work side by side. */
export function peerTools(host: AgentHost): Tool[] {
  const peers = () => {
    if (!host.peers) throw new Error("Other chats are unavailable in this runtime.");
    return host.peers;
  };
  return [
    defineTool({
      name: "chats_working_nearby",
      description: chatPeers,
      group: "chat",
      loading: "common",
      roles: both,
      permission: () => "read",
      schema: z.object({}).strict(),
      execute: async (_args, context) => peers().list(callingChat(context), context.signal),
    }),
    defineTool({
      name: "message_another_chat",
      description: chatMessage,
      group: "chat",
      loading: "common",
      roles: both,
      mutating: true,
      permission: () => null,
      schema: z
        .object({
          chatId: ChatId.describe(
            "Id of the other chat, from chats_working_nearby or from its message.",
          ),
          message: z.string().trim().min(1).max(8_000),
        })
        .strict(),
      execute: async ({ chatId, message }, context) =>
        peers().send(callingChat(context), chatId, message),
    }),
  ];
}
