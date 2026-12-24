import { join, resolve } from "node:path";
import type { PermissionEngine } from "../../security/permissions";
import type { SandboxPolicy } from "../../security/sandbox";
import type { PermissionAction } from "../../security/types";
import { ToolRegistry } from "../../tools/registry";
import type { Tool, ToolLimits } from "../../tools/types";
import { compileModelProfile, toolsWaitUpTo } from "./model-profile";
import type { SessionOptions } from "./options";

const UNWIRED_MEMORY = new Set(["memory"]);
const NETWORK_TOOLS = new Set(["web_fetch", "web_search", "generate_image"]);
const needsNetwork = (tool: Tool) =>
  NETWORK_TOOLS.has(tool.name) || (tool.source === "builtin" && tool.group === "browser");
/** Merged into unified `bash`; kept registered in ToolRegistry for replay/compat only. */
const MERGED_EXECUTION_TOOLS = ["terminal", "jobs"] as const;
const BENCHMARK_ALWAYS_HIDDEN = [
  "ask",
  "memory",
  "skill",
  "module",
  "web_fetch",
  "web_search",
  "generate_image",
  "browser_open",
  "task",
  "lsp",
] as const;
const FRONTIER_BENCHMARK_EXTRA_HIDDEN = ["todo", "grep", "glob"] as const;
const DEFAULT_LIMITS: ToolLimits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 120_000,
  readLimitLines: 2_000,
};

function stripDoneMemory(tool: Tool): Tool {
  const params = tool.parameters as {
    properties?: Record<string, unknown>;
    required?: unknown;
    [key: string]: unknown;
  };
  if (!params.properties || !("memoryCandidates" in params.properties)) return tool;
  const { memoryCandidates: _, ...restProps } = params.properties;
  return {
    ...tool,
    parameters: {
      ...params,
      properties: restProps,
      ...(Array.isArray(params.required)
        ? { required: params.required.filter((key) => key !== "memoryCandidates") }
        : {}),
    },
  };
}

const HASHLINE_HINT =
  " In hashline mode read prints each line as LINE:HH|text. Prefer hashEdits with LINE:HH anchors copied from the latest read: replace or delete start..end, or insert_after start. For .py files prefer standard oldString/newString edits.";

/** Hash-anchored edits only exist for hashline profiles; other models never see the parameter. */
function editForProfile(tool: Tool, hashline: boolean): Tool {
  if (hashline) return { ...tool, description: `${tool.description}${HASHLINE_HINT}` };
  const params = tool.parameters as {
    properties?: Record<string, unknown>;
    [key: string]: unknown;
  };
  if (!params.properties || !("hashEdits" in params.properties)) return tool;
  const { hashEdits: _, ...properties } = params.properties;
  return { ...tool, parameters: { ...params, properties } };
}

/**
 * OpenAI GPT-5+ and Codex families are post-trained on `apply_patch`; all other models
 * perform best with `edit` + `write`. Hiding the unused family keeps schemas compact and
 * avoids tool-selection hesitation while keeping both resolvable for replay/aliases.
 */
export function usesPatchTool(modelId?: string): boolean {
  return compileModelProfile(modelId).editFormat === "apply_patch";
}

function actionsOf(tool: Tool): readonly PermissionAction[] {
  if (tool.source === "mcp") return [];
  if (tool.source === "skill") return ["skill"];
  if (tool.name === "generate_image") return ["write"];
  if (needsNetwork(tool)) return ["network"];
  if (tool.name === "bash" || tool.name === "batch_exec") return ["shell"];
  // terminal(read/list) and jobs(list/status/output/wait) use "read" per permission-request.ts.
  if (tool.name === "terminal" || tool.name === "jobs") return ["shell", "read"];
  if (["write", "edit", "apply_patch", "notebook_edit"].includes(tool.name)) {
    return ["write"];
  }
  if (tool.name === "read" || tool.name === "grep" || tool.name === "glob" || tool.name === "lsp") {
    return ["read"];
  }
  return [];
}

