import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import {
  cleanSmallTaskOutput,
  extractShellCommand,
  SmallTasksRuntime,
  smallTasksTarget,
} from "../../src/app/small-tasks";
import { defaultConfig } from "../../src/config/defaults";
import { type HarnessConfig, HarnessConfigSchema } from "../../src/config/schema";
import type { Event } from "../../src/core/types";
import { DurableEventLog } from "../../src/store/events/envelope";
import {
  listSessions,
  recordSessionEvent,
  renameSession,
  scanSessions,
} from "../../src/store/events/index";
import { sessionPaths } from "../../src/store/paths";

const dirs: string[] = [];
const servers: Array<ReturnType<typeof Bun.serve>> = [];

afterEach(async () => {
  while (servers.length > 0) servers.pop()?.stop(true);
  while (dirs.length > 0) {
    const dir = dirs.pop();
    if (dir) await rm(dir, { recursive: true, force: true });
  }
});

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-small-tasks-"));
  dirs.push(dir);
  return dir;
}

function sseResponse(text: string): Response {
  const body = [
    `data: ${JSON.stringify({ id: "chatcmpl-1", object: "chat.completion.chunk", choices: [{ index: 0, delta: { content: text }, finish_reason: null }] })}\n\n`,
    `data: ${JSON.stringify({ id: "chatcmpl-1", object: "chat.completion.chunk", choices: [{ index: 0, delta: {}, finish_reason: "stop" }], usage: { prompt_tokens: 12, completion_tokens: 4 } })}\n\n`,
    "data: [DONE]\n\n",
  ].join("");
  return new Response(body, { headers: { "content-type": "text/event-stream" } });
}

function configWithSmallTasks(baseUrl: string): HarnessConfig {
  const base = defaultConfig();
  return HarnessConfigSchema.parse({
    ...base,
    provider: "local",
    model: "main-model",
    smallTasks: {
      provider: "helper",
      model: "mini-model",
    },
    providers: {
      local: {
        name: "Local",
        protocol: "openai-chat",
        baseUrl,
        apiKey: "test-key",
        models: {
          "main-model": { name: "Main", context: 128_000, output: 4096, reasoning: false },
        },
      },
      helper: {
        name: "Helper",
        protocol: "openai-chat",
        baseUrl,
        apiKey: "helper-key",
        models: {
          "mini-model": { name: "Mini", context: 32_000, output: 1024, tools: false },
        },
      },
    },
  });
}

describe("smallTasks helpers", () => {
  test("smallTasksTarget resolves configured model and ignores unset/disabled models", () => {
    const base = configWithSmallTasks("http://127.0.0.1:1/v1");
    expect(smallTasksTarget(base)).toEqual({
      provider: "helper",
      model: "mini-model",
      reasoning: "none",
    });

    const unset = { ...base, smallTasks: undefined };
    expect(smallTasksTarget(unset)).toBeUndefined();
  });

  test("cleanSmallTaskOutput strips quotes, markdown ticks, extra lines, and trailing dots", () => {
    expect(cleanSmallTaskOutput('"Check git status."\nExtra line', 80)).toBe("Check git status");
    expect(cleanSmallTaskOutput("`Run unit tests`", 80)).toBe("Run unit tests");
    expect(cleanSmallTaskOutput("  Fix login redirect loop... ", 72)).toBe(
      "Fix login redirect loop",
    );
  });

  test("extractShellCommand handles bash, terminal run, and approval requests", () => {
    expect(
      extractShellCommand({
        type: "tool.started",
        sessionId: "s1",
        call: { id: "c1", name: "bash", args: { command: "git status" } },
      }),
    ).toEqual({ callId: "c1", command: "git status" });

    expect(
      extractShellCommand({
        type: "tool.started",
        sessionId: "s1",
        call: { id: "c2", name: "terminal", args: { operation: "run", command: "bun test" } },
      }),
    ).toEqual({ callId: "c2", command: "bun test" });

    expect(
      extractShellCommand({
        type: "tool.started",
        sessionId: "s1",
        call: { id: "c3", name: "terminal", args: { operation: "read" } },
      }),
    ).toBeUndefined();

    expect(
      extractShellCommand({
        type: "approval.requested",
        sessionId: "s1",
        approval: {
          id: "a1",
          callId: "c4",
          action: "shell",
          tool: "bash",
          target: "rm -rf dist",
          reason: "Needs approval",
          createdAt: 1,
          expiresAt: 1000,
        },
      }),
    ).toEqual({ callId: "c4", command: "rm -rf dist" });
  });
});

