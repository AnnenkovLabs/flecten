import description from "../../../prompts/tool-description-chats.md" with { type: "text" };
import { ChatsArgsSchema } from "../../../shared/chats";
import { LED_SANDBOX_MS, LONG_MS } from "../../app/chats/daemon";
import { modelNotesText } from "../../app/chats/notes";
import type { ChatService } from "../../app/chats/service";
import type { HarnessConfig } from "../../config/schema";
import { defineTool, type Tool } from "../types";

/** The description ends with the notes on the models this chat can use. */
export function withModelNotes(tool: Tool, config: HarnessConfig): Tool {
  return { ...tool, description: `${description.trim()}\n\n${modelNotesText(config)}` };
}

export function chatsTool(chats: () => ChatService | undefined, config: HarnessConfig): Tool {
  return withModelNotes(
    defineTool({
      name: "chats",
      group: "chat",
      loading: "large",
      description: "",
      schema: ChatsArgsSchema,
      mutating: true,
      // A start may carry code to another computer and then wait for a sandbox there; an apply
      // has it packed there and carried back.
      timeoutMs: (args) => {
        if (args.operation === "start") return LONG_MS + LED_SANDBOX_MS + 60_000;
        return args.operation === "apply" ? 2 * LONG_MS + 60_000 : 120_000;
      },
      execute: async (args, context) => {
        const service = chats();
        if (!service) throw new Error("Chats are unavailable in this runtime.");
        try {
          return await service.execute(
            context.approvalSessionId ?? context.sessionId,
            args,
            context.signal,
          );
        } catch (error) {
          const message = error instanceof Error ? error.message : String(error);
          return { ok: false, output: "", error: message };
        }
      },
    }),
    config,
  );
}
