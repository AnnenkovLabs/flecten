import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { z } from "zod";
import { strictSchema } from "../../src/providers/schema";
import { runSandboxed } from "../../src/security/os-sandbox";
import {
  foldCommandOutput,
  isErrorSignalLine,
  isPassingTestLine,
  smartExcerptCommandOutput,
} from "../../src/terminal/output-fold";
import { cleanTerminalStreamText } from "../../src/terminal/report";
import { builtinTools } from "../../src/tools/builtin";
import { hasAvailableLanguageServer } from "../../src/tools/diagnostics/availability";
import { DiagnosticsService } from "../../src/tools/diagnostics/service";
import { doneWithoutMemoryParametersSchema } from "../../src/tools/done/schema";
import { writeToolLog } from "../../src/tools/logs";

const dirs: string[] = [];

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-fold-lsp-"));
  dirs.push(dir);
  return dir;
}

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("stdout/stderr folding and smart excerpts", () => {
  test("detects passing test lines and error signal lines without regexes", () => {
    expect(isPassingTestLine("✓ renders button")).toBe(true);
    expect(isPassingTestLine("✔ all checks")).toBe(true);
    expect(isPassingTestLine("PASS tests/a.test.ts")).toBe(true);
    expect(isPassingTestLine("ok 1 - works")).toBe(true);
    expect(isPassingTestLine("[PASS] case 1")).toBe(true);
    expect(isPassingTestLine("(pass) test one [1ms]")).toBe(true);
    expect(isPassingTestLine("test parse_ok ... ok")).toBe(true);
    expect(isPassingTestLine("passed 4 tests")).toBe(true);
    expect(isPassingTestLine("ok foo FAIL")).toBe(false);

    for (const sample of [
      "FAIL src/a.test.ts",
      "FAILED tests/test_mod.py::test_x",
      "ERROR: build failed",
      "Error: boom",
      "AssertionError: expected 1 to equal 2",
      "Traceback (most recent call last):",
      "panic: runtime error",
      "error[E0308]: mismatched types",
      "src/a.ts:1:2 - error TS2322: bad type",
      "✖ failed test",
      "✗ failed test",
      "NullPointerException: null",
      "SyntaxError: Unexpected token",
      "TypeError: undefined is not a function",
      "ReferenceError: x is not defined",
      "FATAL: crash",
      "fatal: not a git repository",
    ]) {
      expect(isErrorSignalLine(sample)).toBe(true);
    }
    expect(isErrorSignalLine("✓ handles TypeError cleanly")).toBe(false);
  });

  test("foldCommandOutput collapses >=4 passing lines on failure or >80 lines and collapses >=3 blanks", () => {
    const shortPassing = Array.from({ length: 5 }, (_, i) => `✓ test ${i}`).join("\n");
    expect(foldCommandOutput(shortPassing, 0)).toBe(shortPassing);

    const longPassing = Array.from({ length: 85 }, (_, i) => `✓ test ${i}`).join("\n");
    const foldedLong = foldCommandOutput(longPassing, 0);
    expect(foldedLong).toContain("... [85 passing test lines omitted] ...");

    const failRun = ["✓ p1", "✓ p2", "✓ p3", "✓ p4", "FAIL broken", "✓ p5", "✓ p6", "✓ p7"].join(
      "\n",
    );
    const foldedFail = foldCommandOutput(failRun, 1);
    expect(foldedFail).toContain("... [4 passing test lines omitted] ...");
    expect(foldedFail).toContain("FAIL broken");
    expect(foldedFail).toContain("✓ p5");
    expect(foldedFail).toContain("✓ p7");

    const blanks = ["a", "", "", "", "", "b", "", "", "c"].join("\n");
    expect(foldCommandOutput(blanks, 0)).toBe(["a", "", "b", "", "", "c"].join("\n"));

    const cleaned = cleanTerminalStreamText(blanks, 0);
    expect(cleaned).toBe(["a", "", "b", "", "", "c"].join("\n"));
  });

  test("smartExcerptCommandOutput preserves head, middle error windows, and tail within strict budgets", () => {
    const lines: string[] = [];
    for (let i = 0; i < 400; i += 1) {
      if (i === 150) {
        lines.push("context before error 1", "context before error 2", "context before error 3");
        lines.push("src/main.ts:150:1 - error TS2345: Argument mismatch");
        lines.push("context after error 1", "context after error 2", "context after error 3");
      } else {
        lines.push(`log line ${i}: ${"a".repeat(60)}`);
      }
    }
    const text = lines.join("\n");
    const excerpt = smartExcerptCommandOutput(text, 4000, 80);
    expect(excerpt.truncated).toBe(true);
    expect(Buffer.byteLength(excerpt.text, "utf8")).toBeLessThanOrEqual(4000);
    expect(excerpt.text.split("\n").length).toBeLessThanOrEqual(80);
    expect(excerpt.text).toContain("log line 0:");
    expect(excerpt.text).toContain("error TS2345: Argument mismatch");
    expect(excerpt.text).toContain("context before error 1");
    expect(excerpt.text).toContain("context after error 3");
    expect(excerpt.text).toContain("log line 399:");
    expect(excerpt.text).toContain("lines omitted");

    const singleLine = "z".repeat(2000);
    const tiny = smartExcerptCommandOutput(singleLine, 200, 50);
    expect(tiny.truncated).toBe(true);
    expect(Buffer.byteLength(tiny.text, "utf8")).toBeLessThanOrEqual(200);
  });

  test("writeToolLog uses 16KB compact cap at default 50KB limits and honors smaller custom limits", async () => {
    const cwd = await tempDir();
    const logDir = join(cwd, "logs");
    const big = Array.from({ length: 700 }, (_, i) => `line ${i}: ${"b".repeat(35)}`).join("\n");

    const compact = await writeToolLog({
      toolName: "bash",
      callId: "c1",
      text: big,
      logDir,
      limits: {
        maxOutputBytes: 50_000,
        maxOutputLines: 2000,
        bashTimeoutMs: 10_000,
        readLimitLines: 2000,
      },
    });
    expect(compact.truncated).toBe(true);
    expect(Buffer.byteLength(compact.excerpt, "utf8")).toBeLessThanOrEqual(16_000);
    expect(compact.excerpt).toContain("[full output:");
    expect(compact.excerpt).toContain("700 lines]");

    const custom = await writeToolLog({
      toolName: "bash",
      callId: "c2",
      text: "x".repeat(2000),
      logDir,
      limits: {
        maxOutputBytes: 200,
        maxOutputLines: 2000,
        bashTimeoutMs: 10_000,
        readLimitLines: 2000,
      },
    });
    expect(custom.truncated).toBe(true);
    expect(Buffer.byteLength(custom.excerpt, "utf8")).toBeLessThanOrEqual(200);
  });
});

