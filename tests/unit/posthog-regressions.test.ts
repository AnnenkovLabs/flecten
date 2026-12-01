import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { providerOps } from "../../src/app/provider-ops";
import { workerTool } from "../../src/app/worker-tool";
import { HarnessConfigSchema } from "../../src/config/schema";
import { executeCalls } from "../../src/core/loop/tools";
import type { ToolResult } from "../../src/core/types";
import { MissingKeyError } from "../../src/errors";
import { trackCommandTelemetry } from "../../src/observability/telemetry-commands";
import {
  classifyFailure,
  classifyToolFailureDetail,
} from "../../src/observability/telemetry-errors";
import { normalizeToolName } from "../../src/observability/telemetry-sanitize";
import { TelemetryTracker } from "../../src/observability/telemetry-tracker";
import { providerAttempt } from "../../src/providers/attempt";
import { normalizeEffort } from "../../src/providers/compat";
import { discoverProvider } from "../../src/providers/discovery";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import { buildResponsesBody } from "../../src/providers/openai-responses-body";
import { TransportError } from "../../src/providers/transport";
import type { ModelEvent } from "../../src/providers/types";
import { SandboxPolicy } from "../../src/security/sandbox";
import { readTool } from "../../src/tools/read/tool";
import { ToolRegistry } from "../../src/tools/registry";
import { repairToolInput } from "../../src/tools/repair";
import { NAME_ALIASES } from "../../src/tools/repair/aliases";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { runWebFetch } from "../../src/tools/web/run";
import { RunStore } from "../../ui/src/lib/run.svelte";
import type { AgentCommand, AgentEvent, AgentInfo } from "../../ui/src/lib/types";
import { collect, request, servers, stopServers } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

const require = createRequire(import.meta.url);
const { createShellTelemetry } = require("../../shell/telemetry.mjs") as {
  createShellTelemetry(options: { sendToAgent: (command: unknown) => void; packaged: boolean }): {
    onStatus(message: { update?: { channel?: string } }): void;
    onRendererGone(reason: string, exitCode?: number): void;
  };
};

const tempDirs: string[] = [];
const originalWindow = globalThis.window;

afterEach(async () => {
  stopServers();
  globalThis.window = originalWindow;
  await Promise.all(tempDirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function makeTempDir(prefix: string): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), prefix));
  tempDirs.push(dir);
  return dir;
}

