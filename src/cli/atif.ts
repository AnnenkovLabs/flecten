import packageJson from "../../package.json";
import type { Event, RunResult } from "../core/types";

export interface CollectedCliEvent {
  readonly event: Event;
  readonly ts: string;
}

export interface AtifStep {
  step_id: number;
  timestamp: string;
  source: "system" | "user" | "agent";
  model_name?: string | undefined;
  message: string;
  reasoning_content?: string | undefined;
  tool_calls?:
    | Array<{ tool_call_id: string; function_name: string; arguments: unknown }>
    | undefined;
  observation?: { results: Array<{ source_call_id: string; content: string }> } | undefined;
  metrics?:
    | {
        prompt_tokens?: number | undefined;
        completion_tokens?: number | undefined;
        cached_tokens?: number | undefined;
        cost_usd?: number | undefined;
      }
    | undefined;
}

export interface AtifTrajectory {
  readonly schema_version: "ATIF-v1.2";
  readonly session_id: string;
  readonly agent: {
    readonly name: "flecten";
    readonly version: string;
    readonly model_name: string;
  };
  readonly steps: readonly AtifStep[];
  readonly final_metrics: {
    readonly total_prompt_tokens: number;
    readonly total_completion_tokens: number;
    readonly total_cached_tokens: number;
    readonly total_cost_usd?: number | undefined;
    readonly total_steps: number;
  };
  readonly extra: {
    readonly stop_reason: RunResult["stopReason"];
    readonly pass: boolean;
    readonly turns: number;
  };
}

export function buildAtifTrajectory(input: {
  sessionId: string;
  provider: string;
  model: string;
  prompt: string;
  events: readonly CollectedCliEvent[];
  result: RunResult;
  agentVersion?: string;
}): AtifTrajectory {
  const fullModel = input.provider ? `${input.provider}/${input.model}` : input.model;
  const steps: AtifStep[] = [];
  const callStepById = new Map<string, AtifStep>();
  let currentModel = fullModel;
  let userAdded = false;
  let latestAgentStep: AtifStep | undefined;
  let lastBudgetCost = 0;

  for (const { event, ts } of input.events) {
    if (event.type === "worker.event") continue;
    if (event.type === "session.started") {
      currentModel = event.provider ? `${event.provider}/${event.model}` : event.model;
      if (!userAdded) {
        userAdded = true;
        steps.push({
          step_id: 1,
          timestamp: ts,
          source: "user",
          message: event.prompt || input.prompt,
        });
      }
    } else if (event.type === "message.finished") {
      const toolCalls = event.toolCalls.map((c) => ({
        tool_call_id: c.id,
        function_name: c.name,
        arguments: c.args,
      }));
      const step: AtifStep = {
        step_id: steps.length + 1,
        timestamp: ts,
        source: "agent",
        model_name: currentModel,
        message: event.text || event.summary || "",
      };
      if (event.reasoning) step.reasoning_content = event.reasoning;
      if (toolCalls.length > 0) step.tool_calls = toolCalls;
      steps.push(step);
      latestAgentStep = step;
      for (const call of event.toolCalls) callStepById.set(call.id, step);
    } else if (event.type === "tool.finished") {
      const target = callStepById.get(event.call.id) ?? latestAgentStep;
      if (!target) continue;
      const content = event.result.ok
        ? event.result.output
        : [event.result.error, event.result.output].filter(Boolean).join("\n");
      target.observation ??= { results: [] };
      target.observation.results.push({ source_call_id: event.call.id, content });
    } else if (event.type === "usage" && latestAgentStep) {
      const prev = latestAgentStep.metrics;
      latestAgentStep.metrics = {
        ...(prev ?? {}),
        prompt_tokens: (prev?.prompt_tokens ?? 0) + event.usage.input,
        completion_tokens: (prev?.completion_tokens ?? 0) + event.usage.output,
        cached_tokens: (prev?.cached_tokens ?? 0) + (event.usage.cached ?? 0),
      };
    } else if (
      event.type === "budget" &&
      latestAgentStep &&
      event.budget.spent.costUsd !== undefined
    ) {
      const delta = Math.max(0, event.budget.spent.costUsd - lastBudgetCost);
      lastBudgetCost = event.budget.spent.costUsd;
      latestAgentStep.metrics = {
        ...(latestAgentStep.metrics ?? {}),
        cost_usd: (latestAgentStep.metrics?.cost_usd ?? 0) + delta,
      };
    }
  }

  if (!userAdded) {
    steps.unshift({
      step_id: 1,
      timestamp: new Date().toISOString(),
      source: "user",
      message: input.prompt,
    });
    for (let i = 1; i < steps.length; i += 1) {
      const step = steps[i];
      if (step) step.step_id = i + 1;
    }
  }
  if (!latestAgentStep && input.result.summary) {
    steps.push({
      step_id: steps.length + 1,
      timestamp: new Date().toISOString(),
      source: "agent",
      model_name: currentModel,
      message: input.result.summary,
    });
  }

  const totalCostUsd =
    input.result.budget?.spent.costUsd ?? input.result.budget?.accounting?.knownCostUsd;
  return {
    schema_version: "ATIF-v1.2",
    session_id: input.sessionId,
    agent: {
      name: "flecten",
      version: input.agentVersion ?? packageJson.version,
      model_name: fullModel,
    },
    steps,
    final_metrics: {
      total_prompt_tokens: input.result.usage.input,
      total_completion_tokens: input.result.usage.output,
      total_cached_tokens: input.result.usage.cached ?? 0,
      ...(totalCostUsd !== undefined ? { total_cost_usd: totalCostUsd } : {}),
      total_steps: steps.length,
    },
    extra: {
      stop_reason: input.result.stopReason,
      pass: input.result.pass,
      turns: input.result.turns,
    },
  };
}
