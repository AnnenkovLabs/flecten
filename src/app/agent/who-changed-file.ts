import { existsSync } from "node:fs";
import { relative, resolve, sep } from "node:path";
import { z } from "zod";
import description from "../../../prompts/agent-tools/who_changed_file.md" with { type: "text" };
import { defineTool, type Tool, type ToolContext } from "../../tools/types";
import { isInside, resolveToolPath } from "../../tools/util/paths";
import { canReadSearchPath } from "../../tools/util/read-permission";
import { both } from "./chat/common";
import { callingChat } from "./chat/history";
import type { AgentHost } from "./host";

/** The same checks `read` passes, also for a file that no longer exists. */
const readable = (context: ToolContext) => async (path: string) =>
  existsSync(path)
    ? canReadSearchPath(context, path, "who_changed_file")
    : ((await context.sandbox?.checkRead(path))?.allowed ?? true);

/** Which chat made the edits of a file, so agents can agree before touching them. */
export function whoChangedFileTools(host: AgentHost): Tool[] {
  return [
    defineTool({
      name: "who_changed_file",
      description,
      group: "chat",
      loading: "common",
      roles: both,
      permission: () => "read",
      schema: z
        .object({
          path: z.string().min(1).describe("A file or a folder of the project."),
          line: z.number().int().min(1).optional().describe("Say who wrote this line."),
          endLine: z.number().int().min(1).optional().describe("Last line, with line."),
          limit: z.number().int().min(1).max(50).optional().describe("Entries, 10 by default."),
          showChanges: z.boolean().optional().describe("Add the diff of each entry."),
        })
        .strict(),
      async execute(args, context) {
        const peers = host.peers;
        if (!peers) throw new Error("File history is unavailable in this runtime.");
        const absolute = resolveToolPath(context.cwd, args.path);
        // A chat in a worktree may name a file of the project by its full path.
        const folder = [context.cwd, peers.project].find((root) => isInside(root, absolute));
        if (!folder)
          return {
            ok: false,
            output: "",
            error: "who_changed_file covers only files of this project.",
          };
        return peers.history(callingChat(context), {
          path: relative(resolve(folder), absolute).split(sep).join("/"),
          folder,
          line: args.line,
          endLine: args.endLine,
          limit: args.limit ?? 10,
          showChanges: args.showChanges,
          readable: readable(context),
          signal: context.signal,
        });
      },
    }),
  ];
}
