import { z } from "zod";
import chatModel from "../../../prompts/agent-tools/chat_change_model.md" with { type: "text" };
import chatDelete from "../../../prompts/agent-tools/chat_delete.md" with { type: "text" };
import chatExport from "../../../prompts/agent-tools/chat_export.md" with { type: "text" };
import chatFork from "../../../prompts/agent-tools/chat_fork.md" with { type: "text" };
import chatRename from "../../../prompts/agent-tools/chat_rename.md" with { type: "text" };
import { REASONING_EFFORTS } from "../../../shared/reasoning-effort";
import type { ModelConfig } from "../../config/schema";
import type { SessionSummary } from "../../core/services/storage";
import type { ToolResult } from "../../core/types";
import { defineTool, type Tool } from "../../tools/types";
import { markdownValue } from "../../util/markdown";
import { redact } from "../../util/redact";
import { parseAddress } from "../chats/report";
import { both, ChatId, config, existing, OptionalChat } from "./chat/common";
import { callingChat, chatEvents, spent } from "./chat/history";
import { lookupTools } from "./chat/lookup";
import { confirmations, perHost } from "./confirm";
import type { AgentHost } from "./host";

const fail = (error: string): ToolResult => ({ ok: false, output: "", error });

const price = (model: ModelConfig | undefined) =>
  model?.cost ? `$${model.cost.input} in, $${model.cost.output} out per million tokens` : undefined;

const deletionsOf = perHost(() => confirmations<SessionSummary[]>());
const switchesOf = perHost(() => confirmations<string>());

