import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CommandRepeatTracker } from "../../src/core/loop/command-repeat";
import { runLoop } from "../../src/core/loop/loop";
import { createSession } from "../../src/core/session/session";
import type { Event, RunResult } from "../../src/core/types";
import type { ModelEvent, ModelProvider } from "../../src/providers/types";
import { runApplyPatch } from "../../src/tools/apply-patch/run";
import { builtinTools } from "../../src/tools/builtin";
import { LspClient } from "../../src/tools/diagnostics/lsp";
import { DiagnosticsService } from "../../src/tools/diagnostics/service";
import { computeDiagnosticDelta } from "../../src/tools/diagnostics/types";
import { runEdit } from "../../src/tools/edit/run";
import { ToolRegistry } from "../../src/tools/registry";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { runWrite } from "../../src/tools/write/run";
import { removeFolder } from "../helpers/remove-folder";

const dirs: string[] = [];
const disposables: Array<{ dispose(): Promise<void> }> = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-diag-repeat-"));
  dirs.push(dir);
  return dir;
}

function toolCtx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_diag_repeat",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten/logs"),
    limits,
    reads: new ReadTracker(),
    ...overrides,
  };
}

/**
 * The Python checker gives the interpreter 1.5 seconds. A cold interpreter on a Windows
 * runner can take longer, and the checker then reports nothing. The test starts the
 * interpreter once, so the runs it asserts on find it warm.
 */
async function warmPython(): Promise<void> {
  const python = Bun.which("python3") ?? Bun.which("python");
  if (!python) return;
  const child = Bun.spawn([python, "-c", "import ast, json, sys"], {
    stdout: "ignore",
    stderr: "ignore",
  });
  await child.exited;
}

afterEach(async () => {
  await Promise.all(disposables.splice(0).map((item) => item.dispose().catch(() => undefined)));
  await Promise.all(dirs.splice(0).map(removeFolder));
});

