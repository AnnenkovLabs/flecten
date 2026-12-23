import { ChatGptPrioritySchema } from "../../shared/chatgpt";
import { flag, required } from "./server-input";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service-types";

export const CHATGPT_COMMANDS = [
  "chatgpt.status",
  "chatgpt.login",
  "chatgpt.login.cancel",
  "chatgpt.priority",
  "chatgpt.remove",
] as const;
export type ChatGptCommandType = (typeof CHATGPT_COMMANDS)[number];

export function chatGptHandlers(app: AppService): Record<ChatGptCommandType, Handler> {
  return {
    "chatgpt.status": async (command) => ({
      chatgpt: await app.chatgpt.state(flag(command, "refresh")),
    }),
    "chatgpt.login": () => ({ chatgpt: app.chatgpt.login() }),
    "chatgpt.login.cancel": () => ({ chatgpt: app.chatgpt.cancelLogin() }),
    "chatgpt.priority": async (command) => ({
      chatgpt: await app.chatgpt.prioritize(
        required(command, "id"),
        ChatGptPrioritySchema.parse(command.priority),
      ),
    }),
    "chatgpt.remove": async (command) => ({
      chatgpt: await app.chatgpt.remove(required(command, "id")),
    }),
  };
}