export function chatTools(host: AgentHost): Tool[] {
  const deletions = deletionsOf(host);
  const switches = switchesOf(host);
  const deleteKey = (ids: readonly string[]) => [...ids].sort().join("\n");
  const switchKey = (args: { chatId?: string | undefined; model: string }) =>
    `${args.chatId ?? ""}\n${args.model}`;

  return [
    ...lookupTools(host),
    defineTool({
      name: "chat_rename",
      description: chatRename,
      group: "chat",
      loading: "rare",
      roles: both,
      mutating: true,
      permission: () => "write",
      schema: z.object({ chatId: OptionalChat, title: z.string().min(1).max(72) }).strict(),
      async execute({ chatId, title }, context) {
        const id = chatId ?? callingChat(context);
        const reply = await host.command("sessions.rename", { id, title });
        const { session } = reply as { session: SessionSummary };
        return { ok: true, output: `Renamed chat ${id} to ${markdownValue(session.title)}.` };
      },
    }),
    defineTool({
      name: "chat_fork",
      description: chatFork,
      group: "chat",
      loading: "rare",
      roles: both,
      mutating: true,
      permission: () => "write",
      schema: z
        .object({
          chatId: OptionalChat,
          atMessage: z
            .number()
            .int()
            .min(1)
            .optional()
            .describe(
              "Number of a user message, counted from 1. The copy ends after the reply to it.",
            ),
        })
        .strict(),
      async execute({ chatId, atMessage }, context) {
        const id = chatId ?? callingChat(context);
        const reply = await host.command("sessions.fork", {
          id,
          ...(atMessage === undefined ? {} : { message: atMessage }),
        });
        const { session } = reply as { session: SessionSummary };
        return {
          ok: true,
          output: `Forked chat ${id}.\n- chatId: ${session.id}\n- title: ${markdownValue(redact(session.title))}\n\nThe original is unchanged.`,
        };
      },
    }),
    defineTool({
      name: "chat_export",
      description: chatExport,
      group: "chat",
      loading: "rare",
      roles: both,
      mutating: true,
      permission: () => "write",
      schema: z.object({ chatId: OptionalChat }).strict(),
      async execute({ chatId }, context) {
        const id = chatId ?? callingChat(context);
        const reply = await host.command("sessions.export", { id });
        const { path } = (reply as { exported: { path: string } }).exported;
        return {
          ok: true,
          output: `Exported chat ${id} to ${markdownValue(path)}. It holds one JSON event per line; attachments are copied next to it.`,
        };
      },
    }),
    defineTool({
      name: "chat_delete",
      description: chatDelete,
      group: "chat",
      loading: "rare",
      roles: both,
      mutating: true,
      permission: () => "write",
      risk: ({ chatIds }) => {
        const planned = deletions.name(deleteKey(chatIds));
        return planned
          ? {
              label: "Delete chats",
              detail: `Moves to the trash: ${planned.map((chat) => `"${redact(chat.title)}"`).join(", ")}`,
            }
          : undefined;
      },
      schema: z.object({ chatIds: z.array(ChatId).min(1).max(50) }).strict(),
      async execute({ chatIds }, context) {
        const current = callingChat(context);
        if (chatIds.some((id) => id === current || id === context.sessionId))
          return fail("This chat cannot delete itself. Leave its id out; nothing was deleted.");
        const key = deleteKey(chatIds);
        if (!deletions.take(key)) {
          const planned = await Promise.all(chatIds.map((id) => existing(host, id)));
          deletions.offer(key, planned);
          return {
            ok: true,
            output: [
              "Nothing is deleted yet. These chats would move to the trash:",
              ...planned.map((chat) => `- ${chat.id}: ${markdownValue(redact(chat.title))}`),
              "",
              "Call chat_delete again with the same chatIds to do it; the user is asked with these titles.",
            ].join("\n"),
          };
        }
        const lines: string[] = [];
        let failed = 0;
        for (const id of new Set(chatIds)) {
          context.signal.throwIfAborted();
          try {
            await host.command("sessions.delete", { id, confirm: true });
            lines.push(`- ${id}: moved to the trash`);
          } catch (error) {
            failed += 1;
            lines.push(
              `- ${id}: kept, ${redact(error instanceof Error ? error.message : String(error))}`,
            );
          }
        }
        return { ok: failed === 0, output: lines.join("\n") };
      },
    }),
    defineTool({
      name: "chat_change_model",
      description: chatModel,
      group: "chat",
      loading: "rare",
      roles: both,
      mutating: true,
      permission: () => "write",
      risk: (args) => {
        const detail = switches.name(switchKey(args));
        return detail ? { label: "Switch to a more expensive model", detail } : undefined;
      },
      schema: z
        .object({
          chatId: OptionalChat,
          model: z.string().min(3).max(300).describe("Address as provider/model."),
          reasoning: z.enum(REASONING_EFFORTS).optional(),
        })
        .strict(),
      async execute(args, context) {
        const id = args.chatId ?? callingChat(context);
        const current = await config(host);
        const target = parseAddress(current, args.model);
        const next = target && current.providers[target.provider]?.models[target.model];
        if (!target || !next)
          return fail(
            `${args.model} is not a connected model. Addresses are provider/model; a chat that has the \`chats\` tool lists them with its operation models.`,
          );
        await existing(host, id);
        const before = spent(await chatEvents(host, id)).choice ?? current;
        const old = current.providers[before.provider]?.models[before.model];
        const dearer =
          old?.cost &&
          next.cost &&
          (next.cost.input > old.cost.input || next.cost.output > old.cost.output);
        const key = switchKey(args);
        if (dearer && !switches.take(key)) {
          const detail = `${args.model} costs ${price(next)}; ${before.provider}/${before.model} costs ${price(old)}.`;
          switches.offer(key, detail);
          return {
            ok: true,
            output: `The model is not switched yet. ${detail} Call chat_change_model again with the same arguments to switch; the user is asked to confirm.`,
          };
        }
        await host.command("model.set", {
          sessionId: id,
          provider: target.provider,
          model: target.model,
          ...(args.reasoning ? { reasoning: args.reasoning } : {}),
        });
        const cost = price(next);
        return {
          ok: true,
          output: `Chat ${id} uses ${args.model}${args.reasoning ? ` with ${args.reasoning} reasoning` : ""} from its next turn.${cost ? ` Price: ${cost}.` : ""}`,
        };
      },
    }),
  ];
}
