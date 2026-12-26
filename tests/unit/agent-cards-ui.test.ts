import { describe, expect, test } from "bun:test";
import {
  actionCard,
  bySeverity,
  chapterTitle,
  chatState,
  moduleState,
} from "../../ui/src/lib/agent-cards/state";
import type { RunAction } from "../../ui/src/lib/types";

const action = (tool: string, resultData: unknown, state: RunAction["state"] = "succeeded") =>
  ({ id: tool, tool, state, detail: { resultData } }) as unknown as RunAction;

describe("card state", () => {
  const chapter = { kind: "chapter_card", title: "Release" };

  test("only a finished card tool with good data draws", () => {
    expect(actionCard(action("mark_chapter", chapter))?.kind).toBe("chapter_card");
    expect(actionCard(action("mark_chapter", chapter, "failed"))).toBeUndefined();
    expect(actionCard(action("mark_chapter", { kind: "chapter_card" }))).toBeUndefined();
    expect(actionCard(action("mcp__x__y", chapter))).toBeUndefined();
    expect(actionCard(action("send_file", chapter))).toBeUndefined();
    expect(chapterTitle([action("read", {}), action("mark_chapter", chapter)])).toBe("Release");
  });

  test("truth wins over what was clicked", () => {
    const facts = { installing: true, error: "x", listed: true, loading: false };
    expect(moduleState({ ...facts, installed: true })).toBe("installed");
    expect(moduleState({ ...facts, installed: false })).toBe("installing");
    expect(moduleState({ ...facts, installed: false, installing: false })).toBe("failed");
    expect(moduleState({ ...facts, installed: false, installing: false, error: undefined })).toBe(
      "install",
    );
    expect(chatState({ exists: true, starting: true, error: "x" })).toBe("open");
    expect(chatState({ exists: undefined, starting: false, error: undefined })).toBe("checking");
    expect(chatState({ exists: false, starting: false, error: undefined })).toBe("start");
  });

  test("findings read worst first", () => {
    const finding = { file: "a.ts", line: 1, summary: "s", failure: "f" };
    const sorted = bySeverity([
      { ...finding, severity: "low" },
      { ...finding, severity: "critical" },
    ]);
    expect(sorted.map((item) => item.severity)).toEqual(["critical", "low"]);
  });
});
