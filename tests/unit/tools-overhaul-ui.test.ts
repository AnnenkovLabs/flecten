import { describe, expect, test } from "bun:test";
import { parseRecommendedLabel, type QuestionItem } from "../../shared/question";
import { patchDiff, toolAction } from "../../ui/src/lib/agent";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import { groupActions } from "../../ui/src/lib/run/action-groups";
import {
  buildQuestionAnswers,
  canSubmitQuestionDraft,
  savedQuestionDraft,
  saveQuestionDraft,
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

describe("blocking ask and QuestionWaiters", () => {
  test("parses (Recommended) suffixes without regexes", () => {
    expect(parseRecommendedLabel("PostgreSQL (Recommended)")).toEqual({
      text: "PostgreSQL",
      recommended: true,
    });
    expect(parseRecommendedLabel("SQLite")).toEqual({ text: "SQLite", recommended: false });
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

  test("question-draft keeps an unsent answer by its question", () => {
    const values = new Map<string, string>();
    const before = Object.getOwnPropertyDescriptor(globalThis, "sessionStorage");
    Object.defineProperty(globalThis, "sessionStorage", {
      configurable: true,
      value: {
        getItem: (key: string) => values.get(key) ?? null,
        setItem: (key: string, value: string) => values.set(key, value),
      },
    });
    try {
      const draft = { selected: {}, custom: { db: "half an answer" } };
      saveQuestionDraft("s1:q1", 1, draft);
      expect(savedQuestionDraft("s1:q1")).toEqual({ step: 1, draft });
      expect(savedQuestionDraft("s2:q1")).toBeUndefined();
    } finally {
      if (before) Object.defineProperty(globalThis, "sessionStorage", before);
      else Reflect.deleteProperty(globalThis, "sessionStorage");
    }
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