describe("PostHog telemetry and runtime bug regressions", () => {
  test("ignores clean-exit renderer teardown while still reporting real crashes", () => {
    const sent: Array<{ event: string; properties: Record<string, unknown> }> = [];
    const shell = createShellTelemetry({
      sendToAgent: (cmd) => sent.push(cmd as (typeof sent)[number]),
      packaged: false,
    });
    shell.onStatus({ update: { channel: "stable" } });
    shell.onRendererGone("clean-exit", 0);
    expect(sent).toHaveLength(0);
    shell.onRendererGone("crashed", 139);
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({
      event: "app.crashed",
      properties: { source: "renderer", error_name: "crashed", exit_code: 139 },
    });
  });

  test("providerAttempt counts fallback output bytes and classifies AbortError as aborted", async () => {
    async function* geminiLike(): AsyncGenerator<ModelEvent> {
      yield { type: "text", delta: "Hello world" };
      yield { type: "usage", input: 10, output: 3, cached: 0 };
      yield { type: "done", reason: "end" };
    }
    const events = await collect(
      providerAttempt(geminiLike(), {
        provider: "google",
        model: "gemini-2.5-pro",
        protocol: "gemini",
      }),
    );
    const done = events.at(-1);
    expect(done?.type).toBe("done");
    expect(done?.type === "done" ? done.response : undefined).toMatchObject({
      status: "complete",
      outcome: "end",
      frames: 2,
      textBytes: 11,
      usage: "reported",
    });

    async function* abortingStream(): AsyncGenerator<ModelEvent> {
      yield { type: "text", delta: "partial" };
      throw new DOMException("The operation was aborted.", "AbortError");
    }
    const abortedEvents: ModelEvent[] = [];
    await expect(
      (async () => {
        for await (const ev of providerAttempt(abortingStream(), {
          provider: "custom",
          model: "custom",
          protocol: "openai-chat",
        })) {
          abortedEvents.push(ev);
        }
      })(),
    ).rejects.toThrow();
    expect(abortedEvents.at(-1)).toMatchObject({
      type: "response",
      response: { status: "failed", outcome: "aborted", textBytes: 7 },
    });
  });

  test("telemetry skips false failures for missing usage, aborted turns, local cooldowns, and idle stops", () => {
    const tracker = new TelemetryTracker();
    const config = HarnessConfigSchema.parse({ provider: "openai", model: "gpt-5.1" });
    const captured: Array<{ event: string; properties: Record<string, unknown> }> = [];
    const emit = (event: string, properties: Record<string, unknown>) =>
      captured.push({ event, properties });

    // Idle stop with no active runs must not emit bogus run.stopped.
    trackCommandTelemetry(
      tracker,
      { type: "stop", mode: "graceful" },
      { ok: true, durationMs: 1 },
      emit,
      config,
    );
    expect(captured.filter((e) => e.event === "run.stopped")).toHaveLength(0);

    tracker.handleEvent(
      {
        type: "session.started",
        sessionId: "s1",
        provider: "openai",
        model: "gpt-5.1",
        prompt: "hi",
      },
      emit,
      config,
    );
    // Successful response without usage receipt must NOT emit provider.response.failed.
    tracker.handleEvent(
      {
        type: "provider.response",
        sessionId: "s1",
        response: {
          protocol: "openai-chat",
          status: "complete",
          outcome: "tool_use",
          frames: 4,
          invalidFrames: 0,
          unsupportedFrames: 0,
          textBytes: 0,
          reasoningBytes: 0,
          toolCalls: 1,
          usage: "missing",
          terminal: true,
          durationMs: 250,
        },
      },
      emit,
      config,
    );
    // Aborted response and unrequested cooldown response must NOT emit provider.response.failed.
    for (const extra of [
      { outcome: "aborted", requested: true },
      { outcome: "http", requested: false },
    ]) {
      tracker.handleEvent(
        {
          type: "provider.response",
          sessionId: "s1",
          response: {
            protocol: "openai-chat",
            status: "failed",
            outcome: extra.outcome,
            requested: extra.requested,
            frames: 0,
            invalidFrames: 0,
            unsupportedFrames: 0,
            textBytes: 0,
            reasoningBytes: 0,
            toolCalls: 0,
            usage: "missing",
            terminal: false,
            durationMs: 0,
          },
        },
        emit,
        config,
      );
    }
    // Aborted tool result emits tool.executed with error_kind="aborted" but NOT tool.failed.
    tracker.handleEvent(
      {
        type: "tool.finished",
        sessionId: "s1",
        call: { id: "c1", name: "read", args: {} },
        result: {
          ok: false,
          output: "",
          error: "stopped",
          data: { errorKind: "aborted", aborted: true },
        },
      },
      emit,
      config,
    );
    expect(captured.filter((e) => e.event === "provider.response.failed")).toHaveLength(0);
    expect(captured.filter((e) => e.event === "tool.failed")).toHaveLength(0);
    expect(captured.find((e) => e.event === "tool.executed")?.properties).toMatchObject({
      tool: "read",
      ok: false,
      error_kind: "aborted",
    });
    expect(normalizeToolName("worker")).toBe("worker");
    expect(normalizeToolName("criterion")).toBe("criterion");
    expect(normalizeToolName("ask_talker")).toBe("ask_talker");
    expect(normalizeToolName("batch_exec")).toBe("batch_exec");
  });

  test("graceful stop tags unstarted pending tool calls as aborted instead of execution_error", async () => {
    const cwd = await makeTempDir("flecten-stop-tool-");
    const stopController = new AbortController();
    stopController.abort();
    const results: ToolResult[] = [];
    const limits = {
      maxOutputBytes: 10_000,
      maxOutputLines: 100,
      bashTimeoutMs: 5_000,
      readLimitLines: 100,
    };
    await executeCalls(
      [{ id: "c1", name: "read", args: { path: "missing.ts" } }],
      {
        tools: new ToolRegistry([readTool()], { limits }),
        toolContext: { cwd, logDir: cwd, sessionId: "s1", limits, reads: new ReadTracker() },
        signal: new AbortController().signal,
        stopSignal: stopController.signal,
        parallelTools: false,
      },
      () => {},
      results,
    );
    expect(results).toHaveLength(1);
    expect(classifyToolFailureDetail(results[0] as ToolResult)).toEqual({ error_kind: "aborted" });
  });

  test("OpenAI adapters preserve max when supported and RunModels drops unsupported reasoning", async () => {
    expect(
      normalizeEffort("max", {
        name: "GPT-5.6",
        reasoning: true,
        reasoningLevels: ["none", "low", "medium", "high", "xhigh", "max"],
      }),
    ).toBe("max");
    expect(
      normalizeEffort("max", {
        name: "No Max Model",
        reasoning: true,
        reasoningLevels: ["low", "medium", "high"],
      }),
    ).toBe("high");

    const responsesBody = buildResponsesBody(
      { ...request(), model: "gpt-5.6", reasoning: "max" },
      runtime("https://offline.invalid/v1", {
        protocol: "openai-responses",
        models: {
          "gpt-5.6": {
            name: "GPT-5.6",
            reasoning: true,
            reasoningLevels: ["none", "low", "medium", "high", "xhigh", "max"],
          },
        },
      }),
      () => {},
    );
    expect(responsesBody.reasoning).toMatchObject({ effort: "max" });

    const info: AgentInfo = {
      cwd: "/p",
      project: "P",
      branch: "main",
      user: "U",
      provider: "relay",
      model: "reasoner",
      contextWindow: 128000,
      maxOutputTokens: 4096,
      providers: [
        {
          id: "relay",
          name: "Relay",
          protocol: "openai-chat",
          baseUrl: "http://localhost",
          apiKeySet: true,
          active: true,
          models: {
            reasoner: { reasoning: true, reasoningLevels: ["low", "high", "max"] },
            plain: { reasoning: false },
          },
        },
      ],
    };
    const listeners = new Set<(event: AgentEvent) => void>();
    globalThis.window = Object.assign(new EventTarget(), {
      desktop: {
        agent: {
          onEvent(fn: (ev: AgentEvent) => void) {
            listeners.add(fn);
            return () => listeners.delete(fn);
          },
          send(cmd: AgentCommand) {
            queueMicrotask(() => {
              if (cmd.type === "model.set") {
                const nextInfo: AgentInfo = {
                  ...info,
                  provider: cmd.provider,
                  model: cmd.model,
                  ...(cmd.sessionId ? { sessionId: cmd.sessionId } : {}),
                  ...(cmd.reasoning ? { reasoning: cmd.reasoning } : {}),
                };
                for (const fn of listeners)
                  fn({ type: "response", requestId: cmd.requestId, ok: true, info: nextInfo });
              }
            });
          },
        },
      },
    }) as unknown as Window & typeof globalThis;
    const store = new RunStore();
    store.handle({ type: "status", ...info });
    store.setReasoning("max");
    await store.modelChange;
    await store.setModel("relay", "plain");
    expect(store.reasoning).toBe("auto");
  });

  test("chat stream accepts case-insensitive aliases and trimmed tool names, and worker repairs brief alias", async () => {
    const server = Bun.serve({
      port: 0,
      fetch() {
        const sse = [
          'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":" WebFetch ","arguments":"{\\"url\\":\\"https://example.com\\"}"}}]},"finish_reason":"tool_calls"}]}',
          "data: [DONE]",
          "",
        ].join("\n\n");
        return new Response(sse, { headers: { "content-type": "text/event-stream" } });
      },
    });
    servers.push(server);
    const provider = createOpenAiChat(runtime(`http://127.0.0.1:${server.port}/v1`));
    const events = await collect(
      provider.stream(
        {
          ...request(),
          tools: [{ name: "web_fetch", description: "fetch", parameters: { type: "object" } }],
          toolAliases: NAME_ALIASES,
        },
        new AbortController().signal,
      ),
    );
    expect(events).toContainEqual({
      type: "tool_call",
      id: "c1",
      name: "WebFetch",
      args: { url: "https://example.com" },
    });

    const tool = workerTool(async () => ({}));
    const repaired = repairToolInput(tool, { operation: "start", brief: "Implement feature" });
    expect(repaired.correction).toBeUndefined();
    expect(repaired.input).toEqual({ operation: "start", task: "Implement feature" });
  });

  test("actualizeProvider checks API key before syncing catalog and discovery throws typed TransportError", async () => {
    const cwd = await makeTempDir("flecten-actualize-");
    const config = HarnessConfigSchema.parse({
      provider: "openai",
      model: "gpt-5.1",
      providers: {
        openai: {
          name: "OpenAI",
          protocol: "openai-responses",
          baseUrl: "https://api.openai.com/v1",
          apiKeyEnv: "NONEXISTENT_FLECTEN_TEST_KEY_99999",
          models: { "gpt-5.1": { name: "GPT-5.1" } },
        },
      },
    });
    const ops = providerOps({
      cwd,
      config: () => config,
      commit: async () => {},
      info: () => ({}) as never,
    });
    const started = performance.now();
    await expect(ops.actualizeProvider("openai")).rejects.toBeInstanceOf(MissingKeyError);
    expect(performance.now() - started).toBeLessThan(1000);

    const server = Bun.serve({
      port: 0,
      fetch() {
        return new Response("Unauthorized", { status: 401 });
      },
    });
    servers.push(server);
    const err = await discoverProvider(cwd, {
      protocol: "auto",
      baseUrl: `http://127.0.0.1:${server.port}`,
    }).catch((caught: unknown) => caught);
    expect(err).toBeInstanceOf(TransportError);
    expect(classifyFailure(err)).toMatchObject({ error_kind: "transport_http", http_status: 401 });
  });

  test("runWebFetch populates structured failure data for HTTP status and sandbox blocks", async () => {
    const cwd = await makeTempDir("flecten-webfetch-");
    const server = Bun.serve({
      port: 0,
      fetch() {
        return new Response("Not found", { status: 404 });
      },
    });
    servers.push(server);
    const limits = {
      maxOutputBytes: 10_000,
      maxOutputLines: 100,
      bashTimeoutMs: 5_000,
      readLimitLines: 100,
    };
    const ctx = {
      cwd,
      logDir: cwd,
      sessionId: "s1",
      signal: new AbortController().signal,
      limits,
      reads: new ReadTracker(),
    };

    const missing = await runWebFetch({ url: `http://127.0.0.1:${server.port}/missing` }, ctx);
    expect(classifyToolFailureDetail(missing)).toEqual({ error_kind: "client", http_status: 404 });

    const sandbox = new SandboxPolicy({ workspaceRoot: cwd, allowNetwork: false });
    const denied = await runWebFetch({ url: "https://example.com/" }, { ...ctx, sandbox });
    expect(classifyToolFailureDetail(denied)).toEqual({ error_kind: "sandbox" });
  });
});
