import { describe, expect, test } from "bun:test";
import {
  applyHashEdits,
  formatHashline,
  hashLine,
  parseHashRef,
  stripHashlinePrefix,
} from "../../src/tools/util/hashline";

const ref = (body: string, line: number): string => {
  const text = (body.split("\n")[line - 1] ?? "").replace("\r", "");
  return `${line}:${hashLine(text)}`;
};

describe("hashline format", () => {
  test("hashes are stable two-character hex", () => {
    expect(hashLine("const a = 1;")).toHaveLength(2);
    expect(hashLine("const a = 1;")).toBe(hashLine("const a = 1;"));
    expect(formatHashline(3, "abc")).toBe(`3:${hashLine("abc")}|abc`);
  });
  test("parses references and copied prefixes", () => {
    expect(parseHashRef("12:a3")).toEqual({ line: 12, hash: "a3" });
    expect(parseHashRef("12#A3")).toEqual({ line: 12, hash: "a3" });
    expect(parseHashRef("12:a3|const x = 1;")).toEqual({ line: 12, hash: "a3" });
    expect(parseHashRef("x:a3")).toBeUndefined();
    expect(parseHashRef("12:zz")).toBeUndefined();
    expect(stripHashlinePrefix(`5:${hashLine("text")}|text`)).toBe("text");
    expect(stripHashlinePrefix("plain line")).toBe("plain line");
  });
});

describe("applyHashEdits", () => {
  test("replaces, deletes and inserts by reference", () => {
    const body = "a\nb\nc\n";
    expect(applyHashEdits(body, [{ op: "replace", start: ref(body, 2), content: "B" }])).toEqual({
      ok: true,
      body: "a\nB\nc\n",
      applied: 1,
    });
    const deleted = applyHashEdits(body, [
      { op: "delete", start: ref(body, 1), end: ref(body, 2) },
    ]);
    expect(deleted.ok && deleted.body).toBe("c\n");
  });
  test("inserting after the last line keeps the missing final newline", () => {
    const body = "a\nb\nc";
    const result = applyHashEdits(body, [
      { op: "insert_after", start: ref(body, 3), content: "d" },
    ]);
    expect(result.ok && result.body).toBe("a\nb\nc\nd");
  });
  test("keeps CRLF endings", () => {
    const body = "a\r\nb\r\n";
    const result = applyHashEdits(body, [{ op: "replace", start: ref(body, 1), content: "x\ny" }]);
    expect(result.ok && result.body).toBe("x\r\ny\r\nb\r\n");
  });
  test("applies several edits bottom-up", () => {
    const body = "one\ntwo\nthree\n";
    const result = applyHashEdits(body, [
      { op: "replace", start: ref(body, 1), content: "ONE" },
      { op: "insert_after", start: ref(body, 3), content: "four" },
    ]);
    expect(result.ok && result.body).toBe("ONE\ntwo\nthree\nfour\n");
  });
  test("a stale hash rejects the whole batch and shows the current line", () => {
    const body = "a\nb\n";
    const result = applyHashEdits(body, [
      { op: "replace", start: ref(body, 1), content: "A" },
      { op: "replace", start: "2:00", content: "B" },
    ]);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toContain(formatHashline(2, "b"));
  });
  test("overlapping edits are refused", () => {
    const body = "a\nb\nc\n";
    const result = applyHashEdits(body, [
      { op: "replace", start: ref(body, 1), end: ref(body, 2), content: "x" },
      { op: "replace", start: ref(body, 2), content: "y" },
    ]);
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.error).toContain("overlaps");
  });
});
