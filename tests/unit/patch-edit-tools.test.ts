import { afterEach, describe, expect, test } from "bun:test";
import { chmod, mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createSession } from "../../src/core/session/session";
import type { Event } from "../../src/core/types";
import type { ModelEvent, ModelProvider, ModelRequest } from "../../src/providers/types";
import { PermissionEngine } from "../../src/security/permissions";
import { SandboxPolicy } from "../../src/security/sandbox";
import { parseApplyPatch } from "../../src/tools/apply-patch/parse";
import { runApplyPatch } from "../../src/tools/apply-patch/run";
import { builtinTools } from "../../src/tools/builtin";
import { runEdit } from "../../src/tools/edit/run";
import { ToolRegistry } from "../../src/tools/registry";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { runWrite } from "../../src/tools/write/run";

const dirs: string[] = [];
const disposables: Array<{ dispose(): Promise<void> }> = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-patch-edit-"));
  dirs.push(dir);
  return dir;
}

function toolCtx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_patch_edit",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten/logs"),
    limits,
    reads: new ReadTracker(),
    ...overrides,
  };
}

afterEach(async () => {
  await Promise.all(disposables.splice(0).map((item) => item.dispose().catch(() => undefined)));
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("RL-native apply_patch anchors and matching cascade", () => {
  test("uses inline @@ anchor to target the matching class instead of an earlier duplicate", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "classes.ts");
    const original = [
      "class Alpha {",
      "  value() {",
      "    return 1;",
      "  }",
      "}",
      "",
      "class Beta {",
      "  value() {",
      "    return 1;",
      "  }",
      "}",
      "",
    ].join("\n");
    await writeFile(file, original);
    const reads = new ReadTracker();
    reads.record(file, original);

    const patch = [
      "*** Begin Patch",
      "*** Update File: classes.ts",
      "@@ class Beta {",
      "   value() {",
      "-    return 1;",
      "+    return 2;",
      "   }",
      "*** End Patch",
    ].join("\n");

    const parsed = parseApplyPatch(patch);
    expect(parsed[0]?.hunks[0]?.anchor).toBe("class Beta {");
    const result = await runApplyPatch({ patch }, toolCtx(cwd, { reads }));
    expect(result.ok).toBe(true);
    const updated = await readFile(file, "utf8");
    expect(updated).toContain("class Alpha {\n  value() {\n    return 1;");
    expect(updated).toContain("class Beta {\n  value() {\n    return 2;");
  });

  test("supports stacked inline @@ anchors, unified-diff range headers, and *** End of File", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "nested.py");
    const original = [
      "class First:",
      "    def run(self):",
      "        return 'a'",
      "",
      "class Second:",
      "    def run(self):",
      "        return 'a'",
      "",
      "footer = 1",
      "",
    ].join("\n");
    await writeFile(file, original);
    const reads = new ReadTracker();
    reads.record(file, original);

    const patch = [
      "*** Begin Patch",
      "*** Update File: nested.py",
      "@@ class Second:",
      "@@ -6,2 +6,2 @@ def run(self):",
      "-        return 'a'",
      "+        return 'b'",
      "@@",
      "-footer = 1",
      "+footer = 2",
      "*** End of File",
      "*** End Patch",
    ].join("\n");

    const result = await runApplyPatch({ patch }, toolCtx(cwd, { reads }));
    expect(result.ok).toBe(true);
    const updated = await readFile(file, "utf8");
    expect(updated).toContain("class First:\n    def run(self):\n        return 'a'");
    expect(updated).toContain("class Second:\n    def run(self):\n        return 'b'");
    expect(updated).toContain("footer = 2\n");
  });

  test("aligns a unique uniform indentation shift and trailing whitespace in apply_patch", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "indent.ts");
    const initial = "export function calc() {  \n    const base = 10;\n    return base;\n}\n";
    await writeFile(file, initial);
    const reads = new ReadTracker();
    reads.record(file, initial);

    const patch = [
      "*** Begin Patch",
      "*** Update File: indent.ts",
      "@@",
      "   const base = 10;",
      "-  return base;",
      "+  return base + 5;",
      "*** End Patch",
    ].join("\n");

    const result = await runApplyPatch({ patch }, toolCtx(cwd, { reads }));
    expect(result.ok).toBe(true);
    expect(await readFile(file, "utf8")).toBe(
      "export function calc() {  \n    const base = 10;\n    return base + 5;\n}\n",
    );
  });
});

