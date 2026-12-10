import { afterEach, describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { z } from "zod";
import { permissionAuthority } from "../../src/app/permission-authority";
import { systemPrompt, terminalSettings } from "../../src/app/session-config";
import { shellCheckpointsFor } from "../../src/app/shell-checkpoints";
import { buildAtifTrajectory } from "../../src/cli/atif";
import { buildHeadlessConfig } from "../../src/cli/headless";
import { parseCliArgs } from "../../src/cli/index";
import { migrateDataDirectory } from "../../src/config/data-directory";
import { defaultConfig } from "../../src/config/defaults";
import { loadConfig } from "../../src/config/load";
import { secretsPath } from "../../src/config/secrets";
import { buildPrompt } from "../../src/core/prompt";
import {
  hiddenToolSpecs,
  resolveRunTools,
  sessionToolsForRun,
} from "../../src/core/session/available-tools";
import type { Event, RunResult } from "../../src/core/types";
import { DiagnosticsRuntime } from "../../src/observability/runtime";
import { CheckpointStore } from "../../src/store/checkpoints/store";
import { sessionIndexPath } from "../../src/store/events/index";
import { MemoryStore } from "../../src/store/memory";
import { projectPaths, resolveStateRoot, scratchRoot, sessionPaths } from "../../src/store/paths";
import { CONTAINER_TOOLCHAIN_ENV } from "../../src/terminal/settings";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";

const dirs: string[] = [];
const prevStateDir = process.env.FLECTEN_STATE_DIR;
const prevCliHeadless = process.env.FLECTEN_CLI_HEADLESS;
const prevNoMemory = process.env.FLECTEN_NO_MEMORY;

function tempDir(prefix = "flecten-cli-headless-"): string {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  dirs.push(dir);
  return dir;
}

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 120_000,
  readLimitLines: 2_000,
};

afterEach(() => {
  if (prevStateDir === undefined) delete process.env.FLECTEN_STATE_DIR;
  else process.env.FLECTEN_STATE_DIR = prevStateDir;
  if (prevCliHeadless === undefined) delete process.env.FLECTEN_CLI_HEADLESS;
  else process.env.FLECTEN_CLI_HEADLESS = prevCliHeadless;
  if (prevNoMemory === undefined) delete process.env.FLECTEN_NO_MEMORY;
  else process.env.FLECTEN_NO_MEMORY = prevNoMemory;
  while (dirs.length > 0) {
    const dir = dirs.pop();
    if (dir) rmSync(dir, { recursive: true, force: true });
  }
});

describe("parseCliArgs", () => {
  test("parses benchmark preset and full CLI flags", () => {
    const parsed = parseCliArgs([
      "-p",
      "Fix failing tests",
      "--benchmark",
      "--state-dir",
      "/tmp/flecten-state",
      "--max-turns",
      "40",
      "--max-cost",
      "2.5",
      "--timeout",
      "90000",
      "--reasoning",
      "high",
      "--base-url",
      "https://relay.example.com/v1",
      "--api-key",
      "sk-test-123",
      "--output-format",
      "atif",
    ]);

    expect(parsed.prompt).toBe("Fix failing tests");
    expect(parsed.benchmark).toBe(true);
    expect(parsed.headless).toBe(true);
    expect(parsed.singleSession).toBe(true);
    expect(parsed.accessMode).toBe("full");
    expect(parsed.noSandbox).toBe(true);
    expect(parsed.noCheckpoints).toBe(true);
    expect(parsed.noTelemetry).toBe(true);
    expect(parsed.noMemory).toBe(true);
    expect(parsed.stateDir).toBe(resolve("/tmp/flecten-state"));
    expect(parsed.maxTurns).toBe(40);
    expect(parsed.maxCostUsd).toBe(2.5);
    expect(parsed.timeoutMs).toBe(90_000);
    expect(parsed.reasoning).toBe("high");
    expect(parsed.baseUrl).toBe("https://relay.example.com/v1");
    expect(parsed.apiKey).toBe("sk-test-123");
    expect(parsed.outputFormat).toBe("atif");
  });

  test("defaults singleSession to true and allows --conversation opt-in", () => {
    expect(parseCliArgs(["-p", "hi"]).singleSession).toBe(true);
    expect(parseCliArgs(["-p", "hi", "--conversation"]).singleSession).toBe(false);
    expect(parseCliArgs(["-p", "hi", "--conversation", "--single-session"]).singleSession).toBe(
      true,
    );
  });

  test("rejects unknown flags and invalid flag values", () => {
    expect(() => parseCliArgs(["--unknown-flag"])).toThrow("Unknown option: --unknown-flag");
    expect(() => parseCliArgs(["--max-turns", "0"])).toThrow("Invalid --max-turns");
    expect(() => parseCliArgs(["--output-format", "xml"])).toThrow("Invalid --output-format");
    expect(() => parseCliArgs(["--access-mode", "sudo"])).toThrow("Invalid --access-mode");
    expect(() => parseCliArgs(["--reasoning", "turbo"])).toThrow("Invalid --reasoning");
    expect(() => parseCliArgs(["--state-dir"])).toThrow("Missing value for --state-dir");
  });
});

