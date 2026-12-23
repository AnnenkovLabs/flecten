import type { ModelChoice } from "../../shared/model-choice";
import type { HarnessConfig } from "../config/schema";
import type { PromptSection } from "../core/prompt";
import type { SessionOptions } from "../core/session/options";
import type { Event } from "../core/types";
import { reasoningLevels, reasoningMode } from "../providers/thinking";
import { contextTool } from "../tools/context/run";
import { ToolRegistry } from "../tools/registry";
import type { ToolContext } from "../tools/types";
import { ReadTracker } from "../tools/util/read-tracker";
import { moduleInspection } from "./module-inspection";
import type { PromptStability } from "./prompt-stability";
import { modelContext, modelOf } from "./provider-state";
import { chatSandboxScope } from "./sandbox-session";
import { systemPrompt } from "./session-config";
import { sessionModelOptions, sessionModelTools } from "./session-model-options";
import { withModelChoice } from "./session-models";
import { subagentModelFactory } from "./subagent-models";
import { askTalkerTool, criterionTool, type WorkerRequest, workerTool } from "./worker-tool";

const TALKER_TOOLS = new Set([
  "ask",
  "atlas",
  "github",
  "chats",
  "read",
  "grep",
  "glob",
  "lsp",
  "web_search",
  "web_fetch",
  "generate_image",
  "memory",
  "skill",
  "module",
]);

export interface ConversationOptions {
  events: readonly Event[];
  twin?: import("./session-twin").TwinRuntime;
  /** Minimum delay between automatic Worker progress wake-ups to Talker (defaults to 2.5 min). */
  progressIntervalMs?: number;
  terminalSilenceMs?: number;
  configure(
    options: SessionOptions,
    execute: (request: WorkerRequest, context: ToolContext) => Promise<unknown>,
  ): Promise<{ talker: SessionOptions; worker: SessionOptions }>;
}

const roleReads = new WeakMap<SessionOptions, { talker: ReadTracker; worker: ReadTracker }>();

/** Keep presentation with the Talker. Both roles see the skills and can load them. */
export async function conversationOptions(
  options: SessionOptions,
  config: HarnessConfig,
  sections: readonly PromptSection[],
  execute: (request: WorkerRequest, context: ToolContext) => Promise<unknown>,
  projectRoot?: string | null,
  choice?: ModelChoice,
  promptStability?: PromptStability,
  includeRepoMap?: boolean,
) {
  // A chat bound to a sandbox reads, writes and runs commands in its worktree.
  const scope = await chatSandboxScope(options, config);
  const cwd = scope?.cwd ?? options.cwd;
  const existingReads = roleReads.get(options);
  const talkerReads = existingReads?.talker ?? options.reads ?? new ReadTracker();
  const workerReads = existingReads?.worker ?? new ReadTracker();
  if (!existingReads) roleReads.set(options, { talker: talkerReads, worker: workerReads });
  const workerChoice = choice ?? config.conversation?.worker;
  const workerConfig = workerChoice ? withModelChoice(config, workerChoice) : config;
  const talkerConfig = config.conversation?.talker
    ? withModelChoice(workerConfig, config.conversation.talker)
    : workerConfig;
  const modelOptions = (current: HarnessConfig, configured: boolean) =>
    configured
      ? sessionModelOptions(
          current,
          current.provider === options.providerId &&
            current.model === options.model &&
            current.variant === options.variant
            ? options.provider
            : undefined,
        )
      : {};
  const source = sessionModelTools(workerConfig, options.tools);
  const talkerSource = sessionModelTools(talkerConfig, options.tools);
  const control = workerTool(execute);
  const criteria = criterionTool(execute);
  const question = askTalkerTool(execute);
  const talkerTools = new ToolRegistry(
    [
      ...talkerSource
        .list()
        .filter(
          (tool) =>
            (TALKER_TOOLS.has(tool.name) || tool.roles?.includes("talker")) &&
            (options.memory || tool.name !== "memory"),
        )
        // Its notes name the model that does the work, so the Talker takes the Worker's.
        .map((tool) => (tool.name === "chats" ? (source.get("chats") ?? tool) : tool))
        .map((tool) => (tool.name === "module" ? moduleInspection(tool) : tool)),
      control,
    ],
    {
      limits: options.limits,
      deferred: talkerSource.deferred,
      waitsUpTo: talkerSource.waitsUpTo,
      authorize: (tool, context) =>
        tool.name === control.name ? undefined : source.authorize(tool.name, context),
    },
  );
  const workerTools = new ToolRegistry(
    [
      ...source.list().filter(
        (tool) =>
          tool.name !== "done" &&
          tool.name !== "context" &&
          tool.name !== "chats" &&
          // Tools of the conversation itself stay with the Talker.
          (tool.roles?.includes("worker") ?? true) &&
          (options.memory || tool.name !== "memory"),
      ),
      ...(options.pages ? [contextTool] : []),
      criteria,
      question,
    ],
    {
      limits: options.limits,
      deferred: source.deferred,
      waitsUpTo: source.waitsUpTo,
      authorize: (tool, context) =>
        tool.name === contextTool.name || tool.name === criteria.name || tool.name === question.name
          ? undefined
          : source.authorize(tool.name, context),
    },
  );
  const [rawTalker, rawWorker] = await Promise.all([
    // Both role prompts reuse the git snapshot the pre-run refresh has just taken.
    systemPrompt(cwd, talkerConfig, sections, talkerTools, "talker", projectRoot, {
      git: false,
    }),
    systemPrompt(cwd, workerConfig, sections, workerTools, "worker", projectRoot, {
      git: false,
      ...(includeRepoMap === undefined ? {} : { repoMap: includeRepoMap }),
    }),
  ]);
  const talker = promptStability
    ? promptStability.stabilizeRole(options.sessionId, "talker", rawTalker, talkerTools, false, cwd)
    : rawTalker;
  const worker = promptStability
    ? promptStability.stabilizeRole(options.sessionId, "worker", rawWorker, workerTools, false, cwd)
    : rawWorker;
  const { reasoning: _talkerDefaultReasoning, ...talkerBase } = options;
  const workerModel = modelOf(workerConfig);
  const talkerReasoning = config.conversation?.talker?.reasoning;
  return {
    talker: {
      ...talkerBase,
      ...scope,
      reads: talkerReads,
      ...modelOptions(talkerConfig, Boolean(config.conversation?.talker || workerChoice)),
      ...(options.subagentRunnerFactory
        ? {
            subagentRunnerFactory: subagentModelFactory(
              options.subagentRunnerFactory,
              talkerConfig,
            ),
          }
        : {}),
      reasoning: talkerReasoning ?? "none",
      variant: config.conversation?.talker?.variant ?? talkerConfig.variant,
      context: modelContext(talkerConfig),
      role: "talker" as const,
      responseFormat: "conversation" as const,
      language: undefined,
      tools: talkerTools,
      ...talker,
      promptStamp: talker.stamp,
    },
    worker: {
      ...options,
      ...scope,
      reads: workerReads,
      reasoningLevels: reasoningMode(workerModel) === "effort" ? reasoningLevels(workerModel) : [],
      ...modelOptions(workerConfig, Boolean(workerChoice)),
      ...(options.subagentRunnerFactory
        ? {
            subagentRunnerFactory: subagentModelFactory(
              options.subagentRunnerFactory,
              workerConfig,
            ),
          }
        : {}),
      context: modelContext(workerConfig),
      role: "worker" as const,
      language: undefined,
      tools: workerTools,
      ...worker,
      promptStamp: worker.stamp,
    },
  };
}
