import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { parseCliArgs } from "../../src/cli/index";
import { parseCriticResponse, runDiffCritic } from "../../src/core/loop/diff-critic";
import {
  recordProviderContextTokens,
  restoreProviderContextTokens,
  snapshotProviderContextTokens,
} from "../../src/core/loop/prefix-guard";
import { ShadowVerifier } from "../../src/core/loop/shadow-verify";
import { executeCalls } from "../../src/core/loop/tools";
import { buildZeroStepPreflight } from "../../src/core/preflight";
import { clearCalibratedProfileCache } from "../../src/core/session/calibrated-profiles";
import type { Message, ToolResult } from "../../src/core/types";
import type { ModelEvent, ModelProvider } from "../../src/providers/types";
import { builtinTools } from "../../src/tools/builtin";
import { DiagnosticsService } from "../../src/tools/diagnostics/service";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
const prevStateDir = process.env.FLECTEN_STATE_DIR;
const prevBenchmark = process.env.FLECTEN_BENCHMARK;
const prevArchetype = process.env.FLECTEN_ARCHETYPE;

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2_000,
};

async function makeTempDir(prefix = "flecten-v025-"): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
}

afterEach(async () => {
  if (prevStateDir === undefined) delete process.env.FLECTEN_STATE_DIR;
  else process.env.FLECTEN_STATE_DIR = prevStateDir;
  if (prevBenchmark === undefined) delete process.env.FLECTEN_BENCHMARK;
  else process.env.FLECTEN_BENCHMARK = prevBenchmark;
  if (prevArchetype === undefined) delete process.env.FLECTEN_ARCHETYPE;
  else process.env.FLECTEN_ARCHETYPE = prevArchetype;
  clearCalibratedProfileCache();
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("v0.2.5 batch_exec Code Mode v2", () => {
  test("supports shorthands, write/bash/callTool/mapLimit, edited tracking, and blocks recursion", async () => {
    const cwd = await makeTempDir("flecten-batch-v2-");
    await writeFile(join(cwd, "a.txt"), "alpha=1\n");
    await writeFile(join(cwd, "b.txt"), "beta=2\n");

    const pingTool = defineTool({
      name: "demo_ping",
      description: "Echo input",
      source: "module",
      schema: z.object({ msg: z.string() }),
      execute: async (args) => ({ ok: true, output: `pong:${args.msg}` }),
    });
    const tools = new ToolRegistry([...builtinTools(), pingTool], { limits });
    const reads = new ReadTracker();
    const signal = new AbortController().signal;
    const results: ToolResult[] = [];

    await executeCalls(
      [
        {
          id: "call_batch_v2",
          name: "batch_exec",
          args: {
            code: `
              const files = await mapLimit(["a.txt", "b.txt"], 2, (p) => read(p));
              await edit("a.txt", "alpha=1", "alpha=10");
              await write("c.txt", "gamma=3\\n");
              const shell = await bash("echo batch-ok");
              const dyn = await callTool("demo_ping", { msg: "hi" });
              let blocked = "";
              try {
                await callTool("batch_exec", { code: "return 1" });
              } catch (err) {
                blocked = String(err.message || err);
              }
              return {
                count: files.length,
                shell: shell.output.trim(),
                dyn: dyn.output,
                blocked,
              };
            `,
          },
        },
      ],
      {
        tools,
        toolContext: {
          sessionId: "s_batch_v2",
          cwd,
          logDir: join(cwd, ".flecten", "logs"),
          scratchDir: join(cwd, ".flecten-scratch", "s_batch_v2"),
          limits,
          reads,
        },
        signal,
        parallelTools: true,
      },
      () => {},
      results,
    );

    const res = results[0];
    expect(res?.ok).toBe(true);
    const data = res?.data as { edited: string[]; value: Record<string, unknown> };
    expect(data.edited).toContain("a.txt");
    expect(data.edited).toContain("c.txt");
    expect(data.value.count).toBe(2);
    expect(String(data.value.shell)).toContain("batch-ok");
    expect(data.value.dyn).toBe("pong:hi");
    expect(String(data.value.blocked)).toContain("cannot be called recursively");
    expect(await readFile(join(cwd, "a.txt"), "utf8")).toBe("alpha=10\n");
    expect(await readFile(join(cwd, "c.txt"), "utf8")).toBe("gamma=3\n");
  });

  test("maps runtime exceptions to 1-based user snippet line numbers and reports partial edits", async () => {
    const cwd = await makeTempDir("flecten-batch-err-");
    const tools = new ToolRegistry(builtinTools(), { limits });
    const reads = new ReadTracker();
    const signal = new AbortController().signal;
    const results: ToolResult[] = [];

    await executeCalls(
      [
        {
          id: "call_batch_err",
          name: "batch_exec",
          args: {
            code: [
              'await write("partial.txt", "saved\\n");',
              "const ok = 1;",
              'throw new Error("boom-here");',
            ].join("\n"),
          },
        },
      ],
      {
        tools,
        toolContext: {
          sessionId: "s_batch_err",
          cwd,
          logDir: join(cwd, ".flecten", "logs"),
          scratchDir: join(cwd, ".flecten-scratch", "s_batch_err"),
          limits,
          reads,
        },
        signal,
        parallelTools: true,
      },
      () => {},
      results,
    );

    const res = results[0];
    expect(res?.ok).toBe(false);
    expect(res?.error).toContain("snippet line 3");
    expect(res?.error).toContain("boom-here");
    expect(res?.error).toContain("partial.txt");
  });
});

describe("v0.2.5 preflight, calibration snapshot, async LSP, shadow verify, diff critic", () => {
  test("buildZeroStepPreflight detects test commands, preloads mentioned files, and populates ReadTracker", async () => {
    const cwd = await makeTempDir();
    await mkdir(join(cwd, "src"), { recursive: true });
    await writeFile(
      join(cwd, "package.json"),
      JSON.stringify({ scripts: { test: "bun test", lint: "biome check ." } }),
    );
    const target = join(cwd, "src", "math.ts");
    await writeFile(target, "export function add(a: number, b: number) { return a + b; }\n");
    const reads = new ReadTracker();

    const bundle = await buildZeroStepPreflight(
      cwd,
      "Fix rounding bug in src/math.ts add function",
      reads,
    );
    expect(bundle).toBeDefined();
    expect(bundle?.detectedCheckCommand).toBe("bun test");
    expect(bundle?.preloadedFiles).toContain("src/math.ts");
    expect(bundle?.text).toContain("export function add");
    expect(reads.wasRead(target)).toBe(true);
  });

  test("token calibration snapshot/restore round-trips across message arrays", () => {
    const original: Message[] = [{ role: "user", content: "hello" }];
    recordProviderContextTokens(original, 12_345, original.length);
    const snap = snapshotProviderContextTokens(original);
    expect(snap).toEqual({ atCount: 1, tokens: 12_345 });

    const restored: Message[] = [{ role: "user", content: "hello" }];
    restoreProviderContextTokens(restored, snap);
    expect(snapshotProviderContextTokens(restored)).toEqual({ atCount: 1, tokens: 12_345 });
  });

  test("DiagnosticsService defaults to non-blocking fast checks and exposes drainPendingDiagnostics", async () => {
    const cwd = await makeTempDir();
    const service = new DiagnosticsService(cwd, { enableServers: false, asyncLsp: true });
    try {
      expect(service.drainPendingDiagnostics()).toEqual([]);
      const bad = join(cwd, "bad.json");
      await writeFile(bad, '{"ok": true}\n');
      const before = await service.beforeWrite([bad]);
      await writeFile(bad, '{"ok": ');
      const delta = await service.afterWrite([bad], before);
      expect(delta.length).toBeGreaterThan(0);
    } finally {
      await service.dispose();
    }
  });

  test("ShadowVerifier caches matching check results for the active mutation epoch and invalidates on next mutation", async () => {
    const cwd = await makeTempDir();
    const controller = new AbortController();
    const verifier = new ShadowVerifier({
      cwd,
      command: "echo shadow-ok",
      signal: controller.signal,
    });
    try {
      verifier.onMutation();
      const hit = await verifier.tryConsume("echo   shadow-ok");
      expect(hit?.ok).toBe(true);
      expect(hit?.output).toContain("shadow-ok");
      expect(await verifier.tryConsume("echo shadow-ok")).toBeUndefined();
    } finally {
      verifier.dispose();
    }
  });

  test("runDiffCritic parses PASS/FAIL verdicts and skips trivial verified single-file diffs", async () => {
    expect(
      parseCriticResponse(
        '```json\n{"verdict":"FAIL","summary":"Missing null guard","issues":[{"location":"src/a.ts:12","detail":"throws on undefined"}]}\n```',
      ),
    ).toEqual({
      verdict: "FAIL",
      summary: "Missing null guard",
      issues: [{ location: "src/a.ts:12", detail: "throws on undefined" }],
    });

    let calls = 0;
    const provider: ModelProvider = {
      id: "critic-stub",
      model: "m",
      async *stream(): AsyncIterable<ModelEvent> {
        calls += 1;
        yield {
          type: "text",
          delta: JSON.stringify({
            verdict: "FAIL",
            summary: "Edge case missed",
            issues: [{ location: "src/x.ts:5", detail: "zero input returns NaN" }],
          }),
        };
        yield { type: "done", reason: "end" };
      },
    };

    const skipped = await runDiffCritic({
      provider,
      taskPrompt: "Tiny fix",
      diff: { diff: "diff --git a/a.ts b/a.ts\n+const x = 1;\n", filesChanged: 1, linesChanged: 1 },
      lastCheckPassed: true,
      signal: new AbortController().signal,
    });
    expect(skipped.skipped).toBe(true);
    expect(calls).toBe(0);

    const reviewed = await runDiffCritic({
      provider,
      taskPrompt: "Implement parser",
      diff: {
        diff: "diff --git a/src/x.ts b/src/x.ts\n".repeat(1) + "+line\n".repeat(15),
        filesChanged: 1,
        linesChanged: 15,
      },
      lastCheckPassed: false,
      signal: new AbortController().signal,
    });
    expect(calls).toBe(1);
    expect(reviewed.verdict).toBe("FAIL");
    expect(reviewed.issues[0]?.location).toBe("src/x.ts:5");
  });

  test("CLI parses --no-critic and --archetype flags", () => {
    const opts = parseCliArgs([
      "-p",
      "Solve",
      "--benchmark",
      "--no-critic",
      "--archetype",
      "frontier-minimal",
    ]);
    expect(opts.benchmark).toBe(true);
    expect(opts.noCritic).toBe(true);
    expect(opts.archetype).toBe("frontier-minimal");
  });
});
