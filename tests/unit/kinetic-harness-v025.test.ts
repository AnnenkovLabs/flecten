import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { parseCalibrateArgs, runCalibrateCli } from "../../src/cli/calibrate";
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
import { buildPrompt } from "../../src/core/prompt";
import { hiddenToolSpecs, sessionToolsForRun } from "../../src/core/session/available-tools";
import {
  clearCalibratedProfileCache,
  loadCalibratedProfile,
  saveCalibratedProfile,
} from "../../src/core/session/calibrated-profiles";
import { compileModelProfile } from "../../src/core/session/model-profile";
import type { Message, ToolResult } from "../../src/core/types";
import type { ModelEvent, ModelProvider } from "../../src/providers/types";
import { TerminalManager } from "../../src/terminal/manager";
import { runBashTool } from "../../src/tools/bash/run";
import { buildBatchExecEnv } from "../../src/tools/batch-exec/sandbox";
import { builtinTools } from "../../src/tools/builtin";
import { DiagnosticsService } from "../../src/tools/diagnostics/service";
import { runRead } from "../../src/tools/read/run";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { renderMarkdown } from "../../ui/src/lib/markdown/render";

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

describe("v0.2.5 three-archetype compiler and calibrated profiles", () => {
  test("classifies frontier, open-weight, and small models with cache-safe reasoningSandwich:false", () => {
    const gpt6 = compileModelProfile("gpt-6-astra", "openai");
    expect(gpt6.archetype).toBe("frontier-minimal");
    expect(gpt6.editFormat).toBe("apply_patch");
    expect(gpt6.reasoningSandwich).toBe(false);

    const opus5 = compileModelProfile("claude-opus-5", "anthropic");
    expect(opus5.archetype).toBe("frontier-minimal");
    expect(opus5.editFormat).toBe("edit");
    expect(opus5.reasoningSandwich).toBe(false);

    const deepseek = compileModelProfile("deepseek-v3.2", "deepseek");
    expect(deepseek.family).toBe("deepseek");
    expect(deepseek.editFormat).toBe("edit");

    const glm = compileModelProfile("glm-5.3", "zhipu");
    expect(glm.family).toBe("glm-kimi");
    expect(glm.editFormat).toBe("hashline");
    expect(glm.pythonEditFormat).toBe("edit");

    const smallLocal = compileModelProfile("qwen3-32b", "ollama");
    expect(smallLocal.archetype).toBe("guided-small");
  });

  test("persists and reloads calibrated profiles via flecten calibrate", async () => {
    const stateDir = await makeTempDir("flecten-cal-");
    process.env.FLECTEN_STATE_DIR = stateDir;
    clearCalibratedProfileCache();

    const parsed = parseCalibrateArgs([
      "openrouter/custom-model-x",
      "--archetype",
      "frontier-minimal",
      "--edit-format",
      "apply_patch",
      "--state-dir",
      stateDir,
    ]);
    expect(parsed.provider).toBe("openrouter");
    expect(parsed.model).toBe("custom-model-x");

    const code = runCalibrateCli([
      "openrouter/custom-model-x",
      "--archetype",
      "frontier-minimal",
      "--edit-format",
      "apply_patch",
      "--state-dir",
      stateDir,
    ]);
    expect(code).toBe(0);

    const loaded = loadCalibratedProfile("custom-model-x", "openrouter", stateDir);
    expect(loaded?.archetype).toBe("frontier-minimal");
    expect(loaded?.editFormat).toBe("apply_patch");

    const compiled = compileModelProfile("custom-model-x", "openrouter");
    expect(compiled.archetype).toBe("frontier-minimal");
    expect(compiled.editFormat).toBe("apply_patch");

    saveCalibratedProfile(
      {
        model: "custom-model-x",
        provider: "openrouter",
        archetype: "guided-small",
        editFormat: "edit",
        pythonEditFormat: "edit",
        calibratedAt: new Date().toISOString(),
      },
      stateDir,
    );
    expect(compileModelProfile("custom-model-x", "openrouter").archetype).toBe("guided-small");
  });
});

