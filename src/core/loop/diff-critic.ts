import diffCriticPrompt from "../../../prompts/diff-critic.md" with { type: "text" };
import type { ModelProvider } from "../../providers/types";

export interface CriticIssue {
  readonly location: string;
  readonly detail: string;
}

export interface DiffCriticVerdict {
  readonly verdict: "PASS" | "FAIL";
  readonly summary: string;
  readonly issues: readonly CriticIssue[];
  readonly skipped?: boolean;
}

export interface StageZeroCheckResult {
  readonly ok: boolean;
  readonly exitCode: number | null;
  readonly output: string;
}

export interface WorkspaceDiffSummary {
  readonly diff: string;
  readonly filesChanged: number;
  readonly linesChanged: number;
}

const MAX_DIFF_CHARS = 16_000;
const MAX_CHECK_OUTPUT_CHARS = 4_000;
const STAGE_ZERO_TIMEOUT_MS = 45_000;
const CRITIC_TIMEOUT_MS = 60_000;
const TRIVIAL_LINE_LIMIT = 10;

async function execCapture(
  cmd: string[],
  cwd: string,
  timeoutMs: number,
  signal: AbortSignal,
): Promise<{ exitCode: number | null; stdout: string; stderr: string }> {
  let proc: ReturnType<typeof Bun.spawn>;
  try {
    proc = Bun.spawn({ cmd, cwd, stdout: "pipe", stderr: "pipe" });
  } catch {
    return { exitCode: null, stdout: "", stderr: "" };
  }
  const kill = () => {
    try {
      proc.kill();
    } catch {}
  };
  const onAbort = () => kill();
  if (signal.aborted) kill();
  else signal.addEventListener("abort", onAbort, { once: true });
  const timer = setTimeout(kill, timeoutMs);
  try {
    const [stdout, stderr, exitCode] = await Promise.all([
      proc.stdout && typeof proc.stdout !== "number"
        ? new Response(proc.stdout).text()
        : Promise.resolve(""),
      proc.stderr && typeof proc.stderr !== "number"
        ? new Response(proc.stderr).text()
        : Promise.resolve(""),
      proc.exited,
    ]);
    return { exitCode, stdout, stderr };
  } finally {
    clearTimeout(timer);
    signal.removeEventListener("abort", onAbort);
  }
}

/** Stage 0 deterministic check (0 LLM tokens) when files changed without a trailing test run. */
export async function runStageZeroCheck(
  cwd: string,
  command: string,
  signal: AbortSignal,
): Promise<StageZeroCheckResult> {
  const cmd = process.platform === "win32" ? ["cmd", "/c", command] : ["bash", "-lc", command];
  const res = await execCapture(cmd, cwd, STAGE_ZERO_TIMEOUT_MS, signal);
  const combined = [res.stdout, res.stderr].filter((part) => part.length > 0).join("\n");
  const output =
    combined.length > MAX_CHECK_OUTPUT_CHARS
      ? combined.slice(-MAX_CHECK_OUTPUT_CHARS)
      : combined;
  return { ok: res.exitCode === 0, exitCode: res.exitCode, output };
}

export async function collectWorkspaceDiff(
  cwd: string,
  signal: AbortSignal,
): Promise<WorkspaceDiffSummary> {
  const res = await execCapture(["git", "diff", "--unified=3"], cwd, 5_000, signal);
  if (res.exitCode !== 0 || res.stdout.trim().length === 0) {
    return { diff: "", filesChanged: 0, linesChanged: 0 };
  }
  const files = new Set<string>();
  let linesChanged = 0;
  for (const line of res.stdout.split("\n")) {
    if (line.startsWith("diff --git ")) {
      files.add(line);
    } else if (
      (line.startsWith("+") && !line.startsWith("+++")) ||
      (line.startsWith("-") && !line.startsWith("---"))
    ) {
      linesChanged += 1;
    }
  }
  const diff =
    res.stdout.length > MAX_DIFF_CHARS
      ? `${res.stdout.slice(0, MAX_DIFF_CHARS)}\n[diff truncated at ${MAX_DIFF_CHARS} chars]`
      : res.stdout;
  return { diff, filesChanged: files.size, linesChanged };
}

