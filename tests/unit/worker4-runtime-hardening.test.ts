import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { PassThrough } from "node:stream";
import { z } from "zod";
import { mcpSecretStore } from "../../src/app/mcp-oauth";
import { lockProject, parseLinuxProcStat } from "../../src/app/project-lock";
import { settingsActions } from "../../src/app/service-settings";
import type { AppInfo } from "../../src/app/service-types";
import {
  type AttachedBroker,
  createAttachedForwarder,
  createBoundedLineReader,
} from "../../src/app/sidecar-attach";
import { subagentModelFactory } from "../../src/app/subagent-models";
import { formatSubagentReport } from "../../src/app/subagent-report";
import { localVoiceHome } from "../../src/app/voice/local";
import { workspaceGit } from "../../src/app/workspace-git";
import { defaultConfig } from "../../src/config/defaults";
import { loadConfig, saveConfig } from "../../src/config/load";
import { loadSecrets, saveSecrets, setSecretBackend } from "../../src/config/secrets";
import { ApprovalWaiters } from "../../src/core/session/approvals";
import { createSession } from "../../src/core/session/session";
import { createSubagentRuntime } from "../../src/core/subagents/factory";
import { SubagentTasks } from "../../src/core/subagents/tasks";
import type { Event } from "../../src/core/types";
import type { ModelRequest } from "../../src/providers/types";
import { PermissionEngine } from "../../src/security/permissions";
import { ToolRegistry } from "../../src/tools/registry";
import { taskTool } from "../../src/tools/task/run";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { scriptedProvider } from "../helpers/fake-provider";

const dirs: string[] = [];
const savedXdg = process.env.XDG_CACHE_HOME;
const savedVoiceHome = process.env.FLECTEN_VOICE_HOME;

async function tempDir(prefix = "flecten-w4-"): Promise<string> {
  const dir = await realpath(await mkdtemp(join(tmpdir(), prefix)));
  dirs.push(dir);
  return dir;
}

beforeEach(() => {
  setSecretBackend("file");
});

afterEach(async () => {
  if (savedXdg === undefined) delete process.env.XDG_CACHE_HOME;
  else process.env.XDG_CACHE_HOME = savedXdg;
  if (savedVoiceHome === undefined) delete process.env.FLECTEN_VOICE_HOME;
  else process.env.FLECTEN_VOICE_HOME = savedVoiceHome;
  await Promise.all(
    dirs
      .splice(0)
      .map((dir) => rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 })),
  );
});

describe("D2: Sidecar IPC forwarder & bounded line reader", () => {
  test("rejects pending requestIds immediately when primary closes or sendLine fails", async () => {
    const closeGate = Promise.withResolvers<void>();
    let onInbound: ((line: string) => void) | undefined;
    let writable = true;
    const broker: AttachedBroker = {
      sendLine: () => writable,
      onLine: (listener) => {
        onInbound = listener;
      },
      closed: closeGate.promise,
      close: () => undefined,
    };
    const written: string[] = [];
    const errors: Array<{ requestId: string | undefined; message: string }> = [];
    const forwarder = createAttachedForwarder(broker, {
      writeLine: (line) => written.push(line),
      onRequestError: (requestId, message) => errors.push({ requestId, message }),
    });

    forwarder.send(JSON.stringify({ type: "status", requestId: "req-done" }));
    forwarder.send(JSON.stringify({ type: "status", requestId: "req-pending" }));
    onInbound?.(JSON.stringify({ type: "response", requestId: "req-done", ok: true }));
    expect(forwarder.pendingCount()).toBe(1);

    // Simulate unwritable socket before close.
    writable = false;
    forwarder.send(JSON.stringify({ type: "status", requestId: "req-failed-send" }));
    expect(errors).toHaveLength(1);
    expect(errors[0]?.requestId).toBe("req-failed-send");

    // Primary exits -> remaining in-flight requestId rejected immediately.
    closeGate.resolve();
    await Bun.sleep(5);
    expect(errors).toHaveLength(2);
    expect(errors[1]?.requestId).toBe("req-pending");
    expect(forwarder.pendingCount()).toBe(0);
  });

  test("enforces maxBytes on un-newlined payloads and recovers on next line", async () => {
    const stream = new PassThrough();
    const lines: string[] = [];
    let oversizes = 0;
    let closed = false;
    createBoundedLineReader(stream, {
      maxBytes: 32,
      onLine: (line) => lines.push(line),
      onOversize: () => {
        oversizes += 1;
      },
      onClose: () => {
        closed = true;
      },
    });

    stream.write("x".repeat(40));
    stream.write("more-junk\n");
    stream.write('{"type":"hello"}\n');
    stream.end();
    await Bun.sleep(10);

    expect(oversizes).toBe(1);
    expect(lines).toEqual(['{"type":"hello"}']);
    expect(closed).toBe(true);
  });
});

