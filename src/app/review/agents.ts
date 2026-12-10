import type { ZodType } from "zod";
import type { ReviewModel } from "../../../shared/review";
import type { ReviewRun } from "../../../shared/review-run";
import type {
  SubagentChildRequest,
  SubagentChildResult,
  SubagentUsage,
} from "../../core/subagents/types";
import { emptyUsage } from "../../core/types/message";
import type { ReviewScope } from "./scope";
import type { ReviewSessionLogSource } from "./sessions";

/** The part of the harness configuration a review reads. */
export interface ReviewConfig {
  provider: string;
  model: string;
  sessions?: { maxConcurrent?: number | undefined } | undefined;
}

export interface ReviewRunnerDeps {
  cwd: string;
  config(): ReviewConfig;
  runChild(request: SubagentChildRequest): Promise<SubagentChildResult>;
  sessions: ReviewSessionLogSource;
}

/** What the stages of one run share. */
export interface RunContext {
  deps: ReviewRunnerDeps;
  run: ReviewRun;
  scope: ReviewScope;
  signal: AbortSignal;
  /** Persists the run as it stands. Never rejects. */
  save(): Promise<void>;
}

export type ReviewRole = "reviewer" | "verifier" | "judge" | "suggest";

export interface AgentRequest<T> {
  role: ReviewRole;
  /** The job id inside the run: `r1`, `v2`, `j1`. */
  id: string;
  model: ReviewModel;
  system: string;
  prompt: string;
  schema: ZodType<T>;
  signal: AbortSignal;
}

export type AgentResult<T> =
  | { ok: true; data: T; usage: SubagentUsage }
  | { ok: false; error: string; usage: SubagentUsage };

/*
 * Turns bound how long an agent may explore, tokens bound what it may spend. A child session
 * stops at three times `maxTokens` with input counted on every turn, so the numbers leave room
 * for a reviewer that carries a large diff through dozens of turns.
 */
export const REVIEW_BUDGETS: Record<ReviewRole, { maxTurns: number; maxTokens: number }> = {
  reviewer: { maxTurns: 48, maxTokens: 2_000_000 },
  verifier: { maxTurns: 30, maxTokens: 1_000_000 },
  judge: { maxTurns: 4, maxTokens: 200_000 },
  suggest: { maxTurns: 18, maxTokens: 500_000 },
};

const MAX_PARALLEL = 8;
const READ_TOOLS = ["read", "grep", "glob", "lsp"];
const READ_ONLY: SubagentChildRequest["permissions"] = [
  { action: "read", policy: "allow" },
  { action: "shell", policy: "deny" },
  { action: "write", policy: "deny" },
];

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** Models wrap JSON in prose or a fence often enough to look for the object inside. */
export function parseJson(text: string): unknown {
  const trimmed = text.trim();
  try {
    return JSON.parse(trimmed);
  } catch {
    // Not bare JSON: fall through to the outermost object.
  }
  const start = trimmed.indexOf("{");
  const end = trimmed.lastIndexOf("}");
  if (start < 0 || end <= start) return undefined;
  try {
    return JSON.parse(trimmed.slice(start, end + 1));
  } catch {
    return undefined;
  }
}

/** Runs one read-only review agent on its own model and returns its validated report. */
export async function runAgent<T>(
  deps: ReviewRunnerDeps,
  request: AgentRequest<T>,
): Promise<AgentResult<T>> {
  const budget = REVIEW_BUDGETS[request.role];
  let child: SubagentChildResult;
  try {
    child = await deps.runChild({
      spec: {
        id: `review-${request.id}`,
        name: `Review ${request.role}`,
        description: `Code review ${request.role} ${request.id}`,
        systemPrompt: request.system,
        allowedTools: READ_TOOLS,
        provider: request.model.provider,
        model: request.model.model,
        permissions: READ_ONLY,
        budget,
        resultSchema: request.schema,
      },
      systemPrompt: request.system,
      messages: [{ role: "user", content: request.prompt }],
      allowedTools: READ_TOOLS,
      permissions: READ_ONLY,
      budget,
      signal: request.signal,
    });
  } catch (error) {
    return { ok: false, error: messageOf(error), usage: emptyUsage() };
  }
  if (child.error !== undefined) return { ok: false, error: child.error, usage: child.usage };
  const parsed = request.schema.safeParse(parseJson(child.text));
  if (!parsed.success) {
    return { ok: false, error: "The agent did not return a valid report.", usage: child.usage };
  }
  return { ok: true, data: parsed.data, usage: child.usage };
}

/** How many review agents run at once: the session limit of the app, capped. */
export function concurrency(deps: ReviewRunnerDeps): number {
  const limit = deps.config().sessions?.maxConcurrent ?? 4;
  return Math.max(1, Math.min(MAX_PARALLEL, Math.floor(limit)));
}

/** Runs `worker` over `items` with at most `limit` in flight. */
export async function runPool<T>(
  items: readonly T[],
  limit: number,
  worker: (item: T, index: number) => Promise<void>,
): Promise<void> {
  let next = 0;
  const lane = async (): Promise<void> => {
    while (next < items.length) {
      const index = next;
      next += 1;
      await worker(items[index] as T, index);
    }
  };
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, lane));
}

export function addUsage(run: ReviewRun, usage: SubagentUsage): void {
  run.usage.input += usage.input;
  run.usage.output += usage.output;
  if (usage.cost !== undefined) run.usage.cost = (run.usage.cost ?? 0) + usage.cost;
}