export function parseCriticResponse(raw: string): DiffCriticVerdict {
  const start = raw.indexOf("{");
  const end = raw.lastIndexOf("}");
  if (start < 0 || end <= start) {
    return { verdict: "PASS", summary: "Critic returned no structured defects.", issues: [] };
  }
  try {
    const parsed = JSON.parse(raw.slice(start, end + 1)) as {
      verdict?: unknown;
      summary?: unknown;
      issues?: unknown;
    };
    const issues: CriticIssue[] = [];
    if (Array.isArray(parsed.issues)) {
      for (const item of parsed.issues.slice(0, 3)) {
        if (item && typeof item === "object") {
          const rec = item as Record<string, unknown>;
          if (typeof rec.location === "string" && typeof rec.detail === "string") {
            issues.push({ location: rec.location.trim(), detail: rec.detail.trim() });
          }
        }
      }
    }
    const verdict = parsed.verdict === "FAIL" && issues.length > 0 ? "FAIL" : "PASS";
    const summary =
      typeof parsed.summary === "string" && parsed.summary.trim().length > 0
        ? parsed.summary.trim()
        : verdict === "PASS"
          ? "Changes verified."
          : "Critic found actionable defects.";
    return { verdict, summary, issues };
  } catch {
    return { verdict: "PASS", summary: "Critic JSON parse fallback.", issues: [] };
  }
}

/**
 * Stage 1 fresh-context diff critic ("Rethinking Verification in Agent Harnesses"):
 * inspects ONLY the task prompt, git diff, and latest test summary with zero main-agent
 * trajectory contamination. Never touches the main session's KV-cache.
 */
export async function runDiffCritic(options: {
  provider: ModelProvider;
  taskPrompt: string;
  diff: WorkspaceDiffSummary;
  lastCheckPassed: boolean;
  lastCheckSummary?: string | undefined;
  signal: AbortSignal;
}): Promise<DiffCriticVerdict> {
  if (options.diff.diff.length === 0) {
    return { verdict: "PASS", summary: "No git diff to review.", issues: [], skipped: true };
  }
  if (
    options.lastCheckPassed &&
    options.diff.filesChanged <= 1 &&
    options.diff.linesChanged < TRIVIAL_LINE_LIMIT
  ) {
    return {
      verdict: "PASS",
      summary: "Skipped critic for trivial single-file verified edit.",
      issues: [],
      skipped: true,
    };
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), CRITIC_TIMEOUT_MS);
  const combined = AbortSignal.any([options.signal, controller.signal]);

  const userBody = [
    "# Task Requirement",
    options.taskPrompt.slice(0, 4_000),
    "",
    "# Latest Verification",
    options.lastCheckSummary?.slice(0, 2_000) ??
      (options.lastCheckPassed ? "Verification passed." : "No verification command recorded."),
    "",
    "# Workspace Git Diff",
    "```diff",
    options.diff.diff,
    "```",
  ].join("\n");

  let text = "";
  try {
    for await (const event of options.provider.stream(
      {
        model: options.provider.model,
        system: diffCriticPrompt.trim(),
        messages: [{ role: "user", content: userBody }],
        tools: [],
        maxTokens: 1_024,
      },
      combined,
    )) {
      if (event.type === "text") text += event.delta;
    }
  } catch {
    return { verdict: "PASS", summary: "Critic unavailable; skipped.", issues: [], skipped: true };
  } finally {
    clearTimeout(timer);
  }
  return parseCriticResponse(text);
}

export function formatCriticFeedback(verdict: DiffCriticVerdict): string {
  const lines = [
    "<system-reminder>",
    `Independent diff review reported FAIL: ${verdict.summary}`,
    "Address these concrete issues and re-verify before completing:",
    ...verdict.issues.map((issue, idx) => `${idx + 1}. [${issue.location}] ${issue.detail}`),
    "</system-reminder>",
  ];
  return lines.join("\n");
}