describe("D5 & D10: Secret merging, atomic OAuth persistence, and settings 3-way merge", () => {
  test("saveSecrets merges into existing secrets.json and concurrent saveConfig + OAuth do not clobber", async () => {
    const cwd = await tempDir();
    await saveSecrets(cwd, { openai: "sk-provider-1" });
    await saveSecrets(cwd, { anthropic: "sk-anthropic-1" });
    expect(await loadSecrets(cwd)).toEqual({
      openai: "sk-provider-1",
      anthropic: "sk-anthropic-1",
    });

    const config = await loadConfig(cwd);
    const openai = config.providers.openai;
    if (!openai) throw new Error("Expected default openai provider");
    const oauthStore = mcpSecretStore(cwd, "docs", "https://mcp.example.com");
    await Promise.all([
      saveConfig(cwd, {
        ...config,
        providers: {
          ...config.providers,
          openai: { ...openai, apiKey: "sk-provider-2" },
        },
      }),
      oauthStore.setMany?.({
        "tokens.https://auth.example.com": JSON.stringify({ access_token: "tok-1" }),
        issuer: "https://auth.example.com",
      }),
    ]);

    const allSecrets = await loadSecrets(cwd);
    expect(allSecrets.openai).toBeDefined();
    expect(allSecrets.anthropic).toBe("sk-anthropic-1");
    expect(await oauthStore.get("issuer")).toBe("https://auth.example.com");
    expect(await oauthStore.get("tokens.https://auth.example.com")).toContain("tok-1");
  });

  test("settings.save 3-way merges top-level sections without clobbering concurrent access or model toggles", async () => {
    let live = defaultConfig();
    const baseline = structuredClone(live);
    const actions = settingsActions(
      () => live,
      async (next) => {
        live = typeof next === "function" ? next() : next;
      },
      () => ({ provider: live.provider, model: live.model }) as AppInfo,
    );

    // Concurrently toggle accessMode and model while settings draft is open.
    await actions.setAccessMode("full");
    const firstProvider = Object.keys(live.providers)[0];
    if (!firstProvider) throw new Error("Expected at least one provider");
    const altModel = Object.keys(live.providers[firstProvider]?.models ?? {})[0] ?? live.model;
    live = { ...live, provider: firstProvider, model: altModel, reasoning: "high" };

    // Save stale draft that only changed loop.maxTurns.
    const draft = structuredClone(baseline);
    draft.loop.maxTurns = 77;
    await actions.saveSettings({ config: draft, baseline });

    expect(live.loop.maxTurns).toBe(77);
    expect(live.permissions?.shell).toBe("allow");
    expect(live.reasoning).toBe("high");
  });
});

