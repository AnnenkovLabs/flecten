import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { createCompactionState } from "../../src/context";
import { createHookRunner, type HookRunner } from "../../src/core/hooks/runner";
import { emptyHookOutcome } from "../../src/core/hooks/types";
import { extractToolMutationPaths, PathMutexPool } from "../../src/core/loop/path-locks";
import { streamAssistant } from "../../src/core/loop/stream";
import { SpeculativeReadDispatcher } from "../../src/core/loop/stream-dispatch";
import { executeCalls } from "../../src/core/loop/tools";
import type { LoopEvent, LoopOptions } from "../../src/core/loop/types";
import type { ModuleSessionPort } from "../../src/core/modules/types";
import { sessionHookRunner } from "../../src/core/session/hooks";
import type { ToolResult } from "../../src/core/types";
import type { ModelEvent, ModelProvider } from "../../src/providers/types";
import { PermissionEngine } from "../../src/security/permissions";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((d) => rm(d, { recursive: true, force: true })));
});

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function makeTempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-speed-"));
  dirs.push(dir);
  return dir;
}

function baseOptions(cwd: string, overrides: Partial<LoopOptions> = {}): LoopOptions {
  return {
    provider: {
      id: "stub",
      model: "stub-1",
      async *stream(): AsyncIterable<ModelEvent> {
        yield { type: "done", reason: "end" };
      },
    },
    tools: new ToolRegistry([], { limits }),
    system: "system prompt",
    signal: new AbortController().signal,
    emit: () => undefined,
    compactionState: createCompactionState(),
    maxTurns: 4,
    maxTokens: 1000,
    contextWindow: 100_000,
    reserveTokens: 1_000,
    continuations: 1,
    parallelTools: true,
    toolContext: {
      sessionId: "s-speed",
      cwd,
      logDir: join(cwd, ".flecten", "logs"),
      limits,
      reads: new ReadTracker(),
    },
    ...overrides,
  };
}

