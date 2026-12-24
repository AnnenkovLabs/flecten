import { realpath } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { shellPaths } from "../../security/shell-paths";
import type { PermissionAction, PermissionRequest } from "../../security/types";
import { parseApplyPatch } from "../../tools/apply-patch/parse";
import { GitHubToolSchema, SubagentGitHubToolSchema } from "../../tools/github/schema";
import type { Tool, ToolContext } from "../../tools/types";
import { isInside } from "../../tools/util/paths";
import { isObject } from "../../util/json";
import type { ToolCall } from "../types";
import { shellRisks } from "./shell-risk";

const FILE_ACTIONS: Record<string, PermissionAction> = {
  read: "read",
  grep: "read",
  glob: "read",
  lsp: "read",
  write: "write",
  edit: "write",
  apply_patch: "write",
  generate_image: "write",
  send_file: "read",
};
const INTERNAL = new Set(["ask", "ask_talker", "done", "task", "agent_chat", "todo"]);
const TERMINAL_READ = new Set(["read", "list"]);
const JOBS_READ = new Set(["list", "status", "output", "wait"]);
const GITHUB_NETWORK = new Set(["view", "list", "diff", "logs", "watch", "unwatch"]);

function projectGithub(tool: Tool) {
  return (
    tool.name === "github" &&
    tool.source === "builtin" &&
    (tool.schema === GitHubToolSchema || tool.schema === SubagentGitHubToolSchema)
  );
}

const CHATS_READ = new Set(["models", "list", "read"]);
const BASH_READ = new Set(["list", "read", "status", "output", "wait"]);

function actionFor(tool: Tool, args: Record<string, unknown>): PermissionAction | undefined {
  if (tool.source === "mcp") return "mcp";
  if (tool.source === "module") return args.operation === "activate" ? "skill" : undefined;
  if (tool.source === "skill") return "skill";
  if (INTERNAL.has(tool.name)) return undefined;
  if (tool.name === "context")
    return args.op === "begin" || args.op === "complete" || args.op === "block"
      ? undefined
      : "read";
  if (tool.name === "memory")
    return ["save", "forget", "reconcile"].includes(String(args.operation)) ? "write" : "read";
  if (tool.name === "atlas")
    return ["write", "card"].includes(String(args.operation)) ? "write" : "read";
  if (tool.name === "chats") return CHATS_READ.has(String(args.operation)) ? "read" : "write";
  if (projectGithub(tool)) return GITHUB_NETWORK.has(String(args.operation)) ? "network" : "write";
  if (tool.name === "worker") return args.operation === "status" ? "read" : "write";
  if (tool.name === "terminal") return TERMINAL_READ.has(String(args.op)) ? "read" : "shell";
  if (tool.name === "jobs") {
    const isRemote =
      Boolean(args.remote) || (typeof args.id === "string" && args.id.startsWith("remote-"));
    return !isRemote && JOBS_READ.has(String(args.op)) ? "read" : "shell";
  }
  if (tool.name === "bash") {
    const op = typeof args.op === "string" ? args.op : "run";
    const isRemote =
      Boolean(args.remote) || (typeof args.id === "string" && args.id.startsWith("remote-"));
    return !isRemote && BASH_READ.has(op) ? "read" : "shell";
  }
  if (tool.name === "batch_exec") return "shell";
  if (["web", "web_fetch", "web_search"].includes(tool.name)) return "network";
  return FILE_ACTIONS[tool.name] ?? (tool.mutating ? "write" : "read");
}

/** Resolve existing ancestors too, so a workspace symlink cannot hide a denied resource. */
async function canonical(path: string): Promise<string> {
  try {
    return await realpath(path);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
    const parent = dirname(path);
    if (parent === path) return path;
    return resolve(
      await canonical(parent),
      path.slice(parent.length + (parent.endsWith("/") ? 0 : 1)),
    );
  }
}

function pathsFor(name: string, args: Record<string, unknown>): string[] {
  if (name === "memory") return [".flecten/memory.json"];
  // Atlas paths are relative to an Atlas space, not to cwd.
  if (name === "atlas") return [];
  if (name === "apply_patch")
    return parseApplyPatch(String(args.patch)).flatMap((file) => [
      file.path,
      ...(file.moveTo ? [file.moveTo] : []),
    ]);
  if (name === "generate_image") {
    const inputs = [...(Array.isArray(args.images) ? args.images : []), args.mask];
    return [args.path ?? "generated-images", ...inputs].filter((path) => typeof path === "string");
  }
  if (name === "send_file" && Array.isArray(args.paths))
    return args.paths.filter((path) => typeof path === "string");
  if (name === "browser_network" && typeof args.saveTo === "string") return [args.saveTo];
  if (typeof args.path === "string") return [args.path];
  if (name === "grep" || name === "glob") return ["."];
  return [];
}

export function shellText(request: PermissionRequest): string | undefined {
  const args = request.args ?? {};
  const field =
    (request.tool === "terminal" || request.tool === "bash") && args.op === "write"
      ? "input"
      : "command";
  return typeof args[field] === "string" ? args[field] : undefined;
}

