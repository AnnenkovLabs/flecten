import { z } from "zod";
import type { HarnessConfig } from "../../../config/schema";
import type { SessionSummary } from "../../../core/services/storage";
import type { AgentHost } from "../host";
import { chats } from "./history";

export const both = ["talker", "worker"] as const;
export const ChatId = z.string().min(1).max(200);
export const OptionalChat = ChatId.optional().describe("Id of the chat. Leave out for this chat.");

export async function config(host: AgentHost): Promise<HarnessConfig> {
  const reply = await host.command("settings.get");
  return (reply as { settings: { config: HarnessConfig } }).settings.config;
}

export async function existing(host: AgentHost, id: string): Promise<SessionSummary> {
  const found = (await chats(host)).find((chat) => chat.id === id);
  if (!found) throw new Error(`There is no chat ${id}. Find the id with chat_search.`);
  return found;
}