describe("state directory isolation", () => {
  test("routes all state callers to FLECTEN_STATE_DIR and leaves cwd clean", async () => {
    const cwd = tempDir("flecten-cwd-");
    const stateDir = join(tempDir("flecten-state-"), "isolated");
    process.env.FLECTEN_STATE_DIR = stateDir;

    expect(resolveStateRoot(cwd)).toBe(stateDir);
    expect(scratchRoot(cwd)).toBe(join(stateDir, "scratch"));
    expect(projectPaths(cwd).flecten).toBe(stateDir);
    expect(sessionPaths(cwd, "s1").events).toBe(join(stateDir, "sessions", "s1", "events.jsonl"));
    expect(secretsPath(cwd)).toBe(join(stateDir, "secrets.json"));
    expect(sessionIndexPath(cwd)).toBe(join(stateDir, "sessions", "index.json"));

    migrateDataDirectory(cwd);
    expect(existsSync(join(cwd, ".flecten"))).toBe(false);
    expect(existsSync(join(cwd, ".liquid"))).toBe(false);

    const cfg = await loadConfig(cwd);
    const checkpoints = new CheckpointStore({ cwd });
    await checkpoints.init();
    const memory = new MemoryStore({ cwd });
    await memory.list();
    const diagnostics = new DiagnosticsRuntime(cwd);
    diagnostics.record({
      type: "session.finished",
      sessionId: "s1",
      result: {
        sessionId: "s1",
        pass: true,
        stopReason: "done",
        summary: "ok",
        turns: 1,
        usage: { input: 1, output: 1, cached: 0 },
      },
    });
    await diagnostics.flush();
    await permissionAuthority(cwd, cfg);
    shellCheckpointsFor(cwd, cfg, checkpoints);

    expect(existsSync(join(cwd, ".flecten"))).toBe(false);
    expect(existsSync(join(cwd, ".liquid"))).toBe(false);
    expect(existsSync(join(cwd, ".flecten-scratch"))).toBe(false);
    expect(existsSync(join(stateDir, "checkpoints", "manifests"))).toBe(true);
    expect(existsSync(join(stateDir, "diagnostics", "events.jsonl"))).toBe(true);
    expect(existsSync(join(stateDir, "permission-policy.json"))).toBe(true);
  });
});