/** Only native, typed operations can declare a bounded effect. Names from MCP never do. */
export async function permissionRequest(
  call: ToolCall,
  tool: Tool,
  context: ToolContext,
): Promise<PermissionRequest | undefined> {
  const args = isObject(call.args) ? call.args : {};
  const native = tool.source === undefined || tool.source === "builtin";
  // A tool may state its own action and risk; a risk asks even where it needs no other prompt.
  const declared = native ? tool.permission : undefined;
  const risk = native ? tool.risk?.(args) : undefined;
  const action =
    context.providerProtection && ((native && tool.name === "task") || tool.source === "module")
      ? "skill"
      : declared
        ? (declared(args) ?? (risk ? "write" : undefined))
        : actionFor(tool, args);
  if (!action) return undefined;
  const command = shellText({ action, tool: tool.name, cwd: context.cwd, args });
  const usesTerminalCwd =
    tool.name === "terminal" ||
    (tool.name === "bash" && (args.interactive === true || args.op === "write"));
  const executionCwd =
    native && action === "shell"
      ? typeof args.cwd === "string"
        ? resolve(context.cwd, args.cwd)
        : usesTerminalCwd
          ? (context.terminals?.get(typeof args.id === "string" ? args.id : "default")?.snapshot()
              .cwd ?? context.cwd)
          : context.cwd
      : context.cwd;
  const paths =
    native && action === "shell"
      ? [
          executionCwd,
          ...(command === undefined ? [] : shellPaths(command, executionCwd)),
          ...(tool.name === "bash" && Array.isArray(args.expectedOutputs)
            ? args.expectedOutputs.flatMap((output) =>
                isObject(output) && typeof output.path === "string"
                  ? [resolve(executionCwd, output.path)]
                  : [],
              )
            : []),
        ]
      : native
        ? tool.name === "context"
          ? [resolve(context.logDir, "..", "pages")]
          : pathsFor(tool.name, args)
        : [];
  const resources = new Set<string>();
  for (const path of paths) {
    const absolute = resolve(context.cwd, path);
    resources.add(absolute);
    resources.add(await canonical(absolute));
  }
  const known =
    declared !== undefined ||
    FILE_ACTIONS[tool.name] !== undefined ||
    ["atlas", "chats", "memory", "todo", "bash", "terminal", "jobs", "worker", "context"].includes(
      tool.name,
    );
  const bounded =
    ((native && known && (action === "read" || action === "write")) || tool.source === "skill") &&
    [...resources].every((path) => isInside(context.cwd, path, context.authorizedExternalPaths));
  const humanOnly = Boolean(
    context.providerProtection &&
      (action !== "read" ||
        tool.source === "mcp" ||
        tool.source === "module" ||
        tool.source === "skill"),
  );
  const request: PermissionRequest = {
    ...(humanOnly ? { humanOnly: true } : {}),
    action,
    tool: tool.name,
    cwd: executionCwd,
    sessionId: context.approvalSessionId ?? context.sessionId,
    ...(context.permissionActor ? { actor: context.permissionActor } : {}),
    args,
    safety: bounded ? "bounded" : "unbounded",
    ...(action === "mcp" && (tool.readOnlyHint || !tool.mutating) ? { saysReadOnly: true } : {}),
    ...(paths[0] ? { path: resolve(context.cwd, paths[0]) } : {}),
    ...(resources.size ? { paths: [...resources] } : {}),
    ...(typeof args.why === "string" && args.why ? { reason: args.why } : {}),
  };
  const target =
    action === "shell"
      ? (command ??
        args.op ??
        (tool.name === "batch_exec" ? (args.why ?? "batch_exec") : undefined))
      : paths.length
        ? paths.join(" → ")
        : ((tool.name === "atlas" ? (args.path ?? args.board) : undefined) ??
          args.url ??
          args.query ??
          args.name ??
          args.id ??
          args.operation ??
          args.op);
  if (typeof target === "string") request.target = target;
  if (risk) request.risks = [{ id: tool.name, ...risk }];
  if (tool.name === "chats") {
    const chat = args.title ?? args.id ?? args.operation;
    if (typeof chat === "string") request.target = chat;
  }
  if (projectGithub(tool) && typeof args.operation === "string") {
    request.target =
      typeof args.number === "number" ? `${args.operation} #${args.number}` : args.operation;
    if (args.operation === "merge")
      request.risks = [
        {
          id: "github-merge",
          label: "Merge pull request",
          // Only what decides the merge: a title is the model's own text and merge ignores it.
          detail: `#${args.number} at commit ${String(args.headSha).slice(0, 7)}, ${args.method}`,
        },
      ];
  }
  if (action === "shell" && command !== undefined) {
    const risks = await shellRisks(
      command,
      typeof args.cwd === "string" ? args.cwd : undefined,
      context,
    );
    if (risks.length) request.risks = [...(request.risks ?? []), ...risks];
  }
  // Native module trust covers the exact manifest declaration. An MCP server's hints do not.
  // Explicit MCP denies/checkpoints remain authoritative, including parent policies.
  if (tool.source === "mcp" && tool.permissionSafety === "read-only") {
    const mcp = context.permissions?.check(request);
    if (mcp?.policy !== "deny" && !mcp?.humanOnly) {
      request.action = "read";
      request.safety = "bounded";
    }
  }
  return request;
}
