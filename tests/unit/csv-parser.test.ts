import { describe, expect, test } from "bun:test";
import { parseDelimitedText } from "../../ui/src/lib/ide/csv";

describe("parseDelimitedText", () => {
  test("parses quoted CSV fields, escaped quotes, and embedded newlines", () => {
    const csv = 'name,note,score\r\n"Alice","Says ""hi""\nline 2",42\r\nBob,"a, b",10\r\n';
    const parsed = parseDelimitedText(csv, "report.csv");
    expect(parsed.delimiter).toBe(",");
    expect(parsed.headers).toEqual(["name", "note", "score"]);
    expect(parsed.rows).toEqual([
      ["Alice", 'Says "hi"\nline 2', "42"],
      ["Bob", "a, b", "10"],
    ]);
    expect(parsed.truncated).toBe(false);
  });

  test("parses TSV files and respects row cap", () => {
    const tsv = "a\tb\n1\t2\n3\t4\n5\t6\n";
    const parsed = parseDelimitedText(tsv, "data.tsv", 2);
    expect(parsed.delimiter).toBe("\t");
    expect(parsed.headers).toEqual(["a", "b"]);
    expect(parsed.rows).toEqual([
      ["1", "2"],
      ["3", "4"],
    ]);
    expect(parsed.truncated).toBe(true);
  });
});
