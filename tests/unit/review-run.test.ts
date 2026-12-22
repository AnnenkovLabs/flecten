import { describe, expect, test } from "bun:test";
import type { ReviewLens, ReviewStartInput } from "../../shared/review";
import { findingStanding } from "../../shared/review-findings";
import type { ReviewSuggestions } from "../../shared/review-run";
import { type ReviewService, reviewService } from "../../src/app/review/service";
import { loadDismissals, saveReviewRun } from "../../src/app/review/storage";
import type { SubagentChildRequest } from "../../src/core/subagents/types";
import type { Event } from "../../src/core/types";
import { fakeChild, finishedRun, pause, reviewDeps, tempProject } from "../helpers/review";

const PAY = "export function charge(amount: number) {\n  return amount / 0;\n}\n";
const UTIL = "export function id(value: string) {\n  return value;\n}\n";
const CORRECTNESS: ReviewLens = { kind: "builtin", id: "correctness" };
const SECURITY: ReviewLens = { kind: "builtin", id: "security" };
const SINGLE: ReviewStartInput = {
  target: { kind: "project" },
  lenses: [CORRECTNESS],
  mode: "single",
};

function finding(overrides: Record<string, unknown> = {}) {
  return {
    title: "Division by zero in charge",
    severity: "high",
    confidence: 75,
    file: "src/pay.ts",
    startLine: 2,
    evidence: "  return amount / 0;",
    body: "The charge function divides the amount by zero on every call and returns Infinity.",
    ...overrides,
  };
}

function covered(findings: unknown[] = [finding()]) {
  return { findings, reviewed: ["src/pay.ts", "./src/util.ts"], skipped: [] };
}

/** `r`, `v`, `j`, `s` or `b`: the job letter of the agent a request starts. */
function role(request: SubagentChildRequest): string {
  return request.spec.id.slice("review-".length, "review-".length + 1);
}

function promptOf(request: SubagentChildRequest | undefined): string {
  const content = request?.messages[0]?.content;
  return typeof content === "string" ? content : "";
}

/** Answers a verifier: every candidate is confirmed unless `refute` picks its block. */
function verdicts(request: SubagentChildRequest, refute: (block: string) => boolean = () => false) {
  const blocks = promptOf(request).split("\n### ").slice(1);
  return {
    decisions: blocks.map((block) => {
      const id = block.slice(0, block.indexOf("\n"));
      return refute(block)
        ? { id, decision: "refuted", reason: "Line 2 returns the value on purpose." }
        : { id, decision: "confirmed", reason: "The quoted line divides by zero." };
    }),
  };
}

async function settledSuggestions(service: ReviewService): Promise<ReviewSuggestions> {
  for (let attempt = 0; attempt < 400; attempt += 1) {
    const current = (await service.overview()).suggestions;
    if (current && current.status !== "running") return current;
    await pause(10);
  }
  throw new Error("Suggestions did not settle in time.");
}

async function runOf(service: ReviewService, input: ReviewStartInput) {
  return finishedRun(service, (await service.start(input)).run?.id ?? "");
}