/**
 * Tools that cannot succeed or do not fit the active model/policy before a run begins.
 * Hidden from provider tool specs while staying resolvable for replay and permission checks.
 */
export function hiddenToolSpecs(
  tools: ToolRegistry,
  options: {
    cwd: string;
    model?: string | undefined;
    provider?: string | undefined;
    hasQuestions?: boolean | undefined;
    hasDiagnostics?: boolean | undefined;
    headless?: boolean | undefined;
    benchmark?: boolean | undefined;
    hasModules?: boolean | undefined;
    hasSkills?: boolean | undefined;
    includeDone?: boolean | undefined;
    permissions?: PermissionEngine | undefined;
    sandbox?: SandboxPolicy | undefined;
  },
): Set<string> {
  const hidden = new Set<string>(MERGED_EXECUTION_TOOLS);
  const {
    cwd,
    model,
    provider,
    hasQuestions,
    hasDiagnostics,
    headless,
    benchmark,
    hasModules,
    hasSkills,
    includeDone,
    permissions,
    sandbox,
  } = options;

  // Completion uses closed `<summary>...</summary>` in interactive runs and normal final prose
  // in plain/benchmark runs; `done` stays hidden unless explicitly opted in for strict goals.
  if (includeDone !== true) hidden.add("done");

  const profile =
    model !== undefined || provider !== undefined || benchmark === true
      ? compileModelProfile(model, provider)
      : undefined;

  if (profile) {
    if (profile.editFormat === "apply_patch") {
      if (tools.get("apply_patch")) {
        hidden.add("edit");
        if (!profile.keepWriteWithPatch) hidden.add("write");
      }
    } else if (tools.get("edit") || tools.get("write")) {
      hidden.add("apply_patch");
    }
  }
  if (hasQuestions === false || headless) hidden.add("ask");
  if (hasDiagnostics === false) hidden.add("lsp");
  if (headless) {
    if (!hasModules) hidden.add("module");
    if (!hasSkills) hidden.add("skill");
  }
  if (benchmark === true) {
    for (const name of BENCHMARK_ALWAYS_HIDDEN) hidden.add(name);
    if (profile?.archetype === "frontier-minimal") {
      for (const name of FRONTIER_BENCHMARK_EXTRA_HIDDEN) hidden.add(name);
    } else if (profile?.archetype === "structured-open") {
      hidden.add("todo");
    } else if (profile?.archetype === "guided-small") {
      hidden.add("batch_exec");
    }
  }

  for (const tool of tools.list()) {
    if (sandbox && !sandbox.allowNetwork && needsNetwork(tool)) {
      hidden.add(tool.name);
      continue;
    }
    if (!permissions) continue;
    const actions = actionsOf(tool);
    if (actions.length === 0) continue;
    if (actions.every((action) => permissions.isUnconditionallyDenied(action, tool.name, cwd))) {
      hidden.add(tool.name);
    }
  }
  return hidden;
}

export function sessionToolsForRun(
  tools: ToolRegistry,
  options: {
    cwd: string;
    hasMemory: boolean;
    model?: string | undefined;
    provider?: string | undefined;
    contextWindow?: number | undefined;
    hasQuestions?: boolean | undefined;
    hasDiagnostics?: boolean | undefined;
    headless?: boolean | undefined;
    benchmark?: boolean | undefined;
    hasModules?: boolean | undefined;
    hasSkills?: boolean | undefined;
    includeDone?: boolean | undefined;
    limits?: ToolLimits | undefined;
    permissions?: PermissionEngine | undefined;
    sandbox?: SandboxPolicy | undefined;
  },
): ToolRegistry {
  const hashline = compileModelProfile(options.model, options.provider).editFormat === "hashline";
  let base = (options.hasMemory ? tools : tools.without(UNWIRED_MEMORY)).reshape((tool) =>
    tool.name === "edit" ? editForProfile(tool, hashline) : tool,
  );
  // Which tools wait follows the model of this run, so a switch applies to the next one.
  if (options.model !== undefined)
    base = base.forModel(toolsWaitUpTo(options.model, options.provider, options.contextWindow));
  const hidden = hiddenToolSpecs(base, options);
  if (!options.hasMemory && base.get("done")) {
    const prevBase = base;
    const visible = new Set(prevBase.specs().map((spec) => spec.name));
    const mergedHidden = new Set(hidden);
    for (const tool of prevBase.list()) {
      if (!visible.has(tool.name) && !prevBase.waits(tool.name)) {
        mergedHidden.add(tool.name);
      }
    }
    base = new ToolRegistry(
      prevBase.list().map((tool) => (tool.name === "done" ? stripDoneMemory(tool) : tool)),
      {
        limits: options.limits ?? DEFAULT_LIMITS,
        deferred: prevBase.deferred,
        waitsUpTo: prevBase.waitsUpTo,
        ...(mergedHidden.size > 0 ? { hidden: mergedHidden } : {}),
        authorize: (tool, context) => prevBase.authorize(tool.name, context),
      },
    );
    return base;
  }
  return hidden.size > 0 ? base.hideSpecs(hidden) : base;
}

