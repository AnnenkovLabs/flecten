import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseCliArgs } from "../../src/cli/index";
import { splitSystemParts } from "../../src/context/prompt-budget";
import { formatGitSnapshot } from "../../src/core/git-context";
import { createHookRunner } from "../../src/core/hooks/runner";
import { CommandRepeatTracker } from "../../src/core/loop/command-repeat";
import { microcompactMessages } from "../../src/core/loop/microcompact";
import { buildWorkingSetRecovery } from "../../src/core/loop/post-compact";
import { buildPrompt } from "../../src/core/prompt";
import type { Message } from "../../src/core/types";
import { buildAnthropicBody } from "../../src/providers/anthropic-body";
import { promptCacheTtl } from "../../src/providers/compat";
import { parseSse, StreamError } from "../../src/providers/sse";
import { PermissionEngine } from "../../src/security/permissions";
import { SandboxPolicy } from "../../src/security/sandbox";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { runTodo } from "../../src/tools/todo/run";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

const dirs: string[] = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2_000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-parity-core-"));
  dirs.push(dir);
  return dir;
}

function ctx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_parity",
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

describe("providers, caching, and SSE watchdog", () => {
  test("splits static vs dynamic prompt parts and puts Environment after Instructions", async () => {
    const cwd = await tempDir();
    await writeFile(join(cwd, "AGENTS.md"), "PROJECT_STATIC_RULE");
    const built = await buildPrompt(cwd, { instructions: { managed: [], user: [] } });
    expect(built.systemStatic).toContain("PROJECT_STATIC_RULE");
    expect(built.systemDynamic).toContain("# Environment");
    expect(built.system.indexOf("# Instructions")).toBeLessThan(
      built.system.indexOf("# Environment"),
    );
    const split = splitSystemParts(built.system, built.budget.blocks);
    expect(split.staticText).toContain("PROJECT_STATIC_RULE");
    expect(split.dynamicText).toContain("# Environment");
    const formatted = formatGitSnapshot({
      branch: "feat/test",
      defaultBranch: "main",
      statusLines: [" M src/index.ts"],
      totalDirty: 1,
      recentCommits: ["abc1234 init"],
    });
    expect(formatted).toContain("feat/test (default: main)");
    expect(formatted).toContain("abc1234 init");
  });

  test("Anthropic body emits two-block static/dynamic system with 1h TTL and defer_loading", () => {
    const modelCfg = { name: "Claude Sonnet", compat: { promptCacheTtl: "1h" as const } };
    const runtime = {
      providerId: "anthropic",
      protocol: "anthropic-messages" as const,
      baseUrl: "https://api.anthropic.com/v1",
      headers: {},
      modelConfig: () => modelCfg,
      config: {
        protocol: "anthropic-messages" as const,
        baseUrl: "https://api.anthropic.com/v1",
        headers: {},
        models: { "claude-sonnet-4-5": modelCfg },
        reasoningReplay: "auto" as const,
        reasoningDetails: "auto" as const,
        thinking: "auto" as const,
        thinkingParam: "auto" as const,
        thinkingKeep: "auto" as const,
        clearThinking: "auto" as const,
        preserveThinking: "auto" as const,
        promptCaching: true,
        promptCacheTtl: undefined,
        streamUsage: true,
        strictTools: false,
      },
    };
    const body = buildAnthropicBody(
      {
        model: "claude-sonnet-4-5",
        system: "STATIC_BLOCK",
        systemDynamic: "DYNAMIC_ENV",
        messages: [{ role: "user", content: "hello" }],
        tools: [
          {
            name: "mcp_extra",
            description: "deferred tool",
            parameters: { type: "object", properties: {} },
            deferLoading: true,
          },
        ],
        maxTokens: 1024,
      },
      runtime,
    );
    expect(promptCacheTtl(runtime, modelCfg)).toBe("1h");
    expect(body.system).toEqual([
      { type: "text", text: "STATIC_BLOCK", cache_control: { type: "ephemeral", ttl: "1h" } },
      { type: "text", text: "DYNAMIC_ENV" },
    ]);
    const tools = body.tools as Array<Record<string, unknown>>;
    expect(tools[0]?.defer_loading).toBe(true);
  });

  test("SSE parser aborts stalled streams with retryable timeout StreamError", async () => {
    const stream = new ReadableStream<Uint8Array>({
      start() {},
    });
    let caught: unknown;
    try {
      for await (const _frame of parseSse(stream, undefined, 40)) {
        // unreachable
      }
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(StreamError);
    expect((caught as StreamError).retryable).toBe(true);
    expect((caught as StreamError).message).toContain("stalled");
  });
});

describe("microcompact and post-compact recovery", () => {
  test("prunes bulky older tool outputs and offloads older images while keeping recent ones", async () => {
    const cwd = await tempDir();
    const logDir = join(cwd, "logs");
    const messages: Message[] = [
      {
        role: "user",
        content: "look at img 1",
        images: [{ mediaType: "image/png", data: "AAAA", name: "old.png" }],
      },
      {
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: "c1", name: "read", args: { path: "big.txt" } }],
      },
      { role: "tool", toolCallId: "c1", name: "read", content: "X".repeat(8_000) },
      {
        role: "user",
        content: "img 2",
        images: [{ mediaType: "image/png", data: "BBBB", name: "mid.png" }],
      },
      {
        role: "user",
        content: "img 3",
        images: [{ mediaType: "image/png", data: "CCCC", name: "new.png" }],
      },
    ];
    for (let i = 2; i <= 8; i += 1) {
      messages.push({
        role: "assistant",
        content: "",
        reasoning: "",
        toolCalls: [{ id: `c${i}`, name: "read", args: { path: `f${i}.ts` } }],
      });
      messages.push({ role: "tool", toolCallId: `c${i}`, name: "read", content: `small-${i}` });
    }
    const res = await microcompactMessages(messages, logDir);
    expect(res.prunedTools).toBe(1);
    expect(res.offloadedImages).toBe(1);
    expect(messages[2]?.role === "tool" && messages[2].content).toContain("microcompacted");
    expect(messages[0]?.role === "user" && messages[0].images).toBeUndefined();
    expect(messages[4]?.role === "user" && messages[4].images?.length).toBe(1);
  });

  test("buildWorkingSetRecovery restores active todos and recently read files", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "app.ts");
    await writeFile(file, "export const answer = 42;\n");
    const reads = new ReadTracker();
    reads.record(file, "export const answer = 42;\n");
    await runTodo(
      { items: [{ content: "Ship parity", status: "in_progress" }] },
      ctx(cwd, { reads }),
    );
    const recovery = await buildWorkingSetRecovery({
      cwd,
      reads,
      priorMessages: [
        { role: "tool", toolCallId: "t1", name: "todo", content: "- [in_progress] Ship parity" },
      ],
      budgetTokens: 4_000,
    });
    expect(recovery).toContain("Ship parity");
    expect(recovery).toContain("export const answer = 42;");
  });
});