describe("review runs", () => {
  test("a multi-agent run verifies each defect once and keeps refuted ones apart", async () => {
    const cwd = await tempProject({ "src/pay.ts": PAY, "src/util.ts": UTIL });
    const child = fakeChild((request) => {
      if (role(request) === "v") return verdicts(request, (block) => block.includes("src/util.ts"));
      if (request.spec.id === "review-r1") return covered();
      return covered([
        finding({ title: "Charge divides the amount by zero", confidence: 100 }),
        finding({
          title: "Identity returns raw input",
          severity: "medium",
          file: "src/util.ts",
          evidence: "  return value;",
          body: "The id helper hands its input back unchanged, so callers receive raw text.",
        }),
      ]);
    });
    const service = reviewService(reviewDeps(cwd, child.runChild));
    const run = await runOf(service, {
      target: { kind: "project" },
      lenses: [CORRECTNESS, SECURITY],
      mode: "panel",
      note: "Money paths matter most.",
    });

    expect(run.status).toBe("done");
    expect(run.jobs.map((job) => `${job.role}:${job.lens}:${job.status}`)).toEqual([
      "reviewer:correctness:done",
      "reviewer:security:done",
      "verifier::done",
    ]);
    expect(run.findings).toHaveLength(2);
    const [kept, refuted] = run.findings;
    if (!kept || !refuted) throw new Error("expected two findings");
    expect(kept.verification).toBe("confirmed");
    expect(kept.sources.map((source) => source.reviewer).sort()).toEqual(["r1", "r2"]);
    expect(refuted.verification).toBe("refuted");
    expect(findingStanding(refuted, run.mode)).toBe("refuted");
    expect(run.coverage).toMatchObject({ total: 2, reviewed: 2, unreviewedCount: 0 });
    expect(run.incomplete).toBe(false);
    expect(run.verdict).toBe("attention");
    expect(run.score).toBe(85);
    expect(run.usage).toEqual({ input: 30, output: 15 });

    const reviewer = child.calls.find((call) => call.spec.id === "review-r1");
    if (!reviewer) throw new Error("expected the first reviewer");
    expect(reviewer.systemPrompt).toContain("# Mode: specialist on a panel");
    expect(reviewer.systemPrompt).toContain("## User note\n\nMoney paths matter most.");
    expect(reviewer.systemPrompt).not.toContain("at most 48 turns");
    expect(reviewer.budget).toEqual({ maxTokens: 2_000_000 });
    expect([...reviewer.allowedTools]).toEqual(["read", "grep", "glob", "lsp"]);
    expect([...reviewer.permissions]).toContainEqual({ action: "write", policy: "deny" });
    expect(reviewer.spec.model).toBe("gpt-5");
    expect(promptOf(reviewer)).toContain("src/pay.ts (as it stands)");
  });

  test("a failed reviewer or an unread file makes the run incomplete", async () => {
    const cwd = await tempProject({ "src/pay.ts": PAY, "src/util.ts": UTIL });
    const broken = fakeChild(() => {
      throw new Error("model unavailable");
    });
    const failed = await runOf(reviewService(reviewDeps(cwd, broken.runChild)), SINGLE);
    expect(failed.status).toBe("done");
    expect(failed.incomplete).toBe(true);
    expect(failed.jobs[0]).toMatchObject({ status: "failed", error: "model unavailable" });
    expect(failed.notes).toContainEqual({
      code: "reviewer-failed",
      detail: "r1: model unavailable",
    });
    expect(failed.coverage.unreviewedCount).toBe(2);

    const partial = fakeChild(() => ({
      findings: [],
      reviewed: ["src/pay.ts"],
      skipped: [{ file: "src/util.ts", reason: "out of budget" }],
      notes: "Ran out of budget.",
    }));
    const run = await runOf(reviewService(reviewDeps(cwd, partial.runChild)), SINGLE);
    expect(run.round).toBe(2);
    expect(run.verdict).toBe("clean");
    expect(run.incomplete).toBe(true);
    expect(run.coverage).toMatchObject({ total: 2, reviewed: 1, unreviewedCount: 0 });
    expect(run.coverage.skipped).toEqual([
      { path: "src/util.ts", reason: "declared", detail: "out of budget" },
    ]);
    expect(run.notes).toContainEqual({ code: "reviewer-note", detail: "r1: Ran out of budget." });
  });

  test("a described scope is mapped to files by an agent and becomes the note", async () => {
    const cwd = await tempProject({ "src/pay.ts": PAY, "src/util.ts": UTIL });
    const child = fakeChild((request) =>
      role(request) === "b" ? { paths: ["./src/pay.ts", "src/nowhere/**"] } : covered(),
    );
    const service = reviewService(reviewDeps(cwd, child.runChild));
    const run = await runOf(service, {
      target: { kind: "brief", text: "  The charge math  " },
      lenses: [CORRECTNESS],
      mode: "single",
    });

    expect(run.status).toBe("done");
    expect(run.note).toBe("The charge math");
    expect(run.scope).toMatchObject({ kind: "area", files: 1 });
    expect(run.coverage).toMatchObject({ total: 1, reviewed: 1, unreviewedCount: 0 });
    expect(run.usage.input).toBe(child.calls.length * 10);
    const [finder, reviewer] = child.calls;
    expect(finder?.spec.id).toBe("review-brief");
    expect([...(finder?.allowedTools ?? [])]).toEqual(["read", "grep", "glob", "lsp"]);
    expect(finder?.systemPrompt).toContain("# Scope from a description");
    expect(promptOf(finder)).toContain("## Description from the user\n\nThe charge math");
    expect(promptOf(finder)).toContain("src/util.ts");
    expect(reviewer?.systemPrompt).toContain("## User note\n\nThe charge math");
    expect(promptOf(reviewer)).toContain("src/pay.ts (as it stands)");

    const lost = fakeChild(() => ({ paths: ["src/nowhere/**"] }));
    const failed = await runOf(reviewService(reviewDeps(cwd, lost.runChild)), {
      target: { kind: "brief", text: "Billing" },
      lenses: [CORRECTNESS],
      mode: "single",
    });
    expect(failed.status).toBe("failed");
    expect(failed.error).toBe("No project files match this description.");
    expect(lost.calls).toHaveLength(1);
  });

  test("a swarm adds a challenger and a judge and stays inside the session limit", async () => {
    const cwd = await tempProject({ "src/pay.ts": PAY });
    let flying = 0;
    let peak = 0;
    const together = Promise.withResolvers<void>();
    const child = fakeChild(async (request) => {
      flying += 1;
      peak = Math.max(peak, flying);
      if (flying === 2) together.resolve();
      await Promise.race([together.promise, pause(2_000)]);
      await pause(15);
      flying -= 1;
      if (role(request) === "v") return verdicts(request);
      if (role(request) === "j") return { summary: "Fix f1 before shipping." };
      return { findings: [finding()], reviewed: ["src/pay.ts"], skipped: [] };
    });
    const service = reviewService(reviewDeps(cwd, child.runChild, undefined, 2));
    const run = await runOf(service, {
      target: { kind: "project" },
      lenses: [CORRECTNESS],
      mode: "swarm",
      models: [
        { provider: "openai", model: "gpt-5" },
        { provider: "anthropic", model: "claude" },
      ],
    });

    expect(peak).toBe(2);
    expect(run.jobs.map((job) => `${job.role}:${job.lens}@${job.model}`)).toEqual([
      "reviewer:correctness@openai/gpt-5",
      "reviewer:correctness@anthropic/claude",
      "reviewer:adversarial@openai/gpt-5",
      "verifier:@openai/gpt-5",
      "judge:@openai/gpt-5",
    ]);
    expect(run.jobs.every((job) => job.status === "done")).toBe(true);
    expect(run.findings).toHaveLength(1);
    expect(run.findings[0]?.verification).toBe("confirmed");
    expect(new Set(run.findings[0]?.sources.map((source) => source.model)).size).toBe(2);
    expect(run.summary).toBe("Fix f1 before shipping.");
    expect(run.stage).toBe("done");
    expect(promptOf(child.calls[child.calls.length - 1])).toContain("## Coverage ledger");
  });

  test("runs one review at a time, keeps a stopped run and settles a stale one", async () => {
    const cwd = await tempProject({ "src/pay.ts": PAY });
    let release: () => void = () => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const child = fakeChild(async () => {
      await gate;
      return covered();
    });
    const service = reviewService(reviewDeps(cwd, child.runChild));
    const id = (await service.start(SINGLE)).run?.id ?? "";
    await expect(service.start(SINGLE)).rejects.toThrow("already running");
    while (child.calls.length === 0) await pause(5);
    expect((await service.overview()).overview?.activeRunId).toBe(id);

    const stopping = service.stop(id);
    release();
    const stopped = (await stopping).run;
    if (!stopped) throw new Error("expected the stopped run");
    expect(stopped.status).toBe("stopped");
    expect(stopped.incomplete).toBe(true);
    expect(stopped.jobs[0]?.status).toBe("stopped");
    expect(stopped.notes).toContainEqual({ code: "interrupted" });
    expect((await service.overview()).overview?.activeRunId).toBeUndefined();

    await saveReviewRun(cwd, { ...stopped, id: "rv_stale", status: "running", notes: [] });
    const restarted = reviewService(reviewDeps(cwd, child.runChild));
    const listed = (await restarted.list()).runs ?? [];
    expect(listed.map((item) => `${item.id}:${item.status}`).sort()).toEqual(
      [`${id}:stopped`, "rv_stale:stopped"].sort(),
    );
    expect((await restarted.get("rv_stale")).run?.notes).toContainEqual({ code: "interrupted" });
    await expect(restarted.get("rv_missing")).rejects.toThrow("was not found");
    await restarted.dispose();
  });

  test("triage follows the user: intended is remembered and reopening forgets it", async () => {
    const cwd = await tempProject({ "src/pay.ts": PAY });
    const child = fakeChild(() => ({
      findings: [finding({ confidence: 100 })],
      reviewed: ["src/pay.ts"],
      skipped: [],
    }));
    const service = reviewService(reviewDeps(cwd, child.runChild));
    const first = await runOf(service, SINGLE);
    expect(first.score).toBe(85);
    const findingIds = [first.findings[0]?.id ?? ""];

    const fixing = await service.triage({ id: first.id, findingIds, triage: "fixing" });
    expect(fixing.handoff).toContain("# Fix selected review findings");
    expect(fixing.handoff).toContain("- location: src/pay.ts:2-2");
    const intended = await service.triage({ id: first.id, findingIds, triage: "intended" });
    expect(intended.handoff).toBeUndefined();
    expect(intended.run).toMatchObject({ score: 100, verdict: "clean" });
    expect((await loadDismissals(cwd)).map((item) => `${item.file}: ${item.title}`)).toEqual([
      "src/pay.ts: Division by zero in charge",
    ]);

    const second = await runOf(service, SINGLE);
    expect(second.round).toBe(2);
    expect(second.findings).toHaveLength(0);
    expect(second.notes).toContainEqual({ code: "dropped", detail: "1" });
    expect(child.calls[1]?.systemPrompt).toContain("- src/pay.ts: Division by zero in charge");

    const reopened = await service.triage({ id: first.id, findingIds, triage: "open" });
    expect(reopened.run?.score).toBe(85);
    expect(await loadDismissals(cwd)).toEqual([]);
    expect((await runOf(service, SINGLE)).findings).toHaveLength(1);
    expect((await service.delete(first.id)).runs).toHaveLength(2);
  });

  test("scope suggestions run in the background and keep only what exists", async () => {
    const cwd = await tempProject({ "src/auth/login.ts": "export const login = 1;\n" });
    const events: Event[] = [
      { type: "session.started", sessionId: "s1", provider: "p", model: "m", prompt: "Add login" },
      {
        type: "tool.finished",
        sessionId: "s1",
        call: { id: "c1", name: "write", args: { path: "src/auth/login.ts", content: "" } },
        result: { ok: true, output: "" },
      },
    ];
    const sessions = {
      list: async () => [{ id: "s1", title: "Login", updatedAt: "2026-01-01T00:00:00.000Z" }],
      read: async () => events,
    };
    let failing = false;
    const child = fakeChild(() => {
      if (failing) throw new Error("rate limited");
      return {
        areas: [
          { title: "Authentication", paths: ["src/auth/"], reason: "Recent churn." },
          { title: "Invented", paths: ["src/nowhere/**"], reason: "Does not exist." },
        ],
        lenses: [
          { title: "Security", instructions: "A built-in lens under its own name." },
          { title: "Money math", instructions: "Trace every amount to its rounding." },
        ],
        sessions: [
          { sessionId: "s1", title: "Login flow", verify: "Check the logout path." },
          { sessionId: "ghost", title: "Unknown", verify: "Nothing." },
        ],
      };
    });
    const service = reviewService(reviewDeps(cwd, child.runChild, sessions));
    expect((await service.suggest({ language: "ru" })).suggestions?.status).toBe("running");
    const ready = await settledSuggestions(service);
    expect(ready).toMatchObject({
      status: "ready",
      areas: [{ title: "Authentication", paths: ["src/auth"], reason: "Recent churn.", files: 1 }],
      lenses: [{ title: "Money math", instructions: "Trace every amount to its rounding." }],
      sessions: [
        { sessionId: "s1", title: "Login flow", files: 1, verify: "Check the logout path." },
      ],
    });
    expect(child.calls[0]?.systemPrompt).toContain("Interface language: Russian.");
    expect(promptOf(child.calls[0])).toContain("request: Add login");

    const restarted = reviewService(reviewDeps(cwd, child.runChild, sessions));
    expect((await restarted.overview()).suggestions?.status).toBe("ready");
    failing = true;
    await restarted.suggest({});
    const failed = await settledSuggestions(restarted);
    expect(failed.status).toBe("failed");
    expect(failed.error).toBe("rate limited");
    expect(failed.areas).toHaveLength(1);
  });
});