describe("Wall-clock speedups", () => {
  test("PathMutexPool runs disjoint paths in parallel and serializes overlapping/exclusive locks", async () => {
    expect(extractToolMutationPaths("edit", { path: "a.ts" })).toEqual(["a.ts"]);
    expect(
      extractToolMutationPaths("apply_patch", {
        patch: "*** Begin Patch\n*** Update File: a.ts\n*** Add File: b.ts\n*** End Patch",
      }),
    ).toEqual(["a.ts", "b.ts"]);
    expect(extractToolMutationPaths("bash", { command: "ls" })).toBeUndefined();

    const pool = new PathMutexPool();
    const events: string[] = [];
    let releaseA!: () => void;
    const holdA = new Promise<void>((r) => {
      releaseA = r;
    });
    const p1 = pool.acquirePaths(["a.ts"], "/repo").then(async (rel) => {
      events.push("a:start");
      await holdA;
      events.push("a:end");
      rel();
    });
    const p2 = pool.acquirePaths(["b.ts"], "/repo").then((rel) => {
      events.push("b:ran");
      rel();
    });
    const p3 = pool.acquireExclusive().then((rel) => {
      events.push("ex:ran");
      rel();
    });
    await new Promise((r) => setTimeout(r, 10));
    expect(events).toContain("a:start");
    expect(events).toContain("b:ran");
    expect(events).not.toContain("ex:ran");
    releaseA();
    await Promise.all([p1, p2, p3]);
    expect(events.indexOf("ex:ran")).toBeGreaterThan(events.indexOf("a:end"));
  });

  test("SpeculativeReadDispatcher starts read during stream and executeCalls consumes without re-running", async () => {
    const cwd = await makeTempDir();
    let execCount = 0;
    let markStarted!: () => void;
    const started = new Promise<void>((r) => {
      markStarted = r;
    });
    const readMock = defineTool({
      name: "read",
      description: "read",
      schema: z.object({ path: z.string() }),
      mutating: false,
      execute: async (args) => {
        execCount += 1;
        markStarted();
        return { ok: true, output: `read:${args.path}` };
      },
    });
    const tools = new ToolRegistry([readMock], { limits });
    const permissions = new PermissionEngine({
      rules: [{ action: "read", tool: "read", policy: "allow" }],
    });
    let releaseStream!: () => void;
    const gate = new Promise<void>((r) => {
      releaseStream = r;
    });
    const provider: ModelProvider = {
      id: "spec",
      model: "s",
      async *stream() {
        yield { type: "tool_call", id: "c1", name: "read", args: { path: "x.ts" } };
        await gate;
        yield { type: "done", reason: "tool_use" };
      },
    };
    const opts = baseOptions(cwd, {
      provider,
      tools,
      parallelTools: true,
      toolContext: {
        sessionId: "s-spec",
        cwd,
        logDir: join(cwd, "logs"),
        limits,
        reads: new ReadTracker(),
        permissions,
      },
    });
    const turnPromise = streamAssistant(
      [{ role: "user", content: "read x.ts" }],
      opts,
      { input: 0, output: 0, cached: 0 },
      () => undefined,
    );
    await Promise.race([
      started,
      new Promise<never>((_, reject) =>
        setTimeout(() => reject(new Error("speculative read did not start during stream")), 2000),
      ),
    ]);
    expect(execCount).toBe(1);
    releaseStream();
    const turn = await turnPromise;
    const results: ToolResult[] = [];
    const emitted: LoopEvent[] = [];
    await executeCalls(
      turn.message.toolCalls,
      { ...opts, speculative: turn.speculative },
      (e) => emitted.push(e),
      results,
    );
    expect(execCount).toBe(1);
    expect(results[0]?.output).toBe("read:x.ts");
    expect(emitted.some((e) => e.type === "tool.started")).toBe(true);
    expect(emitted.some((e) => e.type === "tool.finished")).toBe(true);
  });

  test("SpeculativeReadDispatcher.create allows HookRunner with 0 preToolUse hooks and blocks when preToolUse exists", async () => {
    const cwd = await makeTempDir();
    const emptyModules = {
      hooks: () => ({}),
    } as unknown as ModuleSessionPort;
    const preToolUseModules = {
      hooks: () => ({
        preToolUse: [{ command: "echo hi", timeoutMs: 1000, enabled: true }],
      }),
    } as unknown as ModuleSessionPort;

    // Modules present with no configured hooks: SpeculativeReadDispatcher must stay active.
    const noPreHooks = sessionHookRunner(undefined, "s-mod", cwd, () => undefined, emptyModules);
    expect(noPreHooks.runner).toBeDefined();
    if (!noPreHooks.runner) throw new Error("expected sessionHookRunner to return runner");
    expect(noPreHooks.runner.has?.("preToolUse")).toBe(false);
    expect(
      SpeculativeReadDispatcher.create(baseOptions(cwd, { hooks: noPreHooks.runner })),
    ).toBeDefined();

    // Non-preToolUse hooks and disabled preToolUse hooks must not disable speculative reads.
    const onlyPostAndDisabled = createHookRunner({
      postToolUse: [{ command: "echo post", timeoutMs: 1000, enabled: true }],
      preToolUse: [{ command: "echo off", timeoutMs: 1000, enabled: false }],
    });
    expect(onlyPostAndDisabled.has?.("postToolUse")).toBe(true);
    expect(onlyPostAndDisabled.has?.("preToolUse")).toBe(false);
    expect(
      SpeculativeReadDispatcher.create(baseOptions(cwd, { hooks: onlyPostAndDisabled })),
    ).toBeDefined();

    // Enabled preToolUse hook in config disables speculative dispatch.
    const configuredPre = createHookRunner({
      preToolUse: [{ command: "echo guard", timeoutMs: 1000, enabled: true }],
    });
    expect(configuredPre.has?.("preToolUse")).toBe(true);
    expect(
      SpeculativeReadDispatcher.create(baseOptions(cwd, { hooks: configuredPre })),
    ).toBeUndefined();

    // Enabled preToolUse hook supplied dynamically by a module disables speculative dispatch.
    const modulePre = sessionHookRunner(
      undefined,
      "s-mod-pre",
      cwd,
      () => undefined,
      preToolUseModules,
    );
    expect(modulePre.runner).toBeDefined();
    if (!modulePre.runner) throw new Error("expected module sessionHookRunner to return runner");
    expect(modulePre.runner.has?.("preToolUse")).toBe(true);
    expect(
      SpeculativeReadDispatcher.create(baseOptions(cwd, { hooks: modulePre.runner })),
    ).toBeUndefined();

    // Custom mock HookRunner without has() fails closed and disables speculative dispatch.
    const legacyMock: HookRunner = { run: async () => emptyHookOutcome() };
    expect(
      SpeculativeReadDispatcher.create(baseOptions(cwd, { hooks: legacyMock })),
    ).toBeUndefined();
  });

  test("ReadTracker mtime+size fast-path skips unchanged files and detects modifications/deletions", async () => {
    const cwd = await makeTempDir();
    const file = join(cwd, "tracked.ts");
    await writeFile(file, "hello");
    const reads = new ReadTracker();
    reads.record(file, "hello");
    expect(await reads.detectExternalChanges()).toEqual([]);

    await writeFile(file, "world");
    const t = new Date(Date.now() + 2_000);
    await utimes(file, t, t);
    expect(await reads.detectExternalChanges()).toEqual([{ path: file, status: "modified" }]);
    expect(await reads.detectExternalChanges()).toEqual([]);

    await rm(file);
    expect(await reads.detectExternalChanges()).toEqual([{ path: file, status: "deleted" }]);
  });
});