describe("SmallTasksRuntime", () => {
  test("explains shell commands regardless of approval and caches identical commands", async () => {
    const cwd = await tempDir();
    const requests: Array<{ model: string; messages: Array<{ role: string; content: string }> }> =
      [];
    const server = Bun.serve({
      port: 0,
      async fetch(req) {
        const body = (await req.json()) as {
          model: string;
          messages: Array<{ role: string; content: string }>;
        };
        requests.push(body);
        return sseResponse("Check repository status");
      },
    });
    servers.push(server);

    const config = configWithSmallTasks(`http://127.0.0.1:${server.port}/v1`);
    const persisted: Event[] = [];
    const published: Event[] = [];
    const runtime = new SmallTasksRuntime({
      config: () => config,
      logs: {
        persist: async (event) => {
          persisted.push(event);
        },
        read: async () => persisted,
        rename: (id, title, source) => renameSession(cwd, id, title, source),
        list: () => listSessions(cwd),
      },
      publish: (event) => published.push(event),
    });

    // Approval + tool.started for the same callId should only request one explanation.
    runtime.note({
      type: "approval.requested",
      sessionId: "s1",
      approval: {
        id: "a1",
        callId: "call_1",
        action: "shell",
        tool: "bash",
        target: "git status -sb",
        reason: "Confirm shell",
        createdAt: 1,
        expiresAt: 9999,
      },
    });
    runtime.note({
      type: "tool.started",
      sessionId: "s1",
      call: { id: "call_1", name: "bash", args: { command: "git status -sb" } },
    });

    await Bun.sleep(60);

    // Worker tool.started with no approval should also be explained and wrapped in worker.event.
    runtime.note({
      type: "worker.event",
      sessionId: "s1",
      event: {
        type: "tool.started",
        sessionId: "s1",
        call: { id: "w_call_2", name: "bash", args: { command: "git status -sb" } },
      },
    });

    await Bun.sleep(60);
    await runtime.dispose();

    // Only 1 upstream request because the second identical command hit the cache.
    expect(requests).toHaveLength(1);
    expect(requests[0]?.model).toBe("mini-model");
    expect(published.filter((e) => e.type === "tool.explained")).toEqual([
      {
        type: "tool.explained",
        sessionId: "s1",
        callId: "call_1",
        explanation: "Check repository status",
      },
    ]);
    expect(
      published.filter((e) => e.type === "worker.event" && e.event.type === "tool.explained"),
    ).toEqual([
      {
        type: "worker.event",
        sessionId: "s1",
        event: {
          type: "tool.explained",
          sessionId: "s1",
          callId: "w_call_2",
          explanation: "Check repository status",
        },
      },
    ]);
  });

  test("generates title on 1st prompt and regenerates on 5th prompt with agent summaries", async () => {
    const cwd = await tempDir();
    const requests: string[] = [];
    const server = Bun.serve({
      port: 0,
      async fetch(req) {
        const body = (await req.json()) as {
          messages: Array<{ role: string; content: string }>;
        };
        const userMessage = body.messages.find((m) => m.role === "user")?.content ?? "";
        requests.push(userMessage);
        if (requests.length === 1) return sseResponse("Initial auth setup");
        return sseResponse("OAuth PKCE login flow");
      },
    });
    servers.push(server);

    const config = configWithSmallTasks(`http://127.0.0.1:${server.port}/v1`);
    const sessionId = "s_titles";
    const log = await DurableEventLog.open(sessionPaths(cwd, sessionId).events, sessionId);
    const events: Event[] = [];
    const published: Event[] = [];

    const persist = async (event: Event) => {
      events.push(event);
      await log.append(event, { fsync: true });
      await recordSessionEvent(cwd, event);
    };

    const runtime = new SmallTasksRuntime({
      config: () => config,
      logs: {
        persist,
        read: async () => [...events],
        rename: (id, title, source) => renameSession(cwd, id, title, source),
        list: () => listSessions(cwd),
      },
      publish: (event) => published.push(event),
    });

    for (let i = 1; i <= 5; i += 1) {
      const startEvent: Event = {
        type: "session.started",
        sessionId,
        provider: "local",
        model: "main-model",
        prompt: `Prompt ${i}: build oauth login step ${i}`,
      };
      await persist(startEvent);
      runtime.note(startEvent);
      await Bun.sleep(40);

      if (i < 5) {
        const finishMsg: Event = {
          type: "message.finished",
          sessionId,
          text: `Completed step ${i}`,
          reasoning: "",
          toolCalls: [],
          summary: `Implemented OAuth step ${i}`,
        };
        await persist(finishMsg);
      }
    }

    await Bun.sleep(80);
    await runtime.dispose();
    await log.close();

    expect(requests).toHaveLength(2);
    expect(requests[1]).toContain("Agent summaries:");
    expect(requests[1]).toContain("Implemented OAuth step 4");
    expect(requests[1]).toContain("Prompt 5: build oauth login step 5");

    const sessions = await listSessions(cwd);
    expect(sessions[0]?.title).toBe("OAuth PKCE login flow");
    expect(sessions[0]?.customTitle).toBeUndefined();

    const scanned = await scanSessions(cwd);
    expect(scanned[0]?.title).toBe("OAuth PKCE login flow");
  });

  test("does not regenerate title on 5th prompt if user manually renamed the session", async () => {
    const cwd = await tempDir();
    const requests: string[] = [];
    const server = Bun.serve({
      port: 0,
      async fetch(req) {
        const body = (await req.json()) as {
          messages: Array<{ role: string; content: string }>;
        };
        requests.push(body.messages.find((m) => m.role === "user")?.content ?? "");
        return sseResponse("Auto generated title");
      },
    });
    servers.push(server);

    const config = configWithSmallTasks(`http://127.0.0.1:${server.port}/v1`);
    const sessionId = "s_manual";
    const log = await DurableEventLog.open(sessionPaths(cwd, sessionId).events, sessionId);
    const events: Event[] = [];

    const persist = async (event: Event) => {
      events.push(event);
      await log.append(event, { fsync: true });
      await recordSessionEvent(cwd, event);
    };

    const runtime = new SmallTasksRuntime({
      config: () => config,
      logs: {
        persist,
        read: async () => [...events],
        rename: (id, title, source) => renameSession(cwd, id, title, source),
        list: () => listSessions(cwd),
      },
      publish: () => undefined,
    });

    for (let i = 1; i <= 5; i += 1) {
      const startEvent: Event = {
        type: "session.started",
        sessionId,
        provider: "local",
        model: "main-model",
        prompt: `Prompt ${i}`,
      };
      await persist(startEvent);
      runtime.note(startEvent);
      await Bun.sleep(40);

      if (i === 2) {
        await renameSession(cwd, sessionId, "My custom title", "user");
        runtime.markCustomTitle(sessionId);
        await persist({
          type: "session.titled",
          sessionId,
          title: "My custom title",
          source: "user",
        });
      }
    }

    await Bun.sleep(80);
    await runtime.dispose();
    await log.close();

    // Only the 1st prompt called the model; 5th prompt skipped regeneration.
    expect(requests).toHaveLength(1);
    const sessions = await listSessions(cwd);
    expect(sessions[0]?.title).toBe("My custom title");
    expect(sessions[0]?.customTitle).toBe(true);

    const scanned = await scanSessions(cwd);
    expect(scanned[0]?.title).toBe("My custom title");
    expect(scanned[0]?.customTitle).toBe(true);
  });
});

