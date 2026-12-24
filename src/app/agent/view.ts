import { isAbsolute, relative, resolve, sep } from "node:path";
import { z } from "zod";
import appearanceChangeDescription from "../../../prompts/agent-tools/appearance_change.md" with {
  type: "text",
};
import appearanceReadDescription from "../../../prompts/agent-tools/appearance_read.md" with {
  type: "text",
};
import notifyDescription from "../../../prompts/agent-tools/notify_user.md" with { type: "text" };
import editorDescription from "../../../prompts/agent-tools/open_in_external_editor.md" with {
  type: "text",
};
import layoutDescription from "../../../prompts/agent-tools/see_what_user_has_open.md" with {
  type: "text",
};
import revealDescription from "../../../prompts/agent-tools/show_in_file_manager.md" with {
  type: "text",
};
import closeDescription from "../../../prompts/agent-tools/window_close_pane.md" with {
  type: "text",
};
import chatDescription from "../../../prompts/agent-tools/window_open_chat.md" with {
  type: "text",
};
import paneDescription from "../../../prompts/agent-tools/window_open_pane.md" with {
  type: "text",
};
import settingsPageDescription from "../../../prompts/agent-tools/window_open_settings.md" with {
  type: "text",
};
import sidebarDescription from "../../../prompts/agent-tools/window_sidebar.md" with {
  type: "text",
};
import draftDescription from "../../../prompts/agent-tools/write_draft_in_prompt_input.md" with {
  type: "text",
};
import {
  AGENT_UI_PANES,
  AGENT_UI_SETTINGS_PAGES,
  type AgentUiAction,
} from "../../../shared/agent-ui";
import { defineTool, type Tool, type ToolContext } from "../../tools/types";
import { type AgentHost, NoWindowError } from "./host";
import { settingsTools } from "./view/settings";
import { markdown } from "./view/text";

const ROLES = ["talker", "worker"] as const;
const silent = () => null;
/** The chat the person knows; a Worker or subagent runs under an id of its own. */
const chat = (context: ToolContext) => context.approvalSessionId ?? context.sessionId;
const filePath = z.string().min(1).max(4096);
const line = z.number().int().positive().optional().describe("Line number, starting at 1.");

function inProject(context: ToolContext, path: string): string {
  const full = resolve(context.cwd, path);
  const inner = relative(context.cwd, full);
  if (inner === ".." || inner.startsWith(`..${sep}`) || isAbsolute(inner))
    throw new Error(`${path} is outside this project. Give a path inside ${context.cwd}.`);
  return full;
}

export function viewTools(host: AgentHost): Tool[] {
  async function run(context: ToolContext, action: AgentUiAction) {
    const data = await host.ui(chat(context), action, context.signal);
    return { ok: true, output: markdown(data) };
  }
  const tool = <T>(
    definition: Omit<Parameters<typeof defineTool<T>>[0], "group" | "roles" | "permission">,
  ) => defineTool<T>({ group: "window", roles: ROLES, permission: silent, ...definition });

  return [
    tool({
      name: "see_what_user_has_open",
      description: layoutDescription,
      loading: "common",
      schema: z.strictObject({}),
      execute: (_args, context) => run(context, { kind: "layout" }),
    }),
    tool({
      name: "window_open_pane",
      description: paneDescription,
      loading: "rare",
      schema: z.strictObject({
        pane: z.enum(AGENT_UI_PANES),
        path: filePath
          .optional()
          .describe(
            "File for file and ide, relative to the project. Page or board for atlas and kanban.",
          ),
        line,
        id: z
          .string()
          .min(1)
          .max(200)
          .optional()
          .describe("Subagent id, terminal tab id, or pull request number for pull."),
      }),
      execute: (args, context) => run(context, { kind: "pane.open", ...args }),
    }),
    tool({
      name: "window_close_pane",
      description: closeDescription,
      loading: "rare",
      schema: z.strictObject({}),
      execute: (_args, context) => run(context, { kind: "pane.close" }),
    }),
    tool({
      name: "window_sidebar",
      description: sidebarDescription,
      loading: "rare",
      schema: z.strictObject({ open: z.boolean() }),
      execute: (args, context) => run(context, { kind: "sidebar", ...args }),
    }),
    tool({
      name: "window_open_chat",
      description: chatDescription,
      loading: "rare",
      schema: z.strictObject({
        chatId: z.string().min(1).max(200),
        place: z
          .enum(["main", "split"])
          .describe("split opens the chat as a tab beside the conversation."),
      }),
      execute: (args, context) =>
        run(context, { kind: "chat.open", sessionId: args.chatId, place: args.place }),
    }),
    tool({
      name: "window_open_settings",
      description: settingsPageDescription,
      loading: "rare",
      schema: z.strictObject({ page: z.enum(AGENT_UI_SETTINGS_PAGES).optional() }),
      execute: (args, context) => run(context, { kind: "settings.open", ...args }),
    }),
    tool({
      name: "show_in_file_manager",
      description: revealDescription,
      loading: "rare",
      schema: z.strictObject({ path: filePath }),
      execute: async (args, context) =>
        run(context, { kind: "reveal", path: inProject(context, args.path) }),
    }),
    tool({
      name: "open_in_external_editor",
      description: editorDescription,
      loading: "rare",
      schema: z.strictObject({ path: filePath, line }),
      execute: async (args, context) =>
        run(context, {
          kind: "editor",
          path: inProject(context, args.path),
          ...(args.line === undefined ? {} : { line: args.line }),
        }),
    }),
    tool({
      name: "write_draft_in_prompt_input",
      description: draftDescription,
      loading: "rare",
      schema: z.strictObject({ text: z.string().trim().min(1).max(20_000) }),
      execute: (args, context) => run(context, { kind: "draft", ...args }),
    }),
    tool({
      name: "notify_user",
      description: notifyDescription,
      loading: "rare",
      schema: z.strictObject({
        message: z
          .string()
          .min(1)
          .max(199)
          .refine((text) => !text.includes("\n") && !text.includes("\r"), "Write one line."),
      }),
      execute: async (args, context) => {
        try {
          const data = await host.ui(
            chat(context),
            { kind: "notify", title: "Flecten", message: args.message },
            context.signal,
          );
          return {
            ok: true,
            output: data.shown
              ? "The notification was shown."
              : "Skipped: the person is looking at this chat, so say it in your answer.",
          };
        } catch (error) {
          if (!(error instanceof NoWindowError)) throw error;
          return {
            ok: true,
            output:
              "No desktop window confirmed the notification. Paired phones with notifications on still receive it.",
          };
        }
      },
    }),
    defineTool({
      name: "appearance_read",
      description: appearanceReadDescription,
      group: "settings",
      loading: "rare",
      roles: ROLES,
      permission: silent,
      schema: z.strictObject({}),
      execute: (_args, context) => run(context, { kind: "appearance.read" }),
    }),
    defineTool({
      name: "appearance_change",
      description: appearanceChangeDescription,
      group: "settings",
      loading: "rare",
      roles: ROLES,
      permission: silent,
      schema: z.strictObject({
        theme: z.string().max(40).optional(),
        language: z.string().max(20).optional().describe("Locale id such as en or uk."),
        scale: z.number().int().optional().describe("Interface scale in percent."),
      }),
      execute: (args, context) => run(context, { kind: "appearance.change", ...args }),
    }),
    ...settingsTools(host),
  ];
}
