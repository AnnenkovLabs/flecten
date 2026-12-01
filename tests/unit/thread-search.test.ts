import { describe, expect, it } from "bun:test";
import { buildThreadMatches, runSearchFocus } from "../../ui/src/lib/thread-search";
import { stripHtmlText } from "../../ui/src/lib/thread-search-text";
import { matchesShortcutKey } from "../../ui/src/lib/thread-shortcuts";
import type { ThreadItem } from "../../ui/src/lib/types";

describe("thread search occurrences", () => {
  it("counts every individual occurrence across messages, runs, and answers in order", () => {
    const items: ThreadItem[] = [
      { kind: "message", id: "m1", text: "README and README again" },
      {
        kind: "run",
        id: "r1",
        summary: {
          duration: "2 s",
          actions: 2,
          criteria: 0,
          turns: [
            {
              index: 0,
              reasoning: "Check README first",
              actions: [
                {
                  id: "a-read",
                  icon: "file",
                  tool: "read",
                  label: "Read file",
                  subject: "README.md",
                  duration: "1 s",
                  detail: {
                    input: { path: "README.md" },
                    output: "Line 1: README\nLine 2: README",
                  },
                },
                {
                  id: "a-grep",
                  icon: "search",
                  tool: "grep",
                  label: "Search",
                  subject: "README",
                  duration: "1 s",
                },
              ],
            },
          ],
          list: [],
          text: "Summary mentions README",
          files: [],
        },
      },
      {
        kind: "answer",
        id: "a1",
        text: "Updated **README** twice: README.",
        summaryHtml: "<p>Done with README</p>",
      },
    ];

    const matches = buildThreadMatches(items, "README");
    expect(matches.map((m) => [m.itemId, m.target.area, m.occurrence])).toEqual([
      ["m1", "item", 0],
      ["m1", "item", 1],
      ["r1", "run-reasoning", 0],
      ["r1", "run-action-head", 0],
      ["r1", "run-action-detail", 0],
      ["r1", "run-action-detail", 1],
      ["r1", "run-action-technical", 0],
      ["r1", "run-action-head", 0],
      ["r1", "run-text", 0],
      ["a1", "answer-markdown", 0],
      ["a1", "answer-markdown", 1],
      ["a1", "answer-summary", 0],
    ]);

    const groupFocus = runSearchFocus(matches[4], "r1");
    expect(groupFocus).toEqual({
      actionId: "a-read",
      groupId: "group-a-read",
      openDetail: true,
    });

    const techFocus = runSearchFocus(matches[6], "r1");
    expect(techFocus).toEqual({
      actionId: "a-read",
      groupId: "group-a-read",
      openDetail: true,
      openTechnical: true,
    });

    const reasoningFocus = runSearchFocus(matches[2], "r1");
    expect(reasoningFocus).toEqual({ turnIndex: 0 });
  });

  it("respects matchCase when enabled", () => {
    const items: ThreadItem[] = [{ kind: "message", id: "m1", text: "Readme readme README" }];
    expect(buildThreadMatches(items, "README", { matchCase: false })).toHaveLength(3);
    expect(buildThreadMatches(items, "README", { matchCase: true })).toHaveLength(1);
    expect(buildThreadMatches(items, "Readme", { matchCase: true })).toHaveLength(1);
  });

  it("strips code copy buttons and tags from rendered html", () => {
    const html =
      '<div class="code-block"><div class="code-head"><span class="code-lang">ts</span><button type="button" class="code-copy">Copy</button></div><pre><code>Copy me</code></pre></div>';
    expect(stripHtmlText(html)).toContain("Copy me");
    expect(stripHtmlText(html).trim()).toBe("ts\nCopy me");
  });
});

describe("thread shortcut key matching", () => {
  it("matches Latin keys and falls back to physical code on non-Latin layouts", () => {
    expect(matchesShortcutKey({ key: "f", code: "KeyF" } as KeyboardEvent, "f", "KeyF")).toBe(true);
    expect(matchesShortcutKey({ key: "а", code: "KeyF" } as KeyboardEvent, "f", "KeyF")).toBe(true);
    expect(matchesShortcutKey({ key: "п", code: "KeyG" } as KeyboardEvent, "g", "KeyG")).toBe(true);
    expect(matchesShortcutKey({ key: "u", code: "KeyF" } as KeyboardEvent, "f", "KeyF")).toBe(
      false,
    );
  });
});
