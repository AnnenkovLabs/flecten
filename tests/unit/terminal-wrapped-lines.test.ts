import { describe, expect, test } from "bun:test";
import type { ILink, Terminal } from "@xterm/xterm";
import {
  createTerminalLinkProvider,
  osc52Text,
  plainPaste,
  searchTerminalBuffer,
} from "../../ui/src/lib/terminal/xterm-config";

/** A buffer of rows ten cells wide; `wrapped` rows continue the one above. */
function terminal(rows: Array<{ text: string; wrapped?: boolean }>): Terminal {
  const line = (row: number) => {
    const found = rows[row];
    return (
      found && {
        isWrapped: found.wrapped ?? false,
        translateToString: (trim: boolean) => (trim ? found.text.trimEnd() : found.text.padEnd(10)),
      }
    );
  };
  return { buffer: { active: { length: rows.length, getLine: line } } } as unknown as Terminal;
}

describe("a line the terminal wrapped", () => {
  const wrapped = terminal([
    { text: "go https:/" },
    { text: "/a.test/pa", wrapped: true },
    { text: "ge now", wrapped: true },
  ]);

  test("is one link from either of its rows", () => {
    const provider = createTerminalLinkProvider(wrapped, { onUrl: () => undefined });
    for (const row of [1, 2, 3]) {
      let links: ILink[] | undefined;
      provider.provideLinks(row, (found) => (links = found));
      expect(links?.map((link) => [link.text, link.range])).toEqual([
        ["https://a.test/page", { start: { x: 4, y: 1 }, end: { x: 2, y: 3 } }],
      ]);
    }
  });

  test("is searched as a whole", () => {
    expect(searchTerminalBuffer(wrapped, "page", false)).toEqual([{ row: 1, col: 8, length: 4 }]);
  });

  test("never reaches the shell with an escape of its own", () => {
    expect(plainPaste("a\u001b[201~\nrm x")).toBe("a[201~\nrm x");
  });
});

test("a program copies text but never learns what was copied", () => {
  expect(osc52Text(`c;${btoa("\u00d0\u00b4a")}`)).toBe("\u0434a");
  expect(osc52Text("c;?")).toBeNull();
  expect(osc52Text("c;not base64!")).toBeNull();
  expect(osc52Text(`c;${"A".repeat(1024 * 1024 + 4)}`)).toBeNull();
});