test("builds a VR scene in one tool-free request and records its usage in the chat", async () => {
  const cwd = await tempDir();
  const requests: Record<string, unknown>[] = [];
  const server = Bun.serve({
    port: 0,
    async fetch(req) {
      requests.push((await req.json()) as Record<string, unknown>);
      return sseResponse("A table scene.\n\n```js\nplaceCube();\n```\n\n```js\nignored();\n```");
    },
  });
  servers.push(server);
  const config = configWithSmallTasks(`http://127.0.0.1:${server.port}/v1`);
  await Bun.write(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      ...config,
      useDefaults: false,
      catalog: { autoRefresh: false },
      conversation: { enabled: false },
      vr: { scene: { provider: "helper", model: "mini-model" } },
    }),
  );
  const app = await createAppService(cwd, null);
  try {
    const handlers = createHandlers(app, () => undefined);
    const events: Event[] = [];
    app.session.subscribe((event) => events.push(event));
    const sessionId = "s_vr_scene";
    expect(
      await handlers["vr.scene"]({
        type: "vr.scene",
        id: crypto.randomUUID(),
        sessionId,
        question: "Show a cube.",
        answer: "Here it is.",
        previous: { code: "oldCube();", error: "Unknown function." },
        language: "en-GB",
      }),
    ).toEqual({ scene: { code: "placeCube();" } });
    const prompt = await Bun.file(join(import.meta.dir, "../../prompts/vr-scene.md")).text();
    expect(requests).toHaveLength(1);
    expect(requests[0]).toMatchObject({
      model: "mini-model",
      max_tokens: 1024,
      messages: [
        { role: "system", content: prompt.trim() },
        {
          role: "user",
          content:
            "## The person said\n\nShow a cube.\n\n## You answered\n\nHere it is." +
            "\n\n## Your previous scene\n\n```js\noldCube();\n```\n\n## It failed with" +
            "\n\nUnknown function.\n\n## Language\n\nen-GB",
        },
      ],
    });
    expect(requests[0]?.tools).toBeUndefined();
    expect(events).toContainEqual(
      expect.objectContaining({
        type: "usage",
        purpose: "vr_scene",
        sessionId,
        model: "mini-model",
      }),
    );
    expect(events).toContainEqual(
      expect.objectContaining({
        type: "task.budget",
        sessionId,
        budget: expect.objectContaining({
          spent: expect.objectContaining({ tokens: 16 }),
        }),
      }),
    );
  } finally {
    await app.dispose();
  }
});
