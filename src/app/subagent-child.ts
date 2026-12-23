import { z } from "zod";
import chatPrompt from "../../prompts/subagents/chat.md" with { type: "text" };
import { acceptsImages } from "../../shared/vision";
import type { HarnessConfig } from "../config/schema";
import type { MemoryPort } from "../core/memory/types";
import { buildPrompt } from "../core/prompt";
import { createSession, type SessionOptions } from "../core/session/session";
import type { SubagentChildRequest, SubagentChildResult } from "../core/subagents/types";
import type { RunResult, ToolCall } from "../core/types";
import { emptyUsage } from "../core/types/message";
import { createProvider } from "../providers/registry";
import type { ModelProvider } from "../providers/types";
import { PermissionEngine } from "../security/permissions";
import type { SandboxPolicy } from "../security/sandbox";
import { loadSessionMedia, saveSessionMedia } from "../store/attachments";
import type { CheckpointStore, ShellCheckpointService } from "../store/checkpoints";
import { sessionPaths } from "../store/paths";
import { githubForSubagent } from "../tools/github/run";
import { memoryReadTool } from "../tools/memory/run";
import { readTool } from "../tools/read/tool";
import { ToolRegistry } from "../tools/registry";
import { agentChatTool } from "../tools/task/chat";
import type { OsSandboxContext } from "../tools/types";
import { readOnlyMemory } from "./memory";
import { configSecrets } from "./provider-secrets";
import { maxOutputTokens, modelContext } from "./provider-state";
import { inputModalities } from "./service-policy";
import { terminalSettings, usagePrice } from "./session-config";
import { sessionModelOptions } from "./session-model-options";
import { validateModelChoice } from "./session-models";
import { subagentModelConfig } from "./subagent-models";
import { formatSubagentReport } from "./subagent-report";
import {
  inheritedFolder,
  isolateSubagent,
  noteSandbox,
  type SubagentIsolation,
  wantsIsolation,
} from "./subagent-sandbox";
import { translationOptions } from "./translation";
import { visionOptions } from "./vision";

export interface ChildRuntime {
  dictionary?: SessionOptions["dictionary"];
  modules?: SessionOptions["modules"];
  memory?: MemoryPort;
  cwd: string;
  projectRoot?: string | null;
  config(): HarnessConfig;
  provider(): ModelProvider;
  tools(): ToolRegistry;
  trusted(): boolean;
  checkpoints: CheckpointStore;
  shellCheckpoints(): ShellCheckpointService | undefined;
  sandbox(): SandboxPolicy | undefined;
  osSandbox(): OsSandboxContext | undefined;
}

/**
 * Runs one subagent as a child session with its own tools, permissions and budget. A child
 * asks through the parent's gate when one exists; without it, requests fail closed.
 */
