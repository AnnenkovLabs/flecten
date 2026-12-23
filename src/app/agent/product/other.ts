import { z } from "zod";
import linesListDescription from "../../../../prompts/agent-tools/lines_list.md" with {
  type: "text",
};
import linesSendDescription from "../../../../prompts/agent-tools/lines_send_message.md" with {
  type: "text",
};
import slashDescription from "../../../../prompts/agent-tools/list_slash_commands.md" with {
  type: "text",
};
import reportDescription from "../../../../prompts/agent-tools/report_problem.md" with {
  type: "text",
};
import { readDaemonRecord } from "../../../../shared/daemon-protocol.cjs";
import { productEnv } from "../../../../shared/environment.cjs";
import { type LinesState, LinesStateSchema } from "../../../../shared/lines";
import type { ServerLinkState } from "../../../../shared/server";
import type { SlashEntry } from "../../../commands/custom";
import { DaemonClient } from "../../../daemon/client";
import { defineTool, type Tool } from "../../../tools/types";
import { redact } from "../../../util/redact";
import { atServerHome } from "../../server-commands";
import type { AgentHost } from "../host";
import { ok, reads, reply, settingsOf, writes } from "./shared";

/** The composer's own commands; a test keeps the names equal to the interface's list. */
export const BUILTIN_SLASH = [
  ["new", "start a new chat"],
  ["model", "switch the model of the chat"],
  ["compact", "compact the context, optionally around a topic"],
  ["continue", "continue the current task"],
  ["find", "search the conversation"],
  ["terminal", "open the terminal"],
  ["permissions", "open the Access settings"],
  ["undo", "undo the last file change"],
  ["redo", "reapply the undone change"],
  ["rewind", "browse file checkpoints"],
  ["export", "save the chat as Markdown"],
] as const;

/** Sends a command to the Lines home, which the daemon runs beside this project. */
async function toLines(
  host: AgentHost,
  command: { type: "lines.state" | "lines.send" } & Record<string, unknown>,
  signal: AbortSignal,
): Promise<Record<string, unknown>> {
  const profile = productEnv("PROFILE")?.trim();
  const record = profile ? readDaemonRecord(profile) : null;
  if (!record)
    throw new Error("The Flecten background service is not running, so Lines is out of reach.");
  const client = new DaemonClient(record);
  const limit = AbortSignal.any([signal, AbortSignal.timeout(20_000)]);
  const home = (await client.workspaces(limit)).find((workspace) => workspace.lines);
  if (home) {
    const answer = await client.send(
      home.id,
      { ...command, requestId: crypto.randomUUID() },
      limit,
    );
    if (answer.ok !== true) throw new Error(String(answer.error ?? "Lines refused the command."));
    return answer;
  }
  const { state } = await reply<{ state: ServerLinkState }>(host, "link.state");
  if (state.status === "online") return atServerHome(command);
  throw new Error(
    "Lines is not set up on this profile yet. The user opens it once with the Lines button in the sidebar.",
  );
}

async function linesState(host: AgentHost, signal: AbortSignal): Promise<LinesState> {
  return LinesStateSchema.parse(await toLines(host, { type: "lines.state" }, signal));
}

export function otherTools(host: AgentHost): Tool[] {
  return [
    defineTool({
      ...reads,
      name: "lines_list",
      description: linesListDescription.trim(),
      schema: z.strictObject({}),
      provenance: () => ({ source: "file", ref: "Lines" }),
      async execute(_args, context) {
        const state = await linesState(host, context.signal);
        return ok(
          redact(
            [
              `# Lines${state.paused ? " (all paused)" : ""}, ${state.inbox.length} items wait for the user`,
              ...state.lines.map(
                ({ line, activity, paused, doing }) =>
                  `- ${line.name} (id ${line.id}): ${paused ? "paused" : activity}${doing ? `, ${doing}` : ""}. Projects: ${line.projects?.join(", ") ?? "all"}${line.role ? `. Role: ${line.role.slice(0, 200)}` : ""}`,
              ),
            ].join("\n"),
          ),
        );
      },
    }),
    defineTool({
      ...writes,
      name: "lines_send_message",
      description: linesSendDescription.trim(),
      schema: z.strictObject({
        line: z.string().min(1).describe("Name or id of the line."),
        message: z.string().trim().min(1).max(8000),
      }),
      async execute(args, context) {
        const state = await linesState(host, context.signal);
        const found = state.lines.find(
          ({ line }) => line.id === args.line || line.name === args.line,
        );
        if (!found)
          throw new Error(
            `No line is called ${args.line}. Lines: ${state.lines.map(({ line }) => line.name).join(", ") || "none"}.`,
          );
        const { info } = await settingsOf(host);
        await toLines(
          host,
          {
            type: "lines.send",
            lineId: found.line.id,
            // The line reads this as a message from the person, so it says who wrote it.
            text: `From the agent of a chat in ${info.project}, sent for the user:\n\n${args.message}`,
            context: [],
            origin: { device: "desktop", input: "text" },
          },
          context.signal,
        );
        return ok(`Sent to ${found.line.name}. Its answer appears in Lines.`);
      },
    }),
    defineTool({
      ...reads,
      name: "list_slash_commands",
      description: slashDescription.trim(),
      schema: z.strictObject({}),
      provenance: () => ({ source: "file", ref: "commands and skills" }),
      async execute() {
        const { commands } = await reply<{ commands: SlashEntry[] }>(host, "commands.list");
        return ok(
          [
            "# Built in",
            ...BUILTIN_SLASH.map(([name, what]) => `- /${name}: ${what}`),
            "# Commands and skills of this project and user",
            ...(commands.length
              ? commands.map(
                  (entry) =>
                    `- /${entry.name} (${entry.source})${entry.description ? `: ${entry.description.slice(0, 160)}` : ""}`,
                )
              : ["- none"]),
          ].join("\n"),
        );
      },
    }),
    defineTool({
      ...writes,
      name: "report_problem",
      description: reportDescription.trim(),
      schema: z.strictObject({}),
      async execute() {
        const { diagnostics } = await reply<{
          diagnostics: {
            path: string;
            report: { app: { version: string; platform: string }; recentErrors: unknown[] };
          };
        }>(host, "diagnostics.export");
        const { app, recentErrors } = diagnostics.report;
        return ok(
          `Diagnostics bundle saved to ${diagnostics.path}. It holds the app version (${app.version}) and platform (${app.platform}), local paths, a summary of the providers without keys, the names and types of settings without their values, counters and ${recentErrors.length} recent redacted errors. Nothing was sent. The user reviews the file and attaches it to an issue at https://github.com/AnnenkovLabs/flecten/issues.`,
        );
      },
    }),
  ];
}