describe("headless prompt, tools, env, and ATIF", () => {
  test("buildPrompt omits HTML summary kit when headless or plain while preserving default", async () => {
    const cwd = tempDir();
    const standard = await buildPrompt(cwd, {
      instructions: { managed: [], user: [], project: [], local: [], nested: false },
    });
    expect(standard.system).toContain("Use one trailing HTML block for final task summaries");

    for (const opts of [{ headless: true }, { responseFormat: "plain" as const }]) {
      const built = await buildPrompt(cwd, {
        ...opts,
        instructions: { managed: [], user: [], project: [], local: [], nested: false },
      });
      expect(built.system).toContain("autonomous coding agent");
      expect(built.system).not.toContain("<summary>");
      expect(built.system).not.toContain("<status>");
      expect(built.system).not.toContain("HTML block");
      expect(built.budget.parts.some((part) => part.id === "response-format")).toBe(false);
    }
  });

  test("systemPrompt in headless mode omits HTML kit and memory section when no-memory", async () => {
    const cwd = tempDir();
    process.env.FLECTEN_CLI_HEADLESS = "1";
    process.env.FLECTEN_NO_MEMORY = "1";
    const tools = new ToolRegistry(builtinTools(), { limits });
    const built = await systemPrompt(cwd, defaultConfig(), [], tools);
    expect(built.system).not.toContain("Use one trailing HTML block");
    expect(built.system).not.toContain("# Memory");
  });

  test("hides ask, module, skill, done, terminal, jobs in headless mode and strips memoryCandidates on done", () => {
    const modTool = defineTool({
      name: "module",
      source: "module",
      description: "module tool",
      schema: z.object({ action: z.string() }),
      execute: async () => ({ ok: true, output: "" }),
    });
    const skillTool = defineTool({
      name: "skill",
      source: "skill",
      description: "skill tool",
      schema: z.object({ name: z.string() }),
      execute: async () => ({ ok: true, output: "" }),
    });
    const tools = new ToolRegistry([...builtinTools(), modTool, skillTool], { limits });

    const hidden = hiddenToolSpecs(tools, {
      cwd: "/tmp",
      headless: true,
      hasModules: false,
      hasSkills: false,
    });
    expect(hidden.has("ask")).toBe(true);
    expect(hidden.has("module")).toBe(true);
    expect(hidden.has("skill")).toBe(true);
    expect(hidden.has("done")).toBe(true);
    expect(hidden.has("terminal")).toBe(true);
    expect(hidden.has("jobs")).toBe(true);

    const runTools = sessionToolsForRun(tools, {
      cwd: "/tmp",
      hasMemory: false,
      headless: true,
      hasModules: false,
      hasSkills: false,
      limits,
    });
    const names = new Set(runTools.specs().map((spec) => spec.name));
    expect(names.has("memory")).toBe(false);
    expect(names.has("ask")).toBe(false);
    expect(names.has("module")).toBe(false);
    expect(names.has("skill")).toBe(false);
    expect(names.has("done")).toBe(false);
    expect(names.has("terminal")).toBe(false);
    expect(names.has("jobs")).toBe(false);
    expect(names.has("bash")).toBe(true);
    const doneTool = runTools.get("done");
    const doneProps = (doneTool?.parameters as { properties?: Record<string, unknown> })
      ?.properties;
    expect(doneProps?.summary).toBeDefined();
    expect(doneProps?.evidence).toBeDefined();
    expect(doneProps?.memoryCandidates).toBeUndefined();

    const withMemory = resolveRunTools(
      { tools, cwd: "/tmp", model: "claude-sonnet-4-6", limits },
      true,
      false,
      {
        headless: true,
        hasModules: true,
        hasSkills: true,
      },
    );
    const withMemNames = new Set(withMemory.specs().map((spec) => spec.name));
    expect(withMemNames.has("memory")).toBe(true);
    expect(withMemNames.has("module")).toBe(true);
    expect(withMemNames.has("skill")).toBe(true);
    expect(withMemNames.has("ask")).toBe(false);
    expect(withMemNames.has("done")).toBe(false);
    const doneWithMem = withMemory.get("done");
    expect(
      (doneWithMem?.parameters as { properties?: Record<string, unknown> })?.properties
        ?.memoryCandidates,
    ).toBeDefined();
  });

  test("terminalSettings preserves container toolchain env when sandbox is disabled", () => {
    const cfg = defaultConfig();
    cfg.sandbox = {
      enabled: false,
      allowNetwork: true,
      readDenyPrefixes: [],
      writeDenyPrefixes: [],
      envAllowlist: [],
    };
    const settings = terminalSettings(cfg);
    for (const key of CONTAINER_TOOLCHAIN_ENV) {
      expect(settings.envAllowlist).toContain(key);
    }
  });

  test("buildHeadlessConfig applies benchmark and ad-hoc provider overrides", () => {
    const opts = parseCliArgs([
      "-p",
      "Solve task",
      "--benchmark",
      "--provider",
      "relay",
      "--model",
      "gpt-5.4",
      "--base-url",
      "https://relay.example.com/v1",
      "--api-key",
      "sk-abc",
      "--max-turns",
      "25",
      "--max-cost",
      "5",
      "--timeout",
      "120000",
      "--reasoning",
      "medium",
    ]);
    const cfg = buildHeadlessConfig(defaultConfig(), opts);
    expect(cfg.conversation?.enabled).toBe(false);
    expect(cfg.sandbox?.enabled).toBe(false);
    expect(cfg.permissions?.destructive).toBe("allow");
    expect(cfg.checkpoints?.shell).toBe(false);
    expect(cfg.telemetry?.enabled).toBe(false);
    expect(cfg.catalog.autoRefresh).toBe(false);
    expect(cfg.skills?.builtin).toBe(false);
    expect(cfg.loop.maxTurns).toBe(25);
    expect(cfg.budgets?.maxCostUsd).toBe(5);
    expect(cfg.budgets?.maxWallClockMs).toBe(120_000);
    expect(cfg.provider).toBe("relay");
    expect(cfg.model).toBe("gpt-5.4");
    expect(cfg.reasoning).toBe("medium");
    expect(cfg.providers.relay?.baseUrl).toBe("https://relay.example.com/v1");
    expect(cfg.providers.relay?.apiKey).toBe("sk-abc");
  });

  test("buildAtifTrajectory maps events and RunResult into ATIF-v1.2", () => {
    const events: Array<{ event: Event; ts: string }> = [
      {
        ts: "2026-11-28T12:00:00.000Z",
        event: {
          type: "session.started",
          sessionId: "s_test",
          provider: "anthropic",
          model: "claude-sonnet-4-6",
          prompt: "Fix bug",
        },
      },
      {
        ts: "2026-11-28T12:00:01.000Z",
        event: {
          type: "message.finished",
          sessionId: "s_test",
          text: "Reading file",
          reasoning: "Check main.ts first",
          toolCalls: [{ id: "tc_1", name: "read", args: { path: "main.ts" } }],
        },
      },
      {
        ts: "2026-11-28T12:00:01.500Z",
        event: {
          type: "tool.finished",
          sessionId: "s_test",
          call: { id: "tc_1", name: "read", args: { path: "main.ts" } },
          result: { ok: true, output: "export const x = 1;" },
        },
      },
      {
        ts: "2026-11-28T12:00:02.000Z",
        event: {
          type: "usage",
          sessionId: "s_test",
          usage: { input: 120, output: 30, cached: 40 },
        },
      },
      {
        ts: "2026-11-28T12:00:02.100Z",
        event: {
          type: "budget",
          sessionId: "s_test",
          budget: {
            limits: {},
            spent: { tokens: 150, costUsd: 0.002, wallClockMs: 2000 },
            remaining: {},
          },
        },
      },
    ];
    const result: RunResult = {
      sessionId: "s_test",
      pass: true,
      stopReason: "done",
      summary: "Fixed",
      turns: 1,
      usage: { input: 120, output: 30, cached: 40 },
      budget: {
        limits: {},
        spent: { tokens: 150, costUsd: 0.002, wallClockMs: 2000 },
        remaining: {},
      },
    };

    const atif = buildAtifTrajectory({
      sessionId: "s_test",
      provider: "anthropic",
      model: "claude-sonnet-4-6",
      prompt: "Fix bug",
      events,
      result,
    });
    expect(atif.schema_version).toBe("ATIF-v1.2");
    expect(atif.agent.model_name).toBe("anthropic/claude-sonnet-4-6");
    expect(atif.steps).toHaveLength(2);
    expect(atif.steps[0]?.source).toBe("user");
    expect(atif.steps[1]?.tool_calls?.[0]?.function_name).toBe("read");
    expect(atif.steps[1]?.observation?.results[0]?.content).toBe("export const x = 1;");
    expect(atif.steps[1]?.metrics?.prompt_tokens).toBe(120);
    expect(atif.final_metrics).toEqual({
      total_prompt_tokens: 120,
      total_completion_tokens: 30,
      total_cached_tokens: 40,
      total_cost_usd: 0.002,
      total_steps: 2,
    });
    expect(atif.extra.pass).toBe(true);
  });
});