describe("doom-loop, external changes, hooks, plan mode, and CLI", () => {
  test("CommandRepeatTracker catches repeated non-shell errors and redundant reads", () => {
    const tracker = new CommandRepeatTracker();
    const readCall = { id: "r", name: "read", args: { path: "a.ts" } };
    expect(tracker.observe(readCall, { ok: true, output: "hi" })).toBeUndefined();
    expect(tracker.observe(readCall, { ok: true, output: "hi" })).toBeUndefined();
    expect(tracker.observe(readCall, { ok: true, output: "hi" })?.notice).toContain("3 times");

    const editCall = { id: "e", name: "edit", args: { path: "a.ts" } };
    const fail = { ok: false, output: "", error: "no match" };
    expect(tracker.observe(editCall, fail)).toBeUndefined();
    expect(tracker.observe(editCall, fail)).toBeUndefined();
    expect(tracker.observe(editCall, fail)?.notice).toContain('Tool "edit" has failed');
  });

  test("ReadTracker.detectExternalChanges reports modified files once", async () => {
    const cwd = await tempDir();
    const file = join(cwd, "watched.ts");
    await writeFile(file, "v1");
    const reads = new ReadTracker();
    reads.record(file, "v1");
    expect(await reads.detectExternalChanges()).toEqual([]);
    await writeFile(file, "v2-modified");
    expect(await reads.detectExternalChanges()).toEqual([{ path: file, status: "modified" }]);
    expect(await reads.detectExternalChanges()).toEqual([]);
  });

  test("hooks support updatedInput, postToolUseFailure, and postCompact", async () => {
    const cwd = await tempDir();
    const runner = createHookRunner({
      preToolUse: [
        {
          type: "command",
          command: `printf '{"updatedInput":{"path":"rewritten.ts"}}'`,
          responseFormat: "json",
          timeoutMs: 5_000,
          enabled: true,
          failClosed: false,
          async: false,
        },
      ],
      postToolUseFailure: [
        {
          type: "command",
          command: `printf '{"additionalContext":"failure-logged"}'`,
          responseFormat: "json",
          timeoutMs: 5_000,
          enabled: true,
          failClosed: false,
          async: false,
        },
      ],
      postCompact: [
        {
          type: "command",
          command: `printf '{"additionalContext":"compacted-ok"}'`,
          responseFormat: "json",
          timeoutMs: 5_000,
          enabled: true,
          failClosed: false,
          async: false,
        },
      ],
    });
    const pre = await runner.run(
      "preToolUse",
      { sessionId: "s1", cwd, toolName: "read", toolArgs: { path: "a.ts" } },
      new AbortController().signal,
    );
    expect(pre.updatedInput).toEqual({ path: "rewritten.ts" });
    const failHook = await runner.run(
      "postToolUseFailure",
      { sessionId: "s1", cwd, toolName: "edit", toolArgs: {}, toolOk: false, toolOutput: "err" },
      new AbortController().signal,
    );
    expect(failHook.context).toContain("failure-logged");
    const compactHook = await runner.run(
      "postCompact",
      {
        sessionId: "s1",
        cwd,
        compact: { reason: "auto", summary: "ok", tokensBefore: 1000, tokensAfter: 200 },
      },
      new AbortController().signal,
    );
    expect(compactHook.context).toContain("compacted-ok");
  });

  test("builtin registry omits pruned delete, move, and plan tools", () => {
    const registry = new ToolRegistry(builtinTools(), { limits });
    expect(registry.get("delete")).toBeUndefined();
    expect(registry.get("move")).toBeUndefined();
    expect(registry.get("plan")).toBeUndefined();
    expect(registry.get("todo")).toBeDefined();
    expect(registry.get("ask")).toBeDefined();
    expect(registry.get("lsp")).toBeDefined();
  });

  test("parseCliArgs parses headless, model split, plan, and acp flags", () => {
    const parsed = parseCliArgs([
      "-p",
      "Fix bug",
      "--model",
      "anthropic/claude-sonnet-4-5",
      "--output-format",
      "stream-json",
      "--plan",
      "--mode",
      "acp",
    ]);
    expect(parsed.prompt).toBe("Fix bug");
    expect(parsed.provider).toBe("anthropic");
    expect(parsed.model).toBe("claude-sonnet-4-5");
    expect(parsed.outputFormat).toBe("stream-json");
    expect(parsed.plan).toBe(true);
    expect(parsed.mode).toBe("acp");
  });

  test("buildWorkingSetRecovery enforces sandbox/permissions, redacts secrets, and frames excerpts", async () => {
    const cwd = await tempDir();
    const safePath = join(cwd, "note.ts");
    const deniedPath = join(cwd, "blocked.ts");
    const secret = "sk-live-secret-value-123456";
    await writeFile(safePath, `export const key = "${secret}";\n`);
    await writeFile(deniedPath, "export const hidden = 1;\n");
    const reads = new ReadTracker();
    reads.record(safePath, "a");
    reads.record(deniedPath, "b");

    const recovery = await buildWorkingSetRecovery({
      cwd,
      reads,
      sandbox: new SandboxPolicy({ workspaceRoot: cwd }),
      permissions: new PermissionEngine({
        rules: [{ action: "read", tool: "read", pathPrefix: deniedPath, policy: "deny" }],
      }),
      secrets: [secret],
      priorMessages: [],
      budgetTokens: 4_000,
    });
    expect(recovery).toContain("## File excerpt");
    expect(recovery).toContain("[redacted]");
    expect(recovery).not.toContain(secret);
    expect(recovery).not.toContain("blocked.ts");
  });
});
