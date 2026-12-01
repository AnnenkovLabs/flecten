import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseRecommendedLabel, type QuestionItem } from "../../shared/question";
import { hiddenToolSpecs, usesPatchTool } from "../../src/core/session/available-tools";
import { QuestionWaiters } from "../../src/core/session/questions";
import { runAsk } from "../../src/tools/ask/run";
import { askSpec } from "../../src/tools/ask/schema";
import { builtinTools } from "../../src/tools/builtin";
import type { FileDiagnostics } from "../../src/tools/diagnostics/types";
import { mismatchHint } from "../../src/tools/edit/match";
import { resolveLspPosition, runLsp } from "../../src/tools/lsp/run";
import { runRead } from "../../src/tools/read/run";
import { ToolRegistry } from "../../src/tools/registry";
import { runTodo } from "../../src/tools/todo/run";
import { todoSpec } from "../../src/tools/todo/schema";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { patchDiff, toolAction } from "../../ui/src/lib/agent";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import { groupActions } from "../../ui/src/lib/run/action-groups";
import {
  buildQuestionAnswers,
  canSubmitQuestionDraft,
  setQuestionCustomText,
  toggleQuestionOption,
} from "../../ui/src/lib/run/question-draft";
import {
  extractTodoEntries,
  latestTodosFromThread,
  todoProgress,
} from "../../ui/src/lib/run/todos";
import { toolName, toolSubject } from "../../ui/src/lib/tool-presentation";
import type { ThreadItem } from "../../ui/src/lib/types";

const dirs: string[] = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2_000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-overhaul-"));
  dirs.push(dir);
  return dir;
}

function ctx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_overhaul",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten/logs"),
    limits,
    reads: new ReadTracker(),
    ...overrides,
  };
}

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("model-adaptive tool exposure", () => {
  test("selects apply_patch for GPT-5+/Codex and edit/write for other models", () => {
    expect(usesPatchTool("gpt-5.4")).toBe(true);
    expect(usesPatchTool("openai/gpt-5-codex")).toBe(true);
    expect(usesPatchTool("codex-mini-latest")).toBe(true);
    expect(usesPatchTool("claude-sonnet-4-6")).toBe(false);
    expect(usesPatchTool("gemini-2.5-pro")).toBe(false);
    expect(usesPatchTool("gpt-4o")).toBe(false);

    const tools = new ToolRegistry(builtinTools(), { limits });
    const hiddenForGpt5 = hiddenToolSpecs(tools, { cwd: "/tmp", model: "gpt-5.4" });
    expect(hiddenForGpt5.has("edit")).toBe(true);
    expect(hiddenForGpt5.has("write")).toBe(false);
    expect(hiddenForGpt5.has("apply_patch")).toBe(false);

    const hiddenForClaude = hiddenToolSpecs(tools, { cwd: "/tmp", model: "claude-opus-4-6" });
    expect(hiddenForClaude.has("apply_patch")).toBe(true);
    expect(hiddenForClaude.has("edit")).toBe(false);
    expect(hiddenForClaude.has("write")).toBe(false);

    const hiddenHeadless = hiddenToolSpecs(tools, {
      cwd: "/tmp",
      model: "claude-sonnet-4-6",
      hasQuestions: false,
      hasDiagnostics: false,
    });
    expect(hiddenHeadless.has("ask")).toBe(true);
    expect(hiddenHeadless.has("lsp")).toBe(true);
  });
});

describe("blocking ask and QuestionWaiters", () => {
  test("parses (Recommended) suffixes without regexes", () => {
    expect(parseRecommendedLabel("PostgreSQL (Recommended)")).toEqual({
      text: "PostgreSQL",
      recommended: true,
    });
    expect(parseRecommendedLabel("SQLite")).toEqual({ text: "SQLite", recommended: false });
  });

  test("coerces legacy single-question calls and handles dismiss and abort cleanly", async () => {
    const cwd = await tempDir();
    const parsed = askSpec.schema.parse({
      question: "Pick a database?",
      options: ["Postgres (Recommended)", "SQLite"],
    });
    expect(parsed.questions).toHaveLength(1);
    expect(parsed.questions[0]?.options[0]?.label).toBe("Postgres (Recommended)");

    const events: string[] = [];
    const waiters = new QuestionWaiters((event) => events.push(event.type));
    const dismissRun = runAsk(parsed, ctx(cwd, { callId: "c1", questions: waiters.gate("c1") }));
    const pending = waiters.pending()[0];
    expect(pending?.callId).toBe("c1");
    if (!pending) return;
    waiters.dismiss(pending.id, "Use defaults");
    const dismissed = await dismissRun;
    expect(dismissed.ok).toBe(false);
    expect(dismissed.error).toContain("dismissed");
    expect(dismissed.error).toContain("Use defaults");
    expect(dismissed.data).toMatchObject({ kind: "question", status: "dismissed" });
    expect(events).toEqual(["question.requested", "question.resolved"]);

    const controller = new AbortController();
    const abortRun = runAsk(
      parsed,
      ctx(cwd, { callId: "c2", signal: controller.signal, questions: waiters.gate("c2") }),
    );
    controller.abort();
    const aborted = await abortRun;
    expect(aborted.ok).toBe(false);
    expect(aborted.error).toContain("cancelled");
    expect(aborted.data).toMatchObject({ kind: "question", status: "aborted" });
  });
});

