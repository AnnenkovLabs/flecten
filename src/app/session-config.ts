import {
  BudgetsConfigSchema,
  CheckpointsConfigSchema,
  type HarnessConfig,
  PermissionsConfigSchema,
  TerminalConfigSchema,
} from "../config/schema";
import { estimateTokens, PROFILE_4 } from "../context";
import type { PromptTextPart } from "../context/prompt-budget";
import {
  buildPrompt,
  configuredBudget,
  type PromptSection,
  type PromptStamp,
  promptStamp,
} from "../core/prompt";
import type { BudgetLimits, UsagePrice } from "../core/session/budget";
import { compileModelProfile, isFrontierModel, toolsWaitUpTo } from "../core/session/model-profile";
import type { Usage } from "../core/types";
import { fullTerminalEnvAllowlist, type TerminalSettingsInput } from "../terminal/settings";
import type { ToolRegistry } from "../tools/registry";
import { TOOL_SEARCH } from "../tools/tool-search";
import { contextWindow, costOf, modelOf } from "./provider-state";
import { toolSearchSection } from "./tool-search-section";

/** Terminal settings from the config: shell, env, scrollback, timeouts, ANSI, notifications, limits. */
export function terminalSettings(config: HarnessConfig): TerminalSettingsInput {
  const terminal = config.terminal ?? TerminalConfigSchema.unwrap().parse({});
  const envAllowlist =
    terminal.envAllowlist ??
    (config.sandbox?.enabled === false ? fullTerminalEnvAllowlist() : undefined);
  return {
    ...(terminal.shell ? { shell: terminal.shell } : {}),
    ...(envAllowlist ? { envAllowlist } : {}),
    scrollback: terminal.scrollback,
    timeouts: {
      commandMs: terminal.commandTimeoutMs,
      jobWaitMs: terminal.jobWaitMs,
      ...(terminal.jobTimeoutMs ? { jobMs: terminal.jobTimeoutMs } : {}),
    },
    ansi: terminal.ansi,
    notifications: terminal.notifyOnExit,
    limits: {
      maxProcesses: terminal.maxProcesses,
      maxMemoryBytes: terminal.maxMemoryMb * 1024 * 1024,
      ...(terminal.ports === undefined ? {} : { ports: terminal.ports }),
    },
  };
}

export function runBudgets(config: HarnessConfig): BudgetLimits {
  const budgets = config.budgets ?? BudgetsConfigSchema.unwrap().parse({});
  return {
    ...(budgets.maxTokens === undefined ? {} : { maxTokens: budgets.maxTokens }),
    ...(budgets.maxCostUsd === undefined ? {} : { maxCostUsd: budgets.maxCostUsd }),
    ...(budgets.maxWallClockMs === undefined ? {} : { maxWallClockMs: budgets.maxWallClockMs }),
  };
}

/** Price of a usage with the active model and variant; undefined when the model has no price. */
export function usagePrice(config: HarnessConfig): UsagePrice {
  const model = modelOf(config);
  const variant = config.variant;
  return (usage: Usage) => costOf(usage, model, variant);
}

export function approvalTimeout(config: HarnessConfig): number {
  if (process.env.FLECTEN_CLI_HEADLESS === "1") return 0;
  return (config.permissions ?? PermissionsConfigSchema.parse({})).approvalTimeoutMs;
}

export function destructivePolicy(config: HarnessConfig) {
  return (config.permissions ?? PermissionsConfigSchema.parse({})).destructive;
}

export function checkpointSettings(config: HarnessConfig) {
  return config.checkpoints ?? CheckpointsConfigSchema.unwrap().parse({});
}

export interface SystemPrompt {
  system: string;
  systemParts: readonly PromptTextPart[];
  stamp: PromptStamp;
}

/**
 * The system prompt with its version, hash and budget. Base, AGENTS.md, skills, MCP
 * instructions and tool schemas share one limit, so they never fill the window before
 * the first request: optional sections are trimmed first.
 */
export async function systemPrompt(
  cwd: string,
  config: HarnessConfig,
  sections: readonly PromptSection[],
  tools: ToolRegistry,
  role?: "talker" | "worker",
  projectRoot?: string | null,
  options?: {
    headless?: boolean;
    benchmark?: boolean;
    responseFormat?: "summary" | "structured" | "plain";
    /** False reuses the last git snapshot: the caller knows the dynamic block will not be read. */
    git?: boolean;
    /** False skips awaiting the repo map during initial boot; beforeRun refreshes it before any turn. */
    repoMap?: boolean;
  },
): Promise<SystemPrompt> {
  const headless = options?.headless ?? process.env.FLECTEN_CLI_HEADLESS === "1";
  const benchmark = options?.benchmark ?? process.env.FLECTEN_BENCHMARK === "1";
  const profile = compileModelProfile(config.model, config.provider);
  const noMemory = process.env.FLECTEN_NO_MEMORY === "1";
  const effectiveTools = (noMemory ? tools.without(new Set(["memory"])) : tools).forModel(
    toolsWaitUpTo(config.model, config.provider, contextWindow(config)),
  );
  const moreTools = toolSearchSection(
    effectiveTools,
    isFrontierModel(config.model, config.provider),
  );
  const specs = headless
    ? effectiveTools.specs().filter((spec) => spec.name !== "ask")
    : effectiveTools.specs();
  const window = contextWindow(config);
  // The names of waiting tools come on top, so a large MCP server cannot crowd out the skills.
  const waiting = specs.find((spec) => spec.name === TOOL_SEARCH)?.description ?? "";
  const maxPromptTokens = Math.min(
    (config.context.promptBudget ?? configuredBudget()) + estimateTokens(waiting, PROFILE_4).tokens,
    window ? Math.floor(window / 2) : Number.POSITIVE_INFINITY,
  );
  const includeRepoMap =
    options?.repoMap ?? (role !== "talker" && process.env.FLECTEN_NO_REPO_MAP !== "1");
  const built = await buildPrompt(cwd, {
    sections: moreTools ? [...sections, moreTools] : sections,
    tools: specs,
    maxPromptTokens,
    archetype: profile.archetype,
    ...(benchmark ? { benchmark: true } : {}),
    ...(projectRoot === undefined ? {} : { projectRoot }),
    ...(options?.git === false ? { reuseGit: true } : {}),
    ...(role ? { role } : {}),
    ...(includeRepoMap ? { repoMap: true } : {}),
    ...(headless && !role
      ? { headless: true, responseFormat: options?.responseFormat ?? "plain" }
      : {}),
  });
  return {
    system: built.system,
    systemParts: built.systemParts,
    stamp: promptStamp(built, maxPromptTokens),
  };
}
