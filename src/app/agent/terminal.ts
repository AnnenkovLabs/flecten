import { resolve } from "node:path";
import { z } from "zod";
import terminalRead from "../../../prompts/agent-tools/user_terminal_read.md" with { type: "text" };
import terminalRun from "../../../prompts/agent-tools/user_terminal_run.md" with { type: "text" };
import terminalStop from "../../../prompts/agent-tools/user_terminal_stop.md" with { type: "text" };
import terminalTabs from "../../../prompts/agent-tools/user_terminal_tabs.md" with { type: "text" };
import type { IdeTerminalResponse, TerminalTabInfo } from "../../../shared/terminal";
import type { ToolResult } from "../../core/types";
import { Vt100Screen } from "../../terminal/vt100";
import { defineTool, type Tool, type ToolContext } from "../../tools/types";
import { markdownCode, markdownValue } from "../../util/markdown";
import { redact } from "../../util/redact";
import type { AgentHost } from "./host";

const both = ["talker", "worker"] as const;
const SETTLE_MS = 1_500;
const Tab = z.string().min(1).max(200).describe("Tab id from user_terminal_tabs.");

const fail = (error: string): ToolResult => ({ ok: false, output: "", error });

async function terminal(
  host: AgentHost,
  args: Record<string, unknown>,
): Promise<IdeTerminalResponse> {
  return ((await host.command("ide.terminal", args)) as { terminal: IdeTerminalResponse }).terminal;
}

const tabList = async (host: AgentHost) => (await terminal(host, { action: "list" })).tabs ?? [];

function state(tab: TerminalTabInfo): string {
  if (!tab.running) return tab.exitCode === null ? "ended" : `ended with exit code ${tab.exitCode}`;
  if (tab.busy === undefined) return "open";
  return tab.busy ? "a program is running" : "at the prompt";
}

const openedBy = (tab: TerminalTabInfo) =>
  tab.openedByAgent ? "user_terminal_run" : tab.owner === "agent" ? "bash" : "user";

/** What the tab shows: the raw stream replayed on a screen, so redrawn lines read as seen. */
async function screen(host: AgentHost, id: string, lines: number): Promise<string> {
  const reply = await terminal(host, { action: "read", id, cursor: 0 });
  const view = new Vt100Screen(reply.tab?.cols ?? 100, reply.tab?.rows ?? 24, 5_000);
  view.write(reply.data);
  return redact(view.render()).split("\n").slice(-lines).join("\n");
}

function shown(tab: TerminalTabInfo, text: string, head: string): ToolResult {
  return {
    ok: true,
    output: `${head}\n\n${text ? markdownCode(text) : "Nothing is shown in the tab yet."}`,
    provenance: { source: "shell", ref: `terminal tab ${tab.id}` },
  };
}

/** Commands in the user's tabs run in their own shell, so the OS sandbox cannot hold them. */
const sandboxed = (context: ToolContext) =>
  (context.security?.().osSandbox ?? context.osSandbox)?.enabled === true;