describe("stateless todo", () => {
  test("coerces legacy op/todos payloads and enforces a single in_progress item", async () => {
    const cwd = await tempDir();
    const parsed = todoSpec.schema.parse({
      op: "set",
      todos: [
        { id: "1", text: "Step A", status: "in_progress" },
        { id: "2", content: "Step B", status: "in_progress", priority: "high" },
      ],
    });
    const res = await runTodo(parsed, ctx(cwd));
    expect(res.ok).toBe(true);
    const data = res.data as { items: Array<{ content: string; status: string }> };
    expect(data.items).toEqual([
      { content: "Step A", status: "in_progress" },
      { content: "Step B", status: "pending" },
    ]);
  });
});

describe("lsp symbol resolution, edit mismatch hints, and read upgrades", () => {
  test("resolveLspPosition locates symbols by name, #N occurrence, or unique file scan", () => {
    const body = [
      "export function alpha(x: number) {",
      "  return alpha(x) + beta(x);",
      "}",
      "const beta = (n: number) => n * 2;",
    ].join("\n");

    expect(resolveLspPosition(body, 2, undefined, "alpha")).toEqual({ line: 2, column: 10 });
    expect(resolveLspPosition(body, undefined, undefined, "beta#2")).toEqual({
      line: 4,
      column: 7,
    });
    expect(resolveLspPosition(body, 1, undefined, undefined)).toEqual({ line: 1, column: 1 });
    const ambiguous = resolveLspPosition(body, undefined, undefined, "alpha");
    expect("error" in ambiguous && ambiguous.error).toContain("appears 2 times");
  });

  test("runLsp returns structured data for locations and hover", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "mod.ts");
    await writeFile(file, "export const targetSymbol = 123;\n");
    const diagnostics: FileDiagnostics = {
      beforeWrite: async () => new Map(),
      afterWrite: async () => [],
      inspectFile: async () => [],
      queryLsp: async (_file, method, params) => {
        if (method === "textDocument/definition") {
          expect(params.position).toEqual({ line: 0, character: 13 });
          return [{ uri: `file://${file}`, range: { start: { line: 0, character: 13 } } }];
        }
        return null;
      },
      dispose: async () => {},
    };
    const res = await runLsp(
      { op: "definition", path: "mod.ts", symbol: "targetSymbol" },
      ctx(cwd, { diagnostics }),
    );
    expect(res.ok).toBe(true);
    expect(res.data).toMatchObject({
      kind: "lsp",
      op: "definition",
      locations: [{ path: "mod.ts", line: 1, column: 14 }],
    });
  });

  test("mismatchHint detects already-applied edits and multi-line voting locations", () => {
    const body = [
      "function compute(a: number) {",
      "  const doubled = a * 2;",
      "  return doubled + 1;",
      "}",
    ].join("\n");
    const already = mismatchHint(
      body,
      "const old = 0;",
      "  const doubled = a * 2;\n  return doubled + 1;",
    );
    expect(already).toContain("already present");

    const near = mismatchHint(body, "  const doubled = a * 2;\n  return doubled + 999;", "x");
    expect(near).toContain("around line 2");
    expect(near).toContain("2:   const doubled = a * 2;");
  });

  test("read supports negative offset tail reading and suggests near-match filenames on ENOENT", async () => {
    const cwd = await tempDir();
    await writeFile(join(cwd, "config.ts"), "l1\nl2\nl3\nl4\nl5\n");
    const tail = await runRead({ path: "config.ts", offset: -2 }, ctx(cwd));
    expect(tail.ok).toBe(true);
    expect(tail.output).toContain("4: l4");
    expect(tail.output).toContain("5: l5");
    expect(tail.output).not.toContain("1: l1");

    const missing = await runRead({ path: "conifg.ts" }, ctx(cwd));
    expect(missing.ok).toBe(false);
    expect(missing.error).toContain("Did you mean: config.ts?");
  });
});