export function resolveRunTools(
  options: Pick<
    SessionOptions,
    "tools" | "cwd" | "model" | "permissions" | "sandbox" | "limits" | "modules"
  > & { providerId?: string | undefined; context?: SessionOptions["context"] | undefined },
  hasMemory: boolean,
  summaryWake: boolean,
  extras?: {
    hasQuestions?: boolean;
    hasDiagnostics?: boolean;
    headless?: boolean;
    benchmark?: boolean;
    hasModules?: boolean;
    hasSkills?: boolean;
    includeDone?: boolean;
  },
): ToolRegistry {
  if (summaryWake) return new ToolRegistry([], { limits: options.limits });
  const headless =
    extras?.headless ??
    (options as { headless?: boolean }).headless ??
    process.env.FLECTEN_CLI_HEADLESS === "1";
  const benchmark = extras?.benchmark ?? process.env.FLECTEN_BENCHMARK === "1";
  const modCatalog = (options.modules as { catalog?: { modules?: { size: number } } } | undefined)
    ?.catalog?.modules;
  const hasModules =
    extras?.hasModules ?? (modCatalog ? modCatalog.size > 0 : Boolean(options.modules));
  const hasSkills = extras?.hasSkills ?? Boolean(options.tools.get("skill"));
  return sessionToolsForRun(options.tools, {
    cwd: options.cwd,
    model: options.model,
    provider: options.providerId,
    contextWindow: options.context?.window,
    hasMemory,
    hasQuestions: extras?.hasQuestions,
    hasDiagnostics: extras?.hasDiagnostics,
    headless,
    benchmark,
    hasModules,
    hasSkills,
    includeDone: extras?.includeDone,
    limits: options.limits,
    permissions: options.permissions,
    sandbox: options.sandbox,
  });
}

export function sessionDiagnosticsAvailable(diagnostics: unknown): boolean {
  const probe = diagnostics as { hasLanguageServer?: () => boolean } | undefined;
  return probe?.hasLanguageServer?.() ?? Boolean(diagnostics);
}

export function stateScratchOverride(sessionId: string): { scratchDir?: string } {
  const stateDir = process.env.FLECTEN_STATE_DIR?.trim();
  return stateDir ? { scratchDir: join(resolve(stateDir), "scratch", sessionId) } : {};
}

export function sessionApprovalGates(
  options: Pick<SessionOptions, "approvalTimeoutMs" | "approvalSessionId" | "inheritedApprovals">,
  sessionId: string,
  questions: {
    gate(id: string): NonNullable<import("../../tools/types").ToolContext["questions"]>;
  },
  approvals: {
    gate(id: string): NonNullable<import("../../tools/types").ToolContext["approvals"]>;
  },
) {
  const id = options.approvalSessionId ?? sessionId;
  const ask = options.approvalTimeoutMs !== 0;
  const approval = options.inheritedApprovals ?? (ask ? approvals.gate(id) : undefined);
  return {
    ...(ask ? { questions: questions.gate(id) } : {}),
    ...(approval ? { approvals: approval } : {}),
  };
}