export function terminalTools(host: AgentHost): Tool[] {
  return [
    defineTool({
      name: "user_terminal_tabs",
      description: terminalTabs,
      group: "terminal",
      loading: "rare",
      roles: both,
      permission: () => "read",
      schema: z.object({}).strict(),
      async execute() {
        const tabs = await tabList(host);
        return {
          ok: true,
          output: tabs.length
            ? tabs
                .map((tab) =>
                  [
                    `- tab: ${tab.id}`,
                    `  title: ${markdownValue(redact(tab.title))}`,
                    `  folder: ${markdownValue(redact(tab.cwd))}`,
                    `  opened by: ${openedBy(tab)}`,
                    `  state: ${state(tab)}`,
                  ].join("\n"),
                )
                .join("\n")
            : "The Terminal panel has no tabs.",
          provenance: { source: "shell", ref: "terminal tabs" },
        };
      },
    }),
    defineTool({
      name: "user_terminal_read",
      description: terminalRead,
      group: "terminal",
      loading: "common",
      roles: both,
      permission: () => "read",
      schema: z
        .object({
          tab: Tab.optional().describe(
            "Tab id. Leave out for the tab the user was in most recently.",
          ),
          lines: z.number().int().min(1).max(500).optional().describe("Last lines, default 80."),
        })
        .strict(),
      async execute({ tab: id, lines = 80 }) {
        const tabs = await tabList(host);
        const recent = tabs.toSorted((a, b) => b.lastActivityAt - a.lastActivityAt);
        const tab = id
          ? tabs.find((entry) => entry.id === id)
          : (recent.find((entry) => openedBy(entry) === "user") ?? recent[0]);
        if (!tab)
          return fail(
            id
              ? `There is no terminal tab ${id}. List them with user_terminal_tabs.`
              : "The Terminal panel has no tabs.",
          );
        return shown(
          tab,
          await screen(host, tab.id, lines),
          `Tab ${tab.id} (${markdownValue(redact(tab.title))}), ${state(tab)}.`,
        );
      },
    }),
    defineTool({
      name: "user_terminal_run",
      description: terminalRun,
      group: "terminal",
      loading: "rare",
      roles: both,
      mutating: true,
      permission: () => "shell",
      risk: ({ command }) => ({ label: "Run in your terminal", detail: redact(command) }),
      schema: z
        .object({
          command: z
            .string()
            .min(1)
            .max(4000)
            .describe("One line, typed as is and sent with Enter."),
          tab: Tab.optional().describe(
            "A tab user_terminal_run opened earlier. Leave out to open a new one.",
          ),
          title: z.string().min(1).max(80).optional().describe("Title of a new tab."),
          cwd: z.string().min(1).max(1000).optional().describe("Folder of a new tab."),
        })
        .strict(),
      async execute({ command, tab: id, title, cwd }, context) {
        if ([...command].some((character) => character < " " || character === "\x7f"))
          return fail("command is one line without control characters.");
        if (sandboxed(context))
          return fail(
            "The shell sandbox is on, and your terminal tabs would run outside it. Use `bash` with `interactive: true` instead; its tab also shows in the Terminal panel.",
          );
        let used = id;
        if (used) await terminal(host, { action: "run", id: used, data: command });
        else {
          const created = await terminal(host, {
            action: "create",
            agent: true,
            cwd: resolve(context.cwd, cwd ?? "."),
            ...(title ? { title } : {}),
          });
          used = created.tab?.id;
          if (!used) return fail("The terminal tab did not open.");
          await terminal(host, { action: "write", id: used, data: `${command}\r` });
        }
        await Bun.sleep(SETTLE_MS);
        context.signal.throwIfAborted();
        const tab = (await tabList(host)).find((entry) => entry.id === used);
        if (!tab) return fail(`Tab ${used} was closed right after the command was typed.`);
        return shown(
          tab,
          await screen(host, tab.id, 40),
          `Typed into tab ${tab.id}; ${state(tab)}. Read it later with user_terminal_read, end it with user_terminal_stop.`,
        );
      },
    }),
    defineTool({
      name: "user_terminal_stop",
      description: terminalStop,
      group: "terminal",
      loading: "rare",
      roles: both,
      mutating: true,
      permission: () => "shell",
      schema: z.object({ tab: Tab }).strict(),
      async execute({ tab: id }) {
        const tab = (await tabList(host)).find((entry) => entry.id === id);
        if (!tab) return fail(`There is no terminal tab ${id}. List them with user_terminal_tabs.`);
        if (!tab.openedByAgent)
          return fail(
            tab.owner === "agent"
              ? "That tab belongs to `bash`; end it there with op `stop` and its id."
              : "The user opened that tab. Ask them to stop it, or tell them what to press.",
          );
        await terminal(host, { action: "stop", id });
        return {
          ok: true,
          output: `Stopped tab ${id} and what ran in it. Its output stays visible.`,
        };
      },
    }),
  ];
}
