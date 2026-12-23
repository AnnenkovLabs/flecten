import { z } from "zod";
import applyDescription from "../../../prompts/agent-tools/worktree_apply.md" with { type: "text" };
import enterDescription from "../../../prompts/agent-tools/worktree_enter.md" with { type: "text" };
import leaveDescription from "../../../prompts/agent-tools/worktree_leave.md" with { type: "text" };
import listDescription from "../../../prompts/agent-tools/worktree_list.md" with { type: "text" };
import removeDescription from "../../../prompts/agent-tools/worktree_remove.md" with {
  type: "text",
};
import { locateRepo } from "../../sandbox/git";
import type { SandboxApply, SandboxView } from "../../sandbox/manager";
import type { SandboxRecord } from "../../sandbox/registry";
import { comparable, listCheckouts } from "../../sandbox/worktree";
import { defineTool, type Tool, type ToolContext } from "../../tools/types";
import type { MoveTime } from "../sandbox-move";
import type { AgentHost } from "./host";

const ROLES = ["talker", "worker"] as const;
/** Checking out a large repository and running its setup commands takes a while. */
const LONG_MS = 35 * 60_000;
/** The chat the person knows; a Worker or subagent runs under an id of its own. */
const chat = (context: ToolContext) => context.approvalSessionId ?? context.sessionId;
const id = z.string().min(1).max(64).describe("Sandbox id from worktree_list, like sb_1a2b3c4d.");
const discard = z
  .boolean()
  .optional()
  .describe("Delete uncommitted files and unmerged commits for good.");

function moved(when: MoveTime): string {
  return when === "now"
    ? "The chat works there from now on."
    : "The move takes effect when your turn ends: end it now with one short sentence. You continue in that folder by yourself, and until then changes are refused.";
}

function risky(label: string, discardChanges: boolean | undefined) {
  return discardChanges
    ? { label, detail: "Uncommitted files and unmerged commits of the copy are deleted for good." }
    : undefined;
}

function entry(item: SandboxView, self: string): string {
  const status = item.status;
  const work = status
    ? `${status.dirty} uncommitted, ${status.commits} commit(s)`
    : "folder is gone";
  const owner = item.owner.sessionId === self ? "this chat" : item.owner.kind;
  const label = item.owner.label ? ` "${item.owner.label}"` : "";
  return `- id: ${item.id}, path: ${item.path}, branch: ${item.branch}, owner: ${owner}${label}, work: ${work}${item.external ? ", made by the user" : ""}`;
}

export function worktreeTools(host: AgentHost): Tool[] {
  const tool = <T>(
    definition: Omit<Parameters<typeof defineTool<T>>[0], "group" | "roles" | "loading">,
  ) => defineTool<T>({ group: "worktree", roles: ROLES, loading: "rare", ...definition });

  return [
    tool<{ name?: string | undefined; path?: string | undefined }>({
      name: "worktree_enter",
      description: enterDescription,
      mutating: true,
      permission: () => "write",
      timeoutMs: () => LONG_MS,
      schema: z.strictObject({
        name: z.string().trim().min(1).max(200).optional().describe("Name of a new copy."),
        path: z.string().min(1).max(4096).optional().describe("Existing worktree to move into."),
      }),
      async execute(args, context) {
        if (args.name && args.path)
          return { ok: false, output: "", error: "Give name or path, not both." };
        const reply = (await host.command("sandboxes.enter", {
          sessionId: chat(context),
          ...args,
        })) as { sandbox: SandboxRecord; when: MoveTime; previous?: string };
        const { sandbox, when, previous } = reply;
        return {
          ok: true,
          output: [
            `This chat moves to ${sandbox.path}, branch ${sandbox.branch}.`,
            args.path ? "" : "Uncommitted work of the project folder does not come along.",
            previous ? `The copy at ${previous} stays.` : "",
            moved(when),
          ]
            .filter(Boolean)
            .join("\n"),
        };
      },
    }),
    tool<{ action: "keep" | "remove"; discardChanges?: boolean | undefined }>({
      name: "worktree_leave",
      description: leaveDescription,
      mutating: true,
      permission: () => "write",
      risk: (args) => risky("Discard work", args.action === "remove" ? args.discardChanges : false),
      timeoutMs: () => LONG_MS,
      schema: z.strictObject({ action: z.enum(["keep", "remove"]), discardChanges: discard }),
      async execute(args, context) {
        const reply = (await host.command("sandboxes.leave", {
          sessionId: chat(context),
          ...args,
        })) as { sandbox: SandboxRecord; when: MoveTime };
        const fate =
          args.action === "remove"
            ? "The copy is removed."
            : `The copy stays at ${reply.sandbox.path}, branch ${reply.sandbox.branch}.`;
        return {
          ok: true,
          output: `This chat goes back to the project folder. ${fate}\n${moved(reply.when)}`,
        };
      },
    }),
    tool<Record<string, never>>({
      name: "worktree_list",
      description: listDescription,
      permission: () => "read",
      schema: z.strictObject({}),
      async execute(_args, context) {
        const reply = (await host.command("sandboxes.list")) as { sandboxes: SandboxView[] };
        const known = new Set(
          await Promise.all(reply.sandboxes.map((item) => comparable(item.path))),
        );
        const repo = await locateRepo(context.cwd);
        const [main, ...others] = await listCheckouts(repo);
        const own: string[] = [];
        for (const item of others) {
          if (!known.has(await comparable(item.path)))
            own.push(`- path: ${item.path}, branch: ${item.branch ?? "detached"}`);
        }
        const self = chat(context);
        return {
          ok: true,
          output: [
            `Project folder: ${main?.path ?? repo.top}`,
            ...(reply.sandboxes.length
              ? ["", "Copies:", ...reply.sandboxes.map((item) => entry(item, self))]
              : ["", "No copies."]),
            ...(own.length ? ["", "Other worktrees of the user (enter by path):", ...own] : []),
          ].join("\n"),
        };
      },
    }),
    tool<{ id: string }>({
      name: "worktree_apply",
      description: applyDescription,
      mutating: true,
      permission: () => "write",
      timeoutMs: () => LONG_MS,
      schema: z.strictObject({ id }),
      async execute(args, context) {
        const reply = (await host.command("sandboxes.apply", {
          ...args,
          by: chat(context),
        })) as { apply: SandboxApply };
        const { apply } = reply;
        if (apply.applied)
          return {
            ok: true,
            output: `${apply.files} file(s) are now uncommitted changes of the project folder.`,
          };
        if (apply.reason === "no_changes")
          return { ok: true, output: "The copy has no changes to bring over." };
        return {
          ok: false,
          output: "",
          error: `The changes do not fit the project folder, so nothing was changed. Resolve it in the copy first.\n${apply.detail ?? ""}`,
        };
      },
    }),
    tool<{ id: string; discardChanges?: boolean | undefined }>({
      name: "worktree_remove",
      description: removeDescription,
      mutating: true,
      permission: () => "write",
      risk: (args) => risky("Discard work", args.discardChanges),
      schema: z.strictObject({ id, discardChanges: discard }),
      async execute(args, context) {
        await host.command("sandboxes.remove", {
          id: args.id,
          force: args.discardChanges === true,
          by: chat(context),
        });
        return { ok: true, output: `Removed ${args.id}.` };
      },
    }),
  ];
}