describe("RL-native edit soft matching cascade", () => {
  test("matches a unique indentation-shifted block and preserves the file's real indentation", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "service.ts");
    const source = [
      "export function compute(x: number) {",
      "    if (x > 0) {",
      "        return x * 2;",
      "    }",
      "    return 0;",
      "}",
      "",
    ].join("\n");
    await writeFile(file, source);
    const reads = new ReadTracker();
    reads.record(file, source);

    const res = await runEdit(
      {
        path: "service.ts",
        oldString: "  if (x > 0) {\n      return x * 2;\n  }",
        newString: "  if (x > 0) {\n      return x * 3;\n  }",
      },
      toolCtx(cwd, { reads }),
    );
    expect(res.ok).toBe(true);
    expect(res.output).toContain("indentation aligned");
    expect(await readFile(file, "utf8")).toContain(
      "    if (x > 0) {\n        return x * 3;\n    }",
    );
  });

  test("refuses an ambiguous indentation-shifted block without modifying the file", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "dup.ts");
    const source =
      "function a() {\n    return computeValue();\n}\nfunction b() {\n    return computeValue();\n}\n";
    await writeFile(file, source);
    const reads = new ReadTracker();
    reads.record(file, source);

    const res = await runEdit(
      {
        path: "dup.ts",
        oldString: "  return computeValue();",
        newString: "  return 0;",
      },
      toolCtx(cwd, { reads }),
    );
    expect(res.ok).toBe(false);
    expect(await readFile(file, "utf8")).toBe(source);
  });

  test("tolerates trailing whitespace and smart punctuation when unique", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "quotes.txt");
    const source = "say \u201Chello\u201D  \nnext line\n";
    await writeFile(file, source);
    const reads = new ReadTracker();
    reads.record(file, source);

    const res = await runEdit(
      { path: "quotes.txt", oldString: 'say "hello"', newString: 'say "world"' },
      toolCtx(cwd, { reads }),
    );
    expect(res.ok).toBe(true);
    expect(await readFile(file, "utf8")).toBe('say "world"  \nnext line\n');
  });
});

describe("dead tool hiding before session start", () => {
  test("omits unconditionally denied tools from provider specs while keeping path-scoped tools and policy enforcement", async () => {
    const cwd = await tempDir();
    const seenToolNames: string[][] = [];
    let turn = 0;
    const provider: ModelProvider = {
      id: "hidden-test",
      model: "m",
      async *stream(request: ModelRequest): AsyncIterable<ModelEvent> {
        turn += 1;
        seenToolNames.push(request.tools.map((tool) => tool.name));
        if (turn === 1) {
          yield {
            type: "tool_call",
            id: "denied-net",
            name: "web_search",
            args: { query: "test" },
          };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        yield { type: "text", delta: "done" };
        yield { type: "done", reason: "end" };
      },
    };
    const permissions = new PermissionEngine({
      rules: [
        { action: "read", policy: "allow" },
        { action: "write", policy: "allow" },
        { action: "write", pathPrefix: "private", policy: "deny" },
        { action: "shell", policy: "allow" },
        { action: "network", policy: "deny" },
        { action: "skill", policy: "deny" },
        { action: "mcp", policy: "deny" },
      ],
    });
    const events: Event[] = [];
    const session = createSession({
      cwd,
      provider,
      providerId: "hidden-test",
      model: "m",
      tools: new ToolRegistry(builtinTools(), { limits }),
      system: "test",
      limits,
      maxOutputTokens: 1000,
      context: { window: 100_000, reserve: 1000 },
      loop: { maxTurns: 4, continuations: 0, parallelTools: true },
      permissions,
      sandbox: new SandboxPolicy({ workspaceRoot: cwd, allowNetwork: false }),
      logDir: (id) => join(cwd, ".flecten", "sessions", id, "logs"),
    });
    disposables.push(session);
    session.subscribe((event) => events.push(event));

    await session.send({ type: "run", prompt: "check tools" });

    expect(seenToolNames[0]).toBeDefined();
    expect(seenToolNames[0]).not.toContain("web_search");
    expect(seenToolNames[0]).not.toContain("web_fetch");
    expect(seenToolNames[0]).toContain("edit");
    expect(seenToolNames[0]).not.toContain("apply_patch");
    expect(seenToolNames[0]).toContain("write");

    const finished = events.find(
      (event) => event.type === "tool.finished" && event.call.id === "denied-net",
    );
    expect(finished?.type === "tool.finished" && finished.result.ok).toBe(false);
    expect(finished?.type === "tool.finished" && finished.result.error).not.toContain(
      "Unknown tool",
    );
    expect(finished?.type === "tool.finished" && finished.result.error).toContain("network");
  });

  test.skipIf(process.platform === "win32")(
    "edit and write preserve executable file permissions",
    async () => {
      const cwd = await tempDir();
      const script = join(cwd, "script.sh");
      await writeFile(script, "#!/bin/sh\necho old\n");
      await chmod(script, 0o755);
      const reads = new ReadTracker();
      const ctx = toolCtx(cwd, { reads });
      reads.record(script, "#!/bin/sh\necho old\n");

      const edited = await runEdit({ path: "script.sh", oldString: "old", newString: "mid" }, ctx);
      expect(edited.ok).toBe(true);
      expect((await stat(script)).mode & 0o777).toBe(0o755);

      const written = await runWrite({ path: "script.sh", content: "#!/bin/sh\necho new\n" }, ctx);
      expect(written.ok).toBe(true);
      expect((await stat(script)).mode & 0o777).toBe(0o755);
    },
  );
});