describe("UI tool presenters, patch diffs, todos, and question draft", () => {
  test("extracts patch diffs, accurate actionMeta, lsp grouping, and hides routine todos", () => {
    setLocale("en");
    const patch = [
      "*** Begin Patch",
      "*** Update File: src/a.ts",
      "@@",
      "-const a = 1;",
      "+const a = 2;",
      "+const b = 3;",
      "*** Add File: src/new.ts",
      "+export const x = 1;",
      "*** End Patch",
    ].join("\n");
    const patchResult = {
      ok: true,
      output: "Applied",
      data: {
        kind: "patch",
        files: [
          { path: "src/a.ts", state: "M", add: 2, del: 1, hunks: [] },
          { path: "src/new.ts", state: "A", add: 1, del: 0, hunks: [] },
        ],
      },
    };
    const parsed = patchDiff(patchResult);
    expect(parsed?.add).toBe(3);
    expect(parsed?.del).toBe(1);
    expect(parsed?.files.map((f) => `${f.state}:${f.path}`)).toEqual([
      "M:src/a.ts",
      "A:src/new.ts",
    ]);

    const patchAction = toolAction({ id: "p1", name: "apply_patch", args: { patch } }, patchResult);
    expect(patchAction.label).toBe("Apply patch");
    expect(patchAction.subject).toBe("src/a.ts (+1)");
    expect(patchAction.add).toBe(3);
    expect(patchAction.del).toBe(1);
    expect(patchAction.detail?.patchFiles).toHaveLength(2);

    const lsp1 = toolAction(
      { id: "l1", name: "lsp", args: { op: "definition", path: "src/a.ts", symbol: "foo" } },
      {
        ok: true,
        output: "src/a.ts:1:1",
        data: {
          kind: "lsp",
          operation: "definition",
          locations: [{ file: "src/a.ts", line: 1, column: 1 }],
        },
      },
    );
    const read1 = toolAction(
      { id: "r1", name: "read", args: { path: "src/a.ts" } },
      { ok: true, output: "1: hi", data: { kind: "file", path: "src/a.ts", start: 1, end: 1 } },
    );
    const todoOk = toolAction(
      { id: "t1", name: "todo", args: { items: [{ content: "Ship", status: "in_progress" }] } },
      {
        ok: true,
        output: "ok",
        data: { kind: "todo", items: [{ content: "Ship", status: "in_progress" }] },
      },
    );
    expect(toolName("lsp", { op: "definition" })).toBe("Find definition");
    expect(
      toolSubject({
        id: "l1",
        name: "lsp",
        args: { op: "definition", path: "src/a.ts", symbol: "foo" },
      }),
    ).toBe("foo · src/a.ts");
    const grouped = groupActions([lsp1, read1, todoOk]);
    expect(grouped).toHaveLength(1);
    expect(grouped[0]?.kind).toBe("group");

    const entries = extractTodoEntries(todoOk.detail?.resultData);
    expect(entries).toEqual([{ content: "Ship", status: "in_progress" }]);
    const thread: ThreadItem[] = [
      {
        kind: "run",
        id: "run-1",
        summary: {
          duration: "1s",
          actions: 1,
          criteria: 0,
          text: "",
          turns: [],
          list: [todoOk],
          files: [],
          live: false,
        },
      },
    ];
    expect(latestTodosFromThread(thread)).toEqual([{ content: "Ship", status: "in_progress" }]);
    expect(todoProgress(entries ?? [])).toEqual({
      total: 1,
      completed: 0,
      inProgress: 1,
      pending: 0,
      cancelled: 0,
      active: { content: "Ship", status: "in_progress" },
      next: undefined,
      allDone: false,
    });
  });

  test("question-draft handles single-select, multi-select, and custom text answers", () => {
    const questions: QuestionItem[] = [
      {
        id: "db",
        header: "Database",
        question: "Which DB?",
        options: [{ label: "Postgres" }, { label: "SQLite" }],
      },
      {
        id: "features",
        header: "Features",
        question: "Pick features",
        options: [{ label: "Auth" }, { label: "Billing" }],
        multiple: true,
      },
    ];
    const [q1, q2] = questions;
    if (!q1 || !q2) throw new Error("missing fixture questions");
    let draft = { selected: {}, custom: {} };
    expect(canSubmitQuestionDraft(draft, questions)).toBe(false);
    draft = toggleQuestionOption(draft, q1, "Postgres");
    draft = setQuestionCustomText(draft, q1, "With pgvector enabled");
    draft = toggleQuestionOption(draft, q2, "Auth");
    draft = toggleQuestionOption(draft, q2, "Billing");
    draft = setQuestionCustomText(draft, q2, "Audit log");
    expect(canSubmitQuestionDraft(draft, questions)).toBe(true);
    expect(buildQuestionAnswers(draft, questions)).toEqual([
      { id: "db", values: ["Postgres"], customText: "With pgvector enabled" },
      { id: "features", values: ["Auth", "Billing"], customText: "Audit log" },
    ]);
    draft = toggleQuestionOption(draft, q1, "Postgres");
    expect(buildQuestionAnswers(draft, questions)[0]).toEqual({
      id: "db",
      values: [],
      customText: "With pgvector enabled",
    });
  });
});