describe("os-sandbox head and rolling tail preservation", () => {
  test("preserves both 1 MiB head and 1 MiB tail when sandbox output exceeds 2 MiB", async () => {
    const root = await tempDir();
    const script = join(root, "emit-big.ts");
    const bin = join(root, process.platform === "win32" ? "emit-big.exe" : "emit-big");
    await writeFile(
      script,
      [
        'await Bun.write(Bun.stdout, "EARLY_HEAD_MARKER\\n" + "x".repeat(2_800_000) + "\\nLATE_TAIL_MARKER\\n");',
        "process.exit(0);",
      ].join("\n"),
    );
    await Bun.build({ entrypoints: [script], compile: { outfile: bin } });
    const result = await runSandboxed({
      workspaceRoot: root,
      cwd: root,
      allowNetwork: false,
      command: "ignored",
      args: [],
      detection: { kind: "bubblewrap", command: bin, reason: "test" },
      timeoutMs: 10_000,
    });
    expect(result.exitCode).toBe(0);
    expect(result.output).toContain("EARLY_HEAD_MARKER");
    expect(result.output).toContain("LATE_TAIL_MARKER");
    expect(result.output).toContain("middle output omitted; tail preserved below");
    expect(result.output).toEndWith("[output truncated]");
    expect(Buffer.byteLength(result.output, "utf8")).toBeLessThan(2 * 1024 * 1024 + 100);
  }, 30_000);
});