describe("delta diagnostics after file mutations", () => {
  test("computeDiagnosticDelta ignores line shifts for pre-existing errors and surfaces only newly introduced errors", () => {
    const before = [
      { file: "a.ts", line: 10, column: 1, code: "TS2304", message: "Cannot find name 'old'." },
    ];
    const after = [
      { file: "a.ts", line: 14, column: 1, code: "TS2304", message: "Cannot find name 'old'." },
      { file: "a.ts", line: 5, column: 3, code: "TS2304", message: "Cannot find name 'brandNew'." },
    ];
    const delta = computeDiagnosticDelta(before, after);
    expect(delta).toHaveLength(1);
    expect(delta[0]?.message).toContain("brandNew");
  });

  test("attaches newly introduced syntax diagnostics to edit, write, and apply_patch results without reporting shifted pre-existing errors", async () => {
    const cwd = await tempDir();
    const diagnostics = new DiagnosticsService(cwd, { enableServers: false });
    disposables.push(diagnostics);
    const reads = new ReadTracker();

    const tsFile = join(cwd, "broken.ts");
    const validTs = "export const ok = 1;\nexport const two = 2;\n";
    await writeFile(tsFile, validTs);
    reads.record(tsFile, validTs);

    const edited = await runEdit(
      { path: "broken.ts", oldString: "export const two = 2;", newString: "export const two = ;" },
      toolCtx(cwd, { reads, diagnostics }),
    );
    expect(edited.ok).toBe(true);
    expect(edited.output).toContain("New diagnostics in broken.ts");

    const shifted = await runEdit(
      {
        path: "broken.ts",
        oldString: "export const ok = 1;",
        newString: "// comment\nexport const ok = 1;",
      },
      toolCtx(cwd, { reads, diagnostics }),
    );
    expect(shifted.ok).toBe(true);
    expect(shifted.output).not.toContain("New diagnostics");

    const badJson = await runWrite(
      { path: "config.json", content: '{ "broken": ' },
      toolCtx(cwd, { reads, diagnostics }),
    );
    expect(badJson.ok).toBe(true);
    expect(badJson.output).toContain("New diagnostics in config.json");

    const pyFile = join(cwd, "app.py");
    const pyOriginal = "def ok():\n    return 1\n";
    await writeFile(pyFile, pyOriginal);
    reads.record(pyFile, pyOriginal);
    await warmPython();
    const patched = await runApplyPatch(
      {
        patch: [
          "*** Begin Patch",
          "*** Update File: app.py",
          "@@",
          "-def ok():",
          "+def ok(:",
          "     return 1",
          "*** End Patch",
        ].join("\n"),
      },
      toolCtx(cwd, { reads, diagnostics }),
    );
    expect(patched.ok).toBe(true);
    expect(patched.output).toContain("New diagnostics in app.py");
  });

  test("LspClient speaks Content-Length JSON-RPC and filters publishDiagnostics to severity 1 errors", async () => {
    const cwd = await tempDir();
    const serverScript = join(cwd, "mock-lsp.ts");
    await writeFile(
      serverScript,
      [
        'await Bun.write("pid", String(process.pid));',
        "let buf = Buffer.alloc(0);",
        "function send(msg: unknown) {",
        '  const body = JSON.stringify({ jsonrpc: "2.0", ...(msg as Record<string, unknown>) });',
        '  process.stdout.write(["Content-Length: ", Buffer.byteLength(body, "utf8"), "\\r\\n\\r\\n", body].join(""));',
        "}",
        'process.stdin.on("data", (chunk: Buffer) => {',
        "  buf = Buffer.concat([buf, chunk]);",
        "  while (true) {",
        '    const end = buf.indexOf("\\r\\n\\r\\n");',
        "    if (end < 0) return;",
        '    const header = buf.subarray(0, end).toString("utf8");',
        '    const line = header.split("\\r\\n").find((l) => l.toLowerCase().startsWith("content-length:"));',
        '    const len = Number.parseInt((line ?? "").split(":")[1] ?? "0", 10);',
        "    if (buf.length < end + 4 + len) return;",
        '    const msg = JSON.parse(buf.subarray(end + 4, end + 4 + len).toString("utf8"));',
        "    buf = buf.subarray(end + 4 + len);",
        '    if (msg.method === "initialize") send({ id: msg.id, result: { capabilities: {} } });',
        '    if (msg.method === "textDocument/didOpen" || msg.method === "textDocument/didChange") {',
        "      const uri = msg.params.textDocument.uri;",
        '      send({ method: "textDocument/publishDiagnostics", params: { uri, diagnostics: [',
        '        { range: { start: { line: 2, character: 4 } }, severity: 2, code: "W1", message: "ignore warning" },',
        '        { range: { start: { line: 4, character: 1 } }, severity: 1, code: "E1", message: "real type error" }',
        "      ] } });",
        "    }",
        "  }",
        "});",
      ].join("\n"),
    );

    const client = new LspClient(cwd, {
      id: "mock",
      languageId: "python",
      cmd: [process.execPath, serverScript],
    });
    disposables.push(client);
    const target = join(cwd, "sample.py");
    await writeFile(target, "x = 1\n");

    const items = await client.check(target, "x = 1\n");
    expect(items).toEqual([
      {
        file: target,
        line: 5,
        column: 2,
        severity: "error",
        code: "E1",
        source: "mock",
        message: "real type error",
      },
    ]);
    const pid = (await readFile(join(cwd, "pid"), "utf8")).trim();
    await client.dispose();
    expect(() => process.kill(Number(pid), 0)).toThrow();
  });

  test("createSession wires delta diagnostics end-to-end into file edits", async () => {
    const cwd = await tempDir();
    await writeFile(join(cwd, "bad.json"), '{"a": 1}\n');
    let turn = 0;
    const provider: ModelProvider = {
      id: "diag-session",
      model: "m",
      async *stream(): AsyncIterable<ModelEvent> {
        turn += 1;
        if (turn === 1) {
          yield { type: "tool_call", id: "r1", name: "read", args: { path: "bad.json" } };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        if (turn === 2) {
          yield {
            type: "tool_call",
            id: "e1",
            name: "edit",
            args: { path: "bad.json", oldString: '{"a": 1}', newString: '{"a": ' },
          };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        yield { type: "text", delta: "saw diagnostics" };
        yield { type: "done", reason: "end" };
      },
    };
    const events: Event[] = [];
    const session = createSession({
      cwd,
      provider,
      providerId: "diag-session",
      model: "m",
      tools: new ToolRegistry(builtinTools(), { limits }),
      system: "test",
      limits,
      maxOutputTokens: 1000,
      context: { window: 100_000, reserve: 1000 },
      loop: { maxTurns: 8, continuations: 0, parallelTools: false },
      logDir: (id) => join(cwd, ".flecten", "sessions", id, "logs"),
    });
    disposables.push(session);
    session.subscribe((event) => events.push(event));

    const res = (await session.send({ type: "run", prompt: "edit json" })) as RunResult;
    expect(res.stopReason).toBe("end");
    const editDone = events.find(
      (event) => event.type === "tool.finished" && event.call.id === "e1",
    );
    expect(editDone?.type === "tool.finished" && editDone.result.output).toContain(
      "New diagnostics in bad.json",
    );
  });
});

describe("repeated failing command detector", () => {
  test("emits a trailing notice on 3+ consecutive failures of the same command and exit code, and resets on change or success", () => {
    const tracker = new CommandRepeatTracker();
    const fail1 = { id: "1", name: "bash", args: { command: "bun test" } };
    const err1 = { ok: false, output: "fail", error: "exit 1", data: { exitCode: 1 } };

    expect(tracker.observe(fail1, err1)).toBeUndefined();
    expect(
      tracker.observe({ id: "r", name: "read", args: { path: "a.ts" } }, { ok: true, output: "" }),
    ).toBeUndefined();
    expect(tracker.observe(fail1, err1)).toBeUndefined();
    const third = tracker.observe(fail1, err1);
    expect(third?.count).toBe(3);
    expect(third?.exitCode).toBe(1);
    expect(third?.notice).toContain("3 consecutive times");
    expect(third?.notice).toContain("exit code 1");

    const fourth = tracker.observe(fail1, err1);
    expect(fourth?.count).toBe(4);

    expect(
      tracker.observe(fail1, { ok: false, output: "", error: "exit 2", data: { exitCode: 2 } }),
    ).toBeUndefined();
    expect(
      tracker.observe(fail1, { ok: true, output: "ok", data: { exitCode: 0 } }),
    ).toBeUndefined();
    expect(tracker.observe(fail1, err1)).toBeUndefined();
  });

  test("delivers the repeat notice inside the trailing tool message during runLoop without mutating earlier messages", async () => {
    const cwd = await tempDir();
    let turn = 0;
    const provider: ModelProvider = {
      id: "repeat-loop",
      model: "m",
      async *stream(): AsyncIterable<ModelEvent> {
        turn += 1;
        if (turn <= 3) {
          yield {
            type: "tool_call",
            id: `c${turn}`,
            name: "bash",
            args: { command: "exit 7" },
          };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        yield { type: "text", delta: "stopped retrying" };
        yield { type: "done", reason: "end" };
      },
    };
    const result = await runLoop("run checks", {
      provider,
      tools: new ToolRegistry(builtinTools(), { limits }),
      system: "test",
      signal: new AbortController().signal,
      emit: () => undefined,
      maxTurns: 5,
      maxTokens: 500,
      contextWindow: 100_000,
      reserveTokens: 1000,
      continuations: 0,
      parallelTools: false,
      toolContext: {
        sessionId: "s_repeat",
        cwd,
        logDir: join(cwd, ".flecten/logs"),
        limits,
        reads: new ReadTracker(),
      },
    });
    const toolMessages = result.messages.filter((msg) => msg.role === "tool");
    expect(toolMessages).toHaveLength(3);
    expect(toolMessages[0]?.content).not.toContain("Repeated command failure");
    expect(toolMessages[1]?.content).not.toContain("Repeated command failure");
    expect(toolMessages[2]?.content).toContain("Repeated command failure");
    expect(toolMessages[2]?.content).toContain("exit code 7");
  });
});
