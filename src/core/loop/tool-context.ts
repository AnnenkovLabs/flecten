import type { ProtectedOutputBuffer } from "../../security/provider-secrets/output-buffer";
import { ToolRegistry } from "../../tools/registry";
import type { Tool, ToolContext } from "../../tools/types";
import { markdownData } from "../../util/markdown";
import type { HookOutcome } from "../hooks/types";
import type { ToolCall, ToolResult } from "../types";
import { PathMutexPool } from "./path-locks";
import type { LoopEvent } from "./types";

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

export function cancelled(result: ToolResult): ToolResult {
  const data = {
    ...(isObject(result.data) ? result.data : {}),
    errorKind: "aborted",
    cancelled: true,
  };
  return {
    ...result,
    ok: false,
    error:
      "User canceled this tool call; the process was stopped. Do not retry it without a new reason.",
    data,
  };
}

export function withHookContext(result: ToolResult, outcome: HookOutcome): ToolResult {
  if (outcome.context.length === 0) return result;
  const ctx = outcome.context
    .map((text: string) => markdownData("Hook context", [["Source", "configured hook"]], text))
    .join("\n\n");
  return { ...result, output: result.output ? `${result.output}\n\n${ctx}` : ctx };
}

export function emitHooks(
  outcome: HookOutcome | undefined,
  emit: (event: LoopEvent) => void,
): void {
  for (const hook of outcome?.runs ?? []) emit({ type: "hook.finished", hook });
}

export function failBatch(
  calls: readonly ToolCall[],
  makeResult: () => ToolResult,
  emit: (e: LoopEvent) => void,
  results: ToolResult[],
): void {
  for (const call of calls) {
    const result = makeResult();
    emit({ type: "tool.started", call });
    emit({ type: "tool.finished", call, result });
    results.push(result);
  }
}

export interface NestedToolRunnerDeps {
  tools: ToolRegistry;
  limits: ToolContext["limits"];
  executeNested: (
    calls: ToolCall[],
    nestedTools: ToolRegistry,
    isolatedContext: Omit<ToolContext, "signal">,
    signal: AbortSignal,
    sharedPathLocks: PathMutexPool,
    emit: (event: LoopEvent) => void,
    results: ToolResult[],
  ) => Promise<void>;
}

/** Builds the per-call ToolContext with safe nested tool resolution and invocation. */
export function buildCallToolContext(
  call: ToolCall,
  current: ToolContext,
  output: ProtectedOutputBuffer | undefined,
  emit: (event: LoopEvent) => void,
  deps: NestedToolRunnerDeps,
): ToolContext {
  const nestedPathLocks = new PathMutexPool();
  return {
    ...current,
    resolveTool: (name: string) => {
      const canonical = deps.tools.canonicalName(name);
      const found = deps.tools.get(canonical);
      if (!found) return undefined;
      if (
        found.source === "mcp" &&
        deps.tools.deferredMcp &&
        !deps.tools.activeMcpTools().includes(found.name)
      ) {
        return undefined;
      }
      return found;
    },
    listTools: () => deps.tools.specs().map((spec) => spec.name),
    invokeTool: async (
      tool: Tool,
      args: unknown,
      nestedContext: ToolContext = current,
    ): Promise<ToolResult> => {
      const nested: ToolResult[] = [];
      const { contextPages: _pages, ...isolatedContext } = nestedContext;
      const nestedTools = new ToolRegistry([tool], {
        limits: deps.limits,
        authorize: (inner, ctx) =>
          deps.tools.get(inner.name) ? deps.tools.authorize(inner.name, ctx) : undefined,
      });
      await deps.executeNested(
        [{ id: `${call.id}-${crypto.randomUUID()}`, name: tool.name, args }],
        nestedTools,
        isolatedContext,
        nestedContext.signal,
        nestedPathLocks,
        (event) => {
          if (event.type === "hook.finished") emit(event);
          if (event.type === "tool.output") emit({ ...event, callId: call.id });
        },
        nested,
      );
      return nested[0] ?? { ok: false, output: "", error: "Nested tool did not run" };
    },
    reportOutput: (text: string) => {
      if (output) output.push(text);
      else emit({ type: "tool.output", callId: call.id, text });
    },
    reportImage: (image) => emit({ type: "tool.output", callId: call.id, text: "", image }),
  };
}
