import { describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { isReviewRunId, type ReviewReply } from "../../shared/review";
import { findingStanding, scoreFindings } from "../../shared/review-findings";
import { reviewPlanSize } from "../../shared/review-plan";
import { checkCandidate } from "../../src/app/review/checks";
import { parseNameStatus, parseUnifiedDiff } from "../../src/app/review/diff";
import { classifyPathSkip } from "../../src/app/review/filters";
import { matchesPattern, selectPaths } from "../../src/app/review/match";
import { mergeFindings } from "../../src/app/review/merge";
import { planReviewers, planVerifiers } from "../../src/app/review/plan";
import { judgePrompt, reviewerPrompt, verifierPrompt } from "../../src/app/review/prompt";
import { reviewService } from "../../src/app/review/service";
import { reviewHandlers } from "../../src/app/review-handlers";
import { emptyUsage } from "../../src/core/types/message";
import { finishedRun } from "../helpers/review";

describe("review engine pure modules", () => {
  test("parses unified diffs, name-status, path patterns, and skip filters", () => {
    const diff = [
      "diff --git a/src/a.ts b/src/a.ts",
      "--- a/src/a.ts",
      "+++ b/src/a.ts",
      "@@ -1,2 +1,3 @@",
      " const a = 1;",
      "+const b = 2;",
      " export { a };",
    ].join("\n");
    const parsed = parseUnifiedDiff(diff);
    expect(parsed).toHaveLength(1);
    expect(parsed[0]?.path).toBe("src/a.ts");
    expect(parsed[0]?.additions).toBe(1);
    expect(parsed[0]?.changed).toEqual([[2, 2]]);

    expect(parseNameStatus("A\0src/new.ts\0R100\0old.ts\0new.ts\0")).toEqual([
      { path: "src/new.ts", status: "added" },
      { path: "new.ts", oldPath: "old.ts", status: "renamed" },
    ]);
    expect(matchesPattern("src/**/*.ts", "src/app/review/plan.ts")).toBe(true);
    expect(selectPaths(["src/**"], ["src/a.ts", "docs/a.md"])).toEqual(["src/a.ts"]);
    expect(classifyPathSkip("bun.lock")).toBe("lock");
    expect(classifyPathSkip("node_modules/a/index.js")).toBe("vendored");
    expect(classifyPathSkip("assets/logo.png")).toBe("binary");
    expect(isReviewRunId("rv_abc123")).toBe(true);
    expect(isReviewRunId("../bad")).toBe(false);
  });

  test("checks candidates, merges duplicates, scores deterministically, and plans modes", () => {
    const lines = ["const x = 1;", "return x / 0;", "export default x;"];
    const c1 = checkCandidate(
      "f1",
      {
        title: "Division by zero",
        severity: "high",
        confidence: 95,
        file: "./src/math.ts",
        startLine: 2,
        evidence: "return x / 0;",
        body: "Divides by zero on every call.",
        lens: "correctness",
        reviewer: "r1",
        model: "openai/gpt-5",
      },
      { lines, changed: [[2, 2]] },
    );
    expect(c1.finding?.anchored).toBe(true);
    expect(c1.finding?.inChange).toBe(true);
    expect(c1.finding?.confidence).toBe(100);

    const c2 = checkCandidate(
      "f2",
      {
        title: "Division by zero",
        severity: "high",
        confidence: 75,
        file: "src/math.ts",
        startLine: 2,
        evidence: "return x / 0;",
        body: "Divides by zero on every call.",
        lens: "correctness",
        reviewer: "r2",
        model: "anthropic/claude",
      },
      { lines, changed: [[2, 2]] },
    );
    if (!c1.finding || !c2.finding) throw new Error("expected findings");
    const merged = mergeFindings(
      [c1.finding, c2.finding].map((f) => ({ ...f, verification: "confirmed" as const })),
    );
    expect(merged).toHaveLength(1);
    const first = merged[0];
    if (!first) throw new Error("expected merged finding");
    expect(first.sources).toHaveLength(2);
    expect(findingStanding(first, "panel")).toBe("finding");
    const scored = scoreFindings(merged, "panel");
    expect(scored.verdict).toBe("attention");
    expect(scored.score).toBeLessThan(100);
    // An open question never blocks, and it is never a clean result either.
    const open = { ...first, verification: "unresolved" as const };
    expect(findingStanding(open, "panel")).toBe("question");
    expect(scoreFindings([open], "panel").verdict).toBe("attention");
    expect(scoreFindings([{ ...open, severity: "critical" }], "panel").verdict).toBe("attention");
    expect(scoreFindings([{ ...open, severity: "low" }], "panel").verdict).toBe("minor");
    expect(scoreFindings([{ ...first, severity: "critical" }], "panel").verdict).toBe("blocking");
    expect(scoreFindings([{ ...first, triage: "intended" }], "panel").verdict).toBe("clean");

    expect(reviewPlanSize("single", 3, 1, 10).total).toBe(1);
    expect(reviewPlanSize("panel", 3, 2, 10).reviewers).toBe(3);
    const plans = planReviewers(
      "panel",
      [
        { kind: "builtin", id: "correctness" },
        { kind: "builtin", id: "security" },
      ],
      [{ provider: "openai", model: "gpt-5" }],
      [{ path: "src/math.ts", status: "present", additions: 0, deletions: 0 }],
    );
    expect(plans).toHaveLength(2);
    const firstPlan = plans[0];
    if (!firstPlan) throw new Error("expected plan");
    const scope = {
      kind: "area" as const,
      files: [{ path: "src/math.ts", status: "present" as const, additions: 0, deletions: 0 }],
      deleted: [],
      skipped: [],
      intent: "check math",
      rules: "",
      notes: [],
    };
    expect(reviewerPrompt(scope, firstPlan)).toContain("src/math.ts");
    expect(verifierPrompt(scope, merged)).toContain("Division by zero");
    const verifiers = planVerifiers(merged, [
      { provider: "openai", model: "gpt-5" },
      { provider: "anthropic", model: "claude" },
    ]);
    expect(verifiers.plans).toHaveLength(1);
  });

  test("reviewService runs end-to-end with read-only child runner, persists, triages, and handles commands", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-review-"));
    await mkdir(join(cwd, "src"), { recursive: true });
    await writeFile(join(cwd, "src/app.ts"), "export const answer = 42;\n");
    const svc = reviewService({
      cwd,
      config: () => ({ provider: "openai", model: "gpt-5" }) as never,
      sessions: { list: async () => [], read: async () => [] },
      runChild: async () => ({
        text: JSON.stringify({
          findings: [
            {
              title: "Hardcoded answer",
              severity: "medium",
              confidence: 75,
              file: "src/app.ts",
              startLine: 1,
              evidence: "export const answer = 42;",
              body: "Hardcoded constant ignores input.",
            },
          ],
          reviewed: ["src/app.ts"],
          skipped: [],
        }),
        usage: emptyUsage(),
      }),
    });
    const rawHandlers = reviewHandlers({ review: svc } as never);
    const call = async (cmd: { type: keyof typeof rawHandlers; [k: string]: unknown }) =>
      (await rawHandlers[cmd.type](cmd as never)) as { review?: ReviewReply } | undefined;
    const ov = await call({ type: "review.overview" });
    expect(ov?.review?.overview?.projectFiles).toBe(1);
    const started = await call({
      type: "review.start",
      target: { kind: "project" },
      lenses: [{ kind: "builtin", id: "correctness" }],
      mode: "single",
    });
    const id = started?.review?.run?.id;
    expect(id).toBeTruthy();
    const run = await finishedRun(svc, id ?? "");
    const fetched = await call({ type: "review.get", id });
    expect(fetched?.review?.run?.status).toBe("done");
    expect(run.findings).toHaveLength(1);
    if (!run.findings[0]) throw new Error("expected a finding");
    expect(judgePrompt(run)).toContain("Hardcoded answer");

    const fid = run.findings[0].id;
    const triaged = await call({
      type: "review.triage",
      id,
      findingIds: [fid],
      triage: "fixing",
    });
    expect(triaged?.review?.handoff).toContain("Hardcoded answer");

    const listed = await call({ type: "review.list" });
    expect(listed?.review?.runs?.length).toBe(1);
    const deleted = await call({ type: "review.delete", id });
    expect(deleted?.review?.runs?.length).toBe(0);
    await svc.dispose();
  });
});
