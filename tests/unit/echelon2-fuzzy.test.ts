import { describe, expect, test } from "bun:test";
import { applyHunks } from "../../src/tools/apply-patch/hunks";
import { findEditMatches } from "../../src/tools/edit/match";

const find = (body: string, oldString: string, replaceAll = false) => {
  const result = findEditMatches(body, oldString, "REPLACED", replaceAll);
  return { strategy: result.strategy, count: result.matches.length };
};

describe("fuzzy edit matching", () => {
  test("collapses internal whitespace", () => {
    expect(find("function f() {\n  return  a +  b;\n}\n", "return a + b;")).toEqual({
      strategy: "whitespace",
      count: 1,
    });
  });
  test("unescapes an escaped search string", () => {
    expect(find("line one\nline two\n", "line one\\nline two")).toEqual({
      strategy: "escape",
      count: 1,
    });
  });
  test("ignores blank lines around the search block", () => {
    expect(find("x\nfoo();\nbar();\ny\n", "\n\nfoo();\nbar();\n\n")).toEqual({
      strategy: "trimmedBoundary",
      count: 1,
    });
  });
  test("matches by surrounding lines when half the middle agrees", () => {
    const body = "function f() {\n  const a = 2;\n  return a;\n}\n";
    const old = "function f() {\n  const a = 1;\n  return a;\n}";
    expect(find(body, old)).toEqual({ strategy: "contextAware", count: 1 });
  });
  test("block anchors need a similar middle", () => {
    expect(find("if (x) {\n  doThing(alphaBeta);\n}\n", "if (x) {\n  doThing(alpha);\n}")).toEqual({
      strategy: "blockAnchor",
      count: 1,
    });
    expect(find("if (x) {\n  y();\n}\n", "if (x) {\n  totally different stuff here\n}").count).toBe(
      0,
    );
  });
  test("replaceAll reaches the fuzzy stage", () => {
    expect(find("a  b\nx\na   b\n", "a b", true)).toEqual({ strategy: "whitespace", count: 2 });
  });
});

describe("apply_patch hunk order", () => {
  test("applies hunks given out of file order", () => {
    const result = applyHunks("f.txt", "one\ntwo\nthree\nfour\nfive\n", [
      {
        lines: [
          { kind: "context", text: "four" },
          { kind: "delete", text: "five" },
          { kind: "add", text: "FIVE" },
        ],
      },
      {
        lines: [
          { kind: "context", text: "one" },
          { kind: "delete", text: "two" },
          { kind: "add", text: "TWO" },
        ],
      },
    ]);
    expect(result).toBe("one\nTWO\nthree\nfour\nFIVE\n");
  });
});