describe("D7, D8, D12: Subagents bounded tasks, reasoning forwarding, report forwarding, ApprovalWaiters.dispose", () => {
  test("SubagentTasks bounds completed history, keeps list concise, and clears on dispose", async () => {
    const events: Event[] = [];
    const tasks = new SubagentTasks((e) => events.push(e), 3);
    const runtime = createSubagentRuntime({
      specs: [
        {
          id: "worker",
          name: "Worker",
          description: "test",
          systemPrompt: "test",
          allowedTools: [],
          permissions: [],
          budget: { maxTurns: 1, maxTokens: 500 },
          resultSchema: z.object({ summary: z.string() }),
        },
      ],
      runChild: async (req) => ({
        text: JSON.stringify({
          summary: `done ${String(req.messages[0]?.content ?? "")} ${"a".repeat(700)}`,
        }),
        usage: { input: 1, output: 1, cached: 0 },
      }),
    });
    const invocation = runtime.factory({
      sessionId: "s1",
      cwd: "/tmp",
      signal: new AbortController().signal,
      logDir: "/tmp",
      limits: {
        maxOutputBytes: 1000,
        maxOutputLines: 100,
        bashTimeoutMs: 1000,
        readLimitLines: 100,
      },
      reads: new ReadTracker(),
    });

    const ids: string[] = [];
    for (let i = 0; i < 5; i += 1) {
      const task = tasks.start({ agent: "worker", prompt: `p${i}` }, invocation, "s1", `c${i}`);
      ids.push(task.info.id);
      await task.promise;
    }

    const listed = tasks.list();
    expect(listed).toHaveLength(3);
    expect(tasks.get(ids[0] ?? "")).toBeUndefined();
    expect(tasks.get(ids[4] ?? "")).toBeDefined();
    expect(listed[0]?.result?.summary.length).toBeLessThanOrEqual(500);

    await tasks.dispose();
    expect(tasks.list()).toHaveLength(0);
  });

  test("ApprovalWaiters.dispose cancels timers, unsubscribes listeners, and denies open waiters", async () => {
    const events: Event[] = [];
    const permissions = new PermissionEngine({
      rules: [{ action: "shell", tool: "bash", policy: "ask" }],
    });
    const waiters = new ApprovalWaiters({
      emit: (e) => events.push(e),
      permissions: () => permissions,
      timeoutMs: () => 60_000,
    });
    const gate = waiters.gate("s1");
    const req = {
      action: "shell" as const,
      tool: "bash",
      target: "rm -rf /tmp/x",
      cwd: "/tmp",
      sessionId: "s1",
    };
    const evaluated = permissions.decide(req);
    expect(evaluated.policy).toBe("ask");
    const approvalId = evaluated.approvalId;
    if (!approvalId) throw new Error("Expected approvalId");
    const pendingPromise = gate.wait(
      { id: approvalId, request: req, reason: evaluated.reason },
      new AbortController().signal,
      permissions,
    );
    expect(waiters.pendingIds()).toEqual([approvalId]);

    waiters.dispose();
    const outcome = await pendingPromise;
    expect(outcome).toEqual({ choice: "deny", by: "aborted" });
    expect(waiters.pendingIds()).toEqual([]);
    expect(permissions.pending()).toEqual([]);
  });

  test("session forwards per-run reasoningOverride to subagents and formatSubagentReport forwards reasoning/variant", async () => {
    const cwd = await tempDir();
    let seenParentModel: unknown;
    const runtime = createSubagentRuntime({
      specs: [
        {
          id: "scout",
          name: "Scout",
          description: "test",
          systemPrompt: "test",
          allowedTools: [],
          permissions: [],
          budget: { maxTurns: 2, maxTokens: 1000 },
          resultSchema: z.object({ summary: z.string() }),
        },
      ],
      runChild: async (request) => {
        seenParentModel = request.parentModel;
        return {
          text: JSON.stringify({ summary: "ok" }),
          usage: { input: 1, output: 1, cached: 0 },
        };
      },
    });
    const config = defaultConfig();
    const limits = {
      maxOutputBytes: 50_000,
      maxOutputLines: 2000,
      bashTimeoutMs: 10_000,
      readLimitLines: 2000,
    };
    const session = createSession({
      cwd,
      sessionId: "s_reason",
      provider: scriptedProvider([
        [
          {
            type: "tool_call",
            id: "t1",
            name: "task",
            args: { agent: "scout", prompt: "inspect" },
          },
          { type: "done", reason: "tool_use" },
        ],
        [
          { type: "text", delta: "done" },
          { type: "done", reason: "end" },
        ],
      ]),
      providerId: config.provider,
      model: config.model,
      tools: new ToolRegistry([taskTool], { limits }),
      system: "test",
      limits,
      maxOutputTokens: 1000,
      context: { window: 100_000, reserve: 1000 },
      loop: { maxTurns: 4, continuations: 0, parallelTools: true },
      logDir: (id) => join(cwd, id, "logs"),
      subagentRunnerFactory: subagentModelFactory(runtime.factory, config),
    });
    try {
      await session.send({ type: "run", prompt: "delegate", reasoning: "high" });
      expect(seenParentModel).toMatchObject({ reasoning: "high" });
    } finally {
      await session.dispose();
    }

    // formatSubagentReport forwards reasoning and variant into provider.stream.
    let capturedRequest: ModelRequest | undefined;
    const formatted = await formatSubagentReport({
      request: {
        spec: {
          id: "scout",
          name: "Scout",
          description: "test",
          systemPrompt: "test",
          allowedTools: [],
          permissions: [],
          budget: { maxTurns: 3, maxTokens: 4000 },
          resultSchema: z.object({ summary: z.string() }),
        },
        systemPrompt: "test",
        messages: [{ role: "user", content: "inspect" }],
        allowedTools: [],
        permissions: [],
        budget: { maxTurns: 3, maxTokens: 4000 },
        signal: new AbortController().signal,
        parentModel: { provider: "openai", model: "gpt-5", reasoning: "high", variant: "fast" },
      },
      result: { text: "plain non-json text", usage: { input: 5, output: 5, cached: 0 }, turns: 1 },
      provider: {
        id: "openai",
        model: "gpt-5",
        async *stream(req) {
          capturedRequest = req;
          yield { type: "tool_call", id: "r1", name: "submit_report", args: { summary: "clean" } };
          yield { type: "usage", input: 10, output: 10, cached: 0 };
          yield { type: "done", reason: "tool_use" };
        },
      },
      providerId: "openai",
      model: "gpt-5",
      history: [
        { role: "assistant", content: "plain non-json text", reasoning: "", toolCalls: [] },
      ],
      maxTokens: 1000,
      price: () => 0,
    });
    expect(formatted.error).toBeUndefined();
    expect(capturedRequest?.reasoning).toBe("high");
    expect(capturedRequest?.variant).toBe("fast");
  });
});