describe("v0.2.5 unified bash, hidden done, contour-aware tools, prompts, and Markdown nav links", () => {
  test("hides merged terminal/jobs and done everywhere while keeping ask interactive and batch_exec first", async () => {
    const tools = new ToolRegistry(builtinTools(), { limits });
    expect(tools.specs()[0]?.name).toBe("batch_exec");

    const frontierRunTools = sessionToolsForRun(tools, {
      cwd: "/tmp",
      hasMemory: false,
      model: "claude-opus-5",
      provider: "anthropic",
      headless: true,
      benchmark: true,
    });
    expect(frontierRunTools.specs()[0]?.name).toBe("batch_exec");
    expect(frontierRunTools.specs().map((spec) => spec.name)).not.toContain("done");
    expect(frontierRunTools.specs().map((spec) => spec.name)).not.toContain("terminal");
    expect(frontierRunTools.specs().map((spec) => spec.name)).not.toContain("jobs");

    const interactiveHidden = hiddenToolSpecs(tools, {
      cwd: "/tmp",
      model: "claude-opus-5",
      provider: "anthropic",
      headless: false,
      benchmark: false,
    });
    expect(interactiveHidden.has("ask")).toBe(false);
    expect(interactiveHidden.has("bash")).toBe(false);
    expect(interactiveHidden.has("terminal")).toBe(true);
    expect(interactiveHidden.has("jobs")).toBe(true);
    expect(interactiveHidden.has("done")).toBe(true);

    const frontierBench = hiddenToolSpecs(tools, {
      cwd: "/tmp",
      model: "claude-opus-5",
      provider: "anthropic",
      headless: true,
      benchmark: true,
    });
    expect(frontierBench.has("ask")).toBe(true);
    expect(frontierBench.has("todo")).toBe(true);
    expect(frontierBench.has("task")).toBe(true);
    expect(frontierBench.has("jobs")).toBe(true);
    expect(frontierBench.has("terminal")).toBe(true);
    expect(frontierBench.has("done")).toBe(true);
    expect(frontierBench.has("batch_exec")).toBe(false);
    expect(frontierBench.has("grep")).toBe(true);
    expect(frontierBench.has("bash")).toBe(false);
    expect(frontierBench.has("read")).toBe(false);
    expect(frontierBench.has("edit")).toBe(false);

    const guidedBench = hiddenToolSpecs(tools, {
      cwd: "/tmp",
      model: "qwen3-32b",
      provider: "ollama",
      headless: true,
      benchmark: true,
    });
    expect(guidedBench.has("todo")).toBe(false);
    expect(guidedBench.has("grep")).toBe(false);
    expect(guidedBench.has("batch_exec")).toBe(true);
    expect(guidedBench.has("done")).toBe(true);
    expect(guidedBench.has("web_search")).toBe(true);
  });

  test("unified bash handles foreground run, background job wait/read/list, and interactive PTY", async () => {
    const cwd = await makeTempDir("flecten-unified-bash-");
    const terminals = new TerminalManager();
    const ctx = {
      sessionId: "s_unified_bash",
      cwd,
      signal: new AbortController().signal,
      logDir: join(cwd, ".flecten", "logs"),
      scratchDir: join(cwd, ".flecten-scratch", "s_unified_bash"),
      limits,
      reads: new ReadTracker(),
      terminals,
    };
    try {
      const bg = await runBashTool({ command: "echo bg-hello", background: true }, ctx);
      expect(bg.ok).toBe(true);
      const jobId = (bg.data as { job?: { id?: string } })?.job?.id;
      expect(jobId).toBeDefined();

      const waited = await runBashTool({ op: "wait", id: jobId, timeoutMs: 5_000 }, ctx);
      expect(waited.ok).toBe(true);
      expect(waited.output).toContain("bg-hello");

      const readJob = await runBashTool({ op: "read", id: jobId }, ctx);
      expect(readJob.ok).toBe(true);
      expect(readJob.output).toContain("bg-hello");

      const listed = await runBashTool({ op: "list" }, ctx);
      expect(listed.ok).toBe(true);
      expect(listed.output).toContain(String(jobId));
    } finally {
      await terminals.closeAll();
    }
  });

  test("renderMarkdown turns backtick, bare, and markdown flecten:// menu links into clickable links while rejecting unsafe flecten URLs", () => {
    const fromBackticks = renderMarkdown(
      "Выбери модель (`flecten://settings/providers` и `flecten://settings/models`)",
    );
    expect(fromBackticks).toContain('href="flecten://settings/providers"');
    expect(fromBackticks).toContain('href="flecten://settings/models"');
    expect(fromBackticks).toContain('class="flecten-nav-link"');
    expect(fromBackticks).not.toContain('target="_blank"');

    const fromBareAndMd = renderMarkdown(
      "Открой flecten://panel/changes или [Выбор модели](flecten://models). Блок: `flecten://run?command=rm`",
    );
    expect(fromBareAndMd).toContain('href="flecten://panel/changes"');
    expect(fromBareAndMd).toContain('href="flecten://models"');
    expect(fromBareAndMd).not.toContain('href="flecten://run?command=rm"');
  });

  test("buildPrompt includes 3-line batch_exec example only when batch_exec is available", async () => {
    const cwd = await makeTempDir();
    const minimalWithBatch = await buildPrompt(cwd, {
      headless: true,
      benchmark: true,
      archetype: "frontier-minimal",
      tools: [{ name: "batch_exec" }, { name: "read" }],
      instructions: { managed: [], user: [], project: [], local: [], nested: false },
    });
    expect(minimalWithBatch.system).toContain("preflight context");
    expect(minimalWithBatch.system).toContain("autonomous coding agent");
    expect(minimalWithBatch.systemStatic).toContain("Batching with `batch_exec`");
    expect(minimalWithBatch.systemStatic).toContain("mapLimit(paths, 8, (p) => read(p))");

    const guided = await buildPrompt(cwd, {
      headless: true,
      archetype: "guided-small",
      tools: [{ name: "read" }, { name: "edit" }],
      instructions: { managed: [], user: [], project: [], local: [], nested: false },
    });
    expect(guided.system).toContain("3-line plan");
    expect(guided.systemStatic).not.toContain("Batching with `batch_exec`");
  });

  test("runRead uses hashline for TypeScript but standard line numbers for Python", async () => {
    const cwd = await makeTempDir();
    await writeFile(join(cwd, "app.ts"), "export const x = 1;\n");
    await writeFile(join(cwd, "app.py"), "def f():\n    return 1\n");
    const reads = new ReadTracker();

    const tsRead = await runRead(
      { path: "app.ts" },
      { cwd, limits, reads, hashline: true, inspectImage: undefined, saveMedia: undefined },
    );
    const pyRead = await runRead(
      { path: "app.py" },
      { cwd, limits, reads, hashline: true, inspectImage: undefined, saveMedia: undefined },
    );
    expect(tsRead.ok && tsRead.output).toContain("|export const x = 1;");
    expect(pyRead.ok && pyRead.output).toContain("1: def f():");
    expect(pyRead.ok && pyRead.output).not.toContain("|def f():");
  });

  test("batch_exec preserves full host env only in FLECTEN_BENCHMARK=1 unsandboxed runs", () => {
    const key = "FLECTEN_BENCH_ENV_MARKER";
    const prev = process.env[key];
    process.env[key] = "present";
    try {
      delete process.env.FLECTEN_BENCHMARK;
      const isolated = buildBatchExecEnv({ cwd: "/tmp" });
      expect(isolated[key]).toBeUndefined();

      process.env.FLECTEN_BENCHMARK = "1";
      const bench = buildBatchExecEnv({ cwd: "/tmp" });
      expect(bench[key]).toBe("present");
    } finally {
      if (prev === undefined) delete process.env[key];
      else process.env[key] = prev;
    }
  });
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
          signal,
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
          signal,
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