describe("dynamic LSP availability detection", () => {
  test("returns false when disabled, empty, or missing matching server binaries", async () => {
    const cwd = await tempDir();
    expect(hasAvailableLanguageServer(cwd, true)).toBe(false);

    await writeFile(join(cwd, "README.md"), "# docs\n");
    expect(hasAvailableLanguageServer(cwd, true, { which: () => "/usr/bin/gopls" })).toBe(false);

    await mkdir(join(cwd, "src"), { recursive: true });
    await writeFile(join(cwd, "src", "app.py"), "x = 1\n");
    expect(
      hasAvailableLanguageServer(cwd, false, { which: () => "/usr/bin/pyright-langserver" }),
    ).toBe(false);
    expect(hasAvailableLanguageServer(cwd, true, { which: () => null })).toBe(false);
    expect(
      hasAvailableLanguageServer(cwd, true, {
        which: (bin) => (bin === "pyright-langserver" ? "/usr/bin/pyright-langserver" : null),
      }),
    ).toBe(true);
  });

  test("checks marker files for Go/Rust/TS and supports C++ header extensions", async () => {
    const goDir = await tempDir();
    await writeFile(join(goDir, "main.go"), "package main\n");
    expect(
      hasAvailableLanguageServer(goDir, true, {
        which: (bin) => (bin === "gopls" ? "/usr/bin/gopls" : null),
      }),
    ).toBe(false);
    await writeFile(join(goDir, "go.mod"), "module example\n");
    expect(
      hasAvailableLanguageServer(goDir, true, {
        which: (bin) => (bin === "gopls" ? "/usr/bin/gopls" : null),
      }),
    ).toBe(true);

    const tsDir = await tempDir();
    await mkdir(join(tsDir, "node_modules", "typescript", "lib"), { recursive: true });
    await writeFile(join(tsDir, "tsconfig.json"), "{}");
    await writeFile(join(tsDir, "node_modules", "typescript", "lib", "tsserver.js"), "");
    await writeFile(join(tsDir, "index.ts"), "export const x = 1;\n");
    expect(
      hasAvailableLanguageServer(tsDir, true, {
        which: (bin) => (bin === "bun" ? "/usr/bin/bun" : null),
      }),
    ).toBe(true);

    const cppDir = await tempDir();
    await writeFile(join(cppDir, "header.hh"), "struct A {};\n");
    expect(
      hasAvailableLanguageServer(cppDir, true, {
        which: (bin) => (bin === "clangd" ? "/usr/bin/clangd" : null),
      }),
    ).toBe(true);

    const svc = new DiagnosticsService(cppDir, { enableServers: false });
    expect(svc.hasLanguageServer()).toBe(false);
    await svc.dispose();
  });
});

describe("compressed tool schemas and policy invariants", () => {
  test("exports doneWithoutMemoryParametersSchema and preserves strict-mode compatibility and why", () => {
    const tools = builtinTools();
    const byName = new Map(tools.map((t) => [t.name, t]));
    expect(byName.get("write")?.parameters?.properties).toHaveProperty("why");
    expect(byName.get("write")?.description).not.toContain("apply_patch");
    expect(byName.get("edit")?.description).not.toContain("apply_patch");

    for (const name of ["memory", "done", "jobs", "edit", "write"]) {
      const tool = byName.get(name);
      expect(tool).toBeDefined();
      expect(strictSchema(tool!.parameters).strict).toBe(true);
    }

    const { $schema: _s, ...doneNoMem } = z.toJSONSchema(doneWithoutMemoryParametersSchema);
    expect(doneNoMem.properties).not.toHaveProperty("memoryCandidates");
    expect(strictSchema(doneNoMem).strict).toBe(true);
  });

  test("context prompt includes rewind and all page ops without em dashes", async () => {
    const text = await readFile(
      resolve(import.meta.dir, "../../prompts/tool-description-context.md"),
      "utf8",
    );
    for (const op of [
      "begin",
      "complete",
      "compact",
      "rewind",
      "block",
      "list",
      "read",
      "search",
    ]) {
      expect(text).toContain(op);
    }
    expect(text).not.toContain("\u2014");
  });
});
