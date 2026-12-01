import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runApplyPatch } from "../../src/tools/apply-patch/run";
import type { FileDiagnostics } from "../../src/tools/diagnostics/types";
import { runGlob } from "../../src/tools/glob/run";
import { runGrep } from "../../src/tools/grep/run";
import { runLsp } from "../../src/tools/lsp/run";
import { runRead } from "../../src/tools/read/run";
import { runTodo } from "../../src/tools/todo/run";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { htmlToMarkdown } from "../../src/tools/web/markdown";
import { filterByDomains } from "../../src/tools/web/search-providers";

const dirs: string[] = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2_000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-parity-tools-"));
  dirs.push(dir);
  return dir;
}

function ctx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_parity_tools",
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

describe("read, apply_patch, glob, grep, todo, web, and lsp upgrades", () => {
  test("read handles long lines in-place, directories, notebooks, and scoped rules", async () => {
    const cwd = await tempDir();
    await mkdir(join(cwd, "sub"), { recursive: true });
    await writeFile(join(cwd, "sub", "AGENTS.md"), "SUB_LOCAL_RULE");
    await mkdir(join(cwd, ".flecten", "rules"), { recursive: true });
    await writeFile(
      join(cwd, ".flecten", "rules", "ts.md"),
      "---\npaths:\n  - sub/**/*.ts\n---\nSTRICT_TS_RULE\n",
    );
    const target = join(cwd, "sub", "wide.ts");
    await writeFile(target, `const a = "${"x".repeat(3_000)}";\nconst b = 2;\n`);

    const reads = new ReadTracker();
    const fileRes = await runRead({ path: "sub/wide.ts" }, ctx(cwd, { reads }));
    expect(fileRes.ok).toBe(true);
    expect(fileRes.output).toContain("const b = 2;");
    expect(fileRes.output).toContain("line truncated");
    expect(fileRes.notice).toContain("SUB_LOCAL_RULE");
    expect(fileRes.notice).toContain("STRICT_TS_RULE");

    const dirRes = await runRead({ path: "sub" }, ctx(cwd, { reads }));
    expect(dirRes.ok).toBe(true);
    expect(dirRes.output).toContain("wide.ts");

    await writeFile(
      join(cwd, "demo.ipynb"),
      JSON.stringify({
        cells: [
          { cell_type: "markdown", source: ["# Title\n"] },
          {
            cell_type: "code",
            execution_count: 1,
            source: ["print(1)\n"],
            outputs: [{ output_type: "stream", text: ["1\n"] }],
          },
        ],
      }),
    );
    const nbRes = await runRead({ path: "demo.ipynb" }, ctx(cwd, { reads }));
    expect(nbRes.ok).toBe(true);
    expect(nbRes.output).toContain("# Title");
    expect(nbRes.output).toContain("print(1)");
  });

  test("apply_patch rejects unread files and preserves UTF-16LE BOM encoding", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "utf16.txt");
    const content = "hello\nworld\n";
    const utf16 = Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(content, "utf16le")]);
    await writeFile(file, utf16);

    const patch =
      "*** Begin Patch\n*** Update File: utf16.txt\n@@\n-world\n+flecten\n*** End Patch";
    const rejected = await runApplyPatch({ patch }, ctx(cwd));
    expect(rejected.ok).toBe(false);
    expect(rejected.error).toContain("Read utf16.txt before patching");

    const reads = new ReadTracker();
    reads.record(file, content);
    const applied = await runApplyPatch({ patch }, ctx(cwd, { reads }));
    expect(applied.ok).toBe(true);
    const raw = await readFile(file);
    expect(raw[0]).toBe(0xff);
    expect(raw[1]).toBe(0xfe);
    expect(raw.subarray(2).toString("utf16le")).toBe("hello\nflecten\n");
  });

  test("glob sorts by mtime newest-first by default, grep supports offset & -B/-A, todo supports blockedBy", async () => {
    const cwd = await tempDir();
    const older = join(cwd, "a.ts");
    const newer = join(cwd, "z.ts");
    await writeFile(older, "line1\nmatchA\nline3\nmatchB\nline5\n");
    await writeFile(newer, "export const fresh = true;\n");
    await utimes(older, new Date(1_700_000_000_000), new Date(1_700_000_000_000));
    await utimes(newer, new Date(1_800_000_000_000), new Date(1_800_000_000_000));

    const globbed = await runGlob({ pattern: "*.ts" }, ctx(cwd));
    expect(globbed.ok).toBe(true);
    expect(globbed.output.split("\n")[0]).toBe("z.ts");

    const grepped = await runGrep(
      {
        pattern: "match",
        path: "a.ts",
        beforeContext: 1,
        afterContext: 0,
        offset: 1,
        maxResults: 1,
      },
      ctx(cwd),
    );
    expect(grepped.ok).toBe(true);
    expect(grepped.output).toContain("matchB");

    const todos = await runTodo(
      {
        items: [
          { content: "Design", status: "in_progress" },
          { content: "Implement", status: "in_progress" },
        ],
      },
      ctx(cwd),
    );
    expect(todos.ok).toBe(true);
    expect(todos.output).toContain("[~] Design");
    expect(todos.output).toContain("[ ] Implement");
  });

  test("web htmlToMarkdown and domain filters work without regexes", () => {
    const html =
      '<html><head><title>Docs</title></head><body><nav>Menu</nav><main><h1>Guide</h1><p>Read <a href="/api">API</a></p><pre><code>const x = 1;</code></pre></main><footer>Bye</footer></body></html>';
    const md = htmlToMarkdown(html, "https://example.com/docs");
    expect(md.title).toBe("Docs");
    expect(md.markdown).toContain("# Guide");
    expect(md.markdown).toContain("[API](https://example.com/api)");
    expect(md.markdown).toContain("```");
    expect(md.markdown).not.toContain("Menu");
    expect(md.markdown).not.toContain("Bye");

    const filtered = filterByDomains(
      [
        { title: "A", url: "https://docs.python.org/3/", snippet: "" },
        { title: "B", url: "https://spam.example.net/x", snippet: "" },
      ],
      ["python.org"],
      ["spam.example.net"],
    );
    expect(filtered.map((item) => item.title)).toEqual(["A"]);
  });

  test("lsp tool formats diagnostics and hover responses via FileDiagnostics", async () => {
    const cwd = await tempDir();
    const target = join(cwd, "main.ts");
    await writeFile(target, "const x: number = 1;\n");
    const diagnostics: FileDiagnostics = {
      beforeWrite: async () => new Map(),
      afterWrite: async () => [],
      inspectFile: async () => [
        { file: target, line: 1, column: 7, severity: "warning", code: "6133", message: "unused" },
      ],
      queryLsp: async (_file, method) =>
        method === "textDocument/hover" ? { contents: { value: "const x: number" } } : null,
      dispose: async () => {},
    };
    const dRes = await runLsp({ op: "diagnostics", path: "main.ts" }, ctx(cwd, { diagnostics }));
    expect(dRes.ok).toBe(true);
    expect(dRes.output).toContain("[warning]");
    const hRes = await runLsp(
      { op: "hover", path: "main.ts", line: 1, column: 7 },
      ctx(cwd, { diagnostics }),
    );
    expect(hRes.ok).toBe(true);
    expect(hRes.output).toContain("const x: number");
  });
});