describe("D9: Project lock Linux zombie/PID-reuse and concurrent takeover", () => {
  test("parses /proc/<pid>/stat with spaces/parens in comm and detects zombie state", () => {
    const stat = parseLinuxProcStat(
      "42 (my (weird) proc) Z 1 42 42 0 -1 4194304 0 0 0 0 0 0 0 0 20 0 1 0 12345678 0 0",
    );
    expect(stat).toEqual({ state: "Z", startTime: "12345678" });
  });

  test("treats stale lock with mismatched startTime as dead on Linux", async () => {
    if (process.platform !== "linux") return;
    const root = await tempDir("flecten-lock-reuse-");
    const child = Bun.spawn(["sleep", "10"], { stdout: "ignore", stderr: "ignore" });
    try {
      await mkdir(join(root, ".flecten"), { recursive: true });
      await writeFile(
        join(root, ".flecten", "sidecar.lock"),
        JSON.stringify({
          pid: child.pid,
          token: "reused-pid",
          startedAt: "2026-01-01T00:00:00Z",
          startTime: "999999999999999",
        }),
      );
      const lock = await lockProject(root, 0);
      expect(lock.path).toBe(join(root, ".flecten", "sidecar.lock"));
      if (!lock.path) throw new Error("Expected lock path");
      const holder = JSON.parse(await readFile(lock.path, "utf8"));
      expect(holder.pid).toBe(process.pid);
      expect(typeof holder.startTime).toBe("string");
      lock.release();
    } finally {
      child.kill();
    }
  });
});

describe("Item 10: Local voice empty env and workspace-git bounded diff", () => {
  test("localVoiceHome treats empty/whitespace XDG_CACHE_HOME as unset", () => {
    if (process.platform !== "linux") return;
    process.env.FLECTEN_VOICE_HOME = "   ";
    process.env.XDG_CACHE_HOME = "   ";
    const resolved = localVoiceHome();
    expect(
      resolved === join(homedir(), ".cache", "flecten", "voice") ||
        resolved === join(homedir(), ".cache", "liquid-harness", "voice"),
    ).toBe(true);
  });

  test("workspaceGit caps huge diffs at 512 KiB before buffering unbounded output", async () => {
    const cwd = await tempDir("flecten-git-cap-");
    const runGit = (...args: string[]) =>
      Bun.spawnSync(["git", ...args], { cwd, stdout: "pipe", stderr: "pipe" });
    runGit("init");
    runGit("config", "user.email", "test@example.com");
    runGit("config", "user.name", "Test");
    await writeFile(join(cwd, "big.txt"), "initial\n");
    runGit("add", "big.txt");
    runGit("commit", "-m", "init");
    await writeFile(join(cwd, "big.txt"), `${"line-of-text-0123456789\n".repeat(40_000)}`);

    const diff = (await workspaceGit(cwd, {
      action: "diff",
      path: "big.txt",
      staged: false,
    })) as { path: string; text: string; staged: boolean };
    expect(diff.path).toBe("big.txt");
    expect(diff.text.length).toBeLessThanOrEqual(512 * 1024);
    expect(diff.text.length).toBeGreaterThan(100_000);
  });
});