export function subagentChildRunner(runtime: ChildRuntime) {
  const language = translationOptions();
  const run = async (
    request: SubagentChildRequest,
    isolation: SubagentIsolation | undefined,
  ): Promise<SubagentChildResult> => {
    const config = runtime.config();
    const childConfig = subagentModelConfig(config, request.spec, request.parentModel);
    const providerId = childConfig.provider;
    const model = childConfig.model;
    let childProvider: ModelProvider;
    try {
      if (childConfig !== config) validateModelChoice(childConfig, childConfig);
      childProvider =
        providerId === config.provider &&
        model === config.model &&
        childConfig.variant === config.variant
          ? runtime.provider()
          : createProvider(childConfig, providerId).provider;
    } catch (error) {
      return {
        text: "",
        usage: emptyUsage(),
        error: error instanceof Error ? error.message : String(error),
      };
    }
    const tools = runtime.tools();
    const allowed = new Set(request.allowedTools.map((name) => tools.canonicalName(name)));
    const childTools = new ToolRegistry(
      [
        ...(request.chat ? [agentChatTool(request.chat)] : []),
        ...tools
          .list()
          .filter(
            (tool) =>
              allowed.has(tool.name) &&
              !tool.app &&
              tool.name !== "atlas" &&
              tool.name !== "chats" &&
              tool.name !== "task" &&
              tool.name !== "agent_chat",
          )
          .filter((tool) => tool.name !== "memory" || runtime.memory !== undefined)
          .map((tool) => {
            if (tool.name === "memory") return memoryReadTool;
            return tool.name === "read"
              ? readTool(!acceptsImages(inputModalities(childConfig)))
              : githubForSubagent(tool);
          }),
      ],
      {
        limits: config.tools,
        authorize: (tool) =>
          request.parentAuthorize?.(tool.name === "agent_chat" ? "task" : tool.name),
      },
    );
    // Its own sandbox first, else the folder of its parent, else the project.
    const folder = isolation ?? inheritedFolder(request, runtime.cwd);
    const cwd = folder?.cwd ?? runtime.cwd;
    const built = await buildPrompt(cwd, {
      ...(runtime.projectRoot === undefined ? {} : { projectRoot: runtime.projectRoot }),
      tools: childTools.specs(),
      readOnlyMemory: true,
      ...(config.context.promptBudget === undefined
        ? {}
        : { maxPromptTokens: config.context.promptBudget }),
      responseFormat: "structured",
      sections: [
        { id: "role", text: request.systemPrompt, required: true },
        ...(request.chat
          ? [
              {
                id: "team-chat",
                required: true,
                text: [
                  chatPrompt.trim(),
                  "",
                  `Name: ${request.chat.self.name}`,
                  `ID: ${request.chat.self.id}`,
                  `Peer messaging: ${request.chat.inbox.peers}`,
                ].join("\n"),
              },
            ]
          : []),
        {
          id: "result-schema",
          text: `# Required result schema\n\n\`\`\`json\n${JSON.stringify(z.toJSONSchema(request.spec.resultSchema), null, 2)}\n\`\`\``,
          required: true,
        },
        ...(request.parentContext
          ? [{ id: "parent-context", text: `# Parent context\n\n${request.parentContext}` }]
          : []),
        ...(isolation ? [{ id: "sandbox", text: isolation.section, required: true }] : []),
      ],
    });
    const sandbox = folder ? folder.sandbox : runtime.sandbox();
    const osSandbox = folder ? folder.osSandbox : runtime.osSandbox();
    const shellCheckpoints = folder ? folder.shellCheckpoints : runtime.shellCheckpoints();
    const child = createSession({
      role: "worker",
      ...(request.chat ? { childInbox: request.chat.inbox } : {}),
      clock: () => request.clock,
      ...(request.taskBudget
        ? {
            taskBudget: request.taskBudget,
            externalBudgetExhausted: () => request.taskBudget?.stopReason(),
          }
        : {}),
      ...(runtime.modules ? { modules: runtime.modules } : {}),
      ...(runtime.memory && allowed.has("memory")
        ? { memory: readOnlyMemory(runtime.memory) }
        : {}),
      ...(runtime.dictionary ? { dictionary: runtime.dictionary } : {}),
      ...(config.webSearch ? { webSearch: config.webSearch } : {}),
      cwd,
      ...(folder?.env ? { env: folder.env } : {}),
      secrets: () => configSecrets(runtime.config()),
      provider: childProvider,
      modalities: inputModalities(childConfig),
      vision: visionOptions(childConfig),
      saveMedia: (id, parts) => saveSessionMedia(runtime.cwd, id, parts),
      loadMedia: (id, refs) => loadSessionMedia(runtime.cwd, id, refs),
      language: language(
        config.translation?.enabled
          ? {
              ...config,
              translation: { ...config.translation, language: "en" },
            }
          : config,
      ),
      providerId,
      model,
      tools: childTools,
      system: built.system,
      systemParts: built.systemParts,
      responseFormat: "structured",
      budgets: {
        maxTokens: request.budget.maxTokens,
        ...(request.budget.maxCost === undefined ? {} : { maxCostUsd: request.budget.maxCost }),
      },
      price: usagePrice(childConfig),
      priceFor: sessionModelOptions(childConfig, childProvider).priceFor,
      limits: config.tools,
      maxOutputTokens: Math.max(
        1,
        Math.min(maxOutputTokens(childConfig), request.budget.maxTokens ?? Infinity),
      ),
      ...(childConfig.reasoning ? { reasoning: childConfig.reasoning } : {}),
      ...(childConfig.variant ? { variant: childConfig.variant } : {}),
      context: modelContext(childConfig),
      loop: {
        maxTurns: request.budget.maxTurns ?? 0,
        continuations: config.loop.continuations,
        parallelTools: config.loop.parallelTools,
      },
      ...(runtime.trusted() ? { hooks: config.hooks } : {}),
      permissions: new PermissionEngine(
        { rules: [...request.permissions] },
        request.parentPermissions,
      ),
      approvalTimeoutMs: 0,
      ...(request.parentApprovals ? { inheritedApprovals: request.parentApprovals } : {}),
      ...(request.approvalSessionId ? { approvalSessionId: request.approvalSessionId } : {}),
      ...(request.parentReads ? { reads: request.parentReads } : {}),
      permissionActor: request.spec.id,
      ...(request.permissionIntent ? { permissionIntent: request.permissionIntent } : {}),
      terminal: terminalSettings(config),
      checkpoints: folder?.checkpoints ?? runtime.checkpoints,
      ...(shellCheckpoints ? { shellCheckpoints } : {}),
      ...(sandbox ? { sandbox } : {}),
      ...(osSandbox ? { osSandbox } : {}),
      security: () =>
        folder
          ? { sandbox, osSandbox }
          : { sandbox: runtime.sandbox(), osSandbox: runtime.osSandbox() },
      logDir: (sessionId) => sessionPaths(runtime.cwd, sessionId).logs,
    });
    let text = "";
    let usage = emptyUsage();
    const toolCalls: ToolCall[] = [];
    const unsubscribe = child.subscribe((event) => {
      if (
        event.type !== "worker.event" &&
        event.type !== "subagent.event" &&
        event.type !== "subagent.started" &&
        event.type !== "subagent.finished"
      )
        request.onEvent?.(event);
      if (event.type !== "message.finished") return;
      if (event.text.trim().length > 0) text = event.text;
      toolCalls.push(...event.toolCalls);
    });
    const stop = (): void => {
      void child.send({ type: "stop" });
    };
    if (request.signal.aborted) {
      unsubscribe();
      await child.dispose();
      return { text: "", usage, error: "Subagent was cancelled." };
    }
    request.signal.addEventListener("abort", stop, { once: true });
    try {
      const prompt = request.messages
        .map((message) => (message.role === "user" ? message.content : ""))
        .filter((content) => content.length > 0)
        .join("\n\n");
      const result = (await child.send({
        type: "run",
        prompt,
        ...(request.difficulty ? { difficulty: request.difficulty } : {}),
      })) as RunResult;
      usage = {
        ...result.usage,
        ...(result.budget?.spent.costUsd === undefined
          ? {}
          : { cost: result.budget.spent.costUsd }),
      };
      if (text.length === 0) {
        const assistant = [...child.getHistory()]
          .reverse()
          .find((message) => message.role === "assistant" && message.content.trim().length > 0);
        if (assistant?.role === "assistant") text = assistant.content;
      }
      const error =
        result.stopReason === "error"
          ? result.summary || "Subagent run failed."
          : result.stopReason === "stopped"
            ? "Subagent was cancelled."
            : result.stopReason === "budget" || result.stopReason === "max_turns"
              ? `Subagent stopped before completion: ${result.stopReason}.`
              : undefined;
      return await formatSubagentReport({
        request,
        provider: childProvider,
        providerId,
        model,
        history: child.getHistory(),
        maxTokens: maxOutputTokens(childConfig),
        price: usagePrice(childConfig),
        priceFor: sessionModelOptions(childConfig, childProvider).priceFor,
        result: {
          text: text || result.summary,
          usage,
          turns: result.turns,
          toolCalls,
          ...(error ? { error } : {}),
        },
      });
    } finally {
      request.signal.removeEventListener("abort", stop);
      unsubscribe();
      await child.dispose().catch(() => undefined);
    }
  };
  return async (request: SubagentChildRequest): Promise<SubagentChildResult> => {
    let isolation: SubagentIsolation | undefined;
    const config = runtime.config();
    if (wantsIsolation(request.spec, config)) {
      try {
        isolation = await isolateSubagent(
          {
            cwd: inheritedFolder(request, runtime.cwd)?.cwd ?? runtime.cwd,
            config,
            trusted: runtime.trusted(),
          },
          request.spec,
        );
      } catch (error) {
        return {
          text: "",
          usage: emptyUsage(),
          error: error instanceof Error ? error.message : String(error),
        };
      }
    }
    const result = await run(request, isolation);
    // The child is disposed by now: nothing of it runs in the worktree any more.
    return isolation ? noteSandbox(result, await isolation.finish()) : result;
  };
}
