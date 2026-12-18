import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { subagentChildRunner } from "../../src/app/subagent-child";
import { defaultConfig } from "../../src/config/defaults";
import { createSession } from "../../src/core/session/session";
import { exploreSubagent } from "../../src/core/subagents/builtin";
import type { Event, RunResult } from "../../src/core/types";
import { providerAttempt } from "../../src/providers/attempt";
import { createFailoverProvider } from "../../src/providers/failover";
import { createGemini } from "../../src/providers/gemini";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import type { ModelProvider, ModelRequest } from "../../src/providers/types";
import { CheckpointStore } from "../../src/store/checkpoints";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { runtime } from "../helpers/runtime";

const dirs: string[] = [];
afterEach(async () => {
  for (const dir of dirs.splice(0)) await rm(dir, { recursive: true, force: true });
});

const answer = (content: string) => ({ choices: [{ delta: { content }, finish_reason: "stop" }] });
const calls = (...names: string[]) => ({
  choices: [
    {
      delta: {
        content: "discard this draft",
        tool_calls: names.map((name, index) => ({
          index,
          id: `call-${index}`,
          function: { name, arguments: '{"path":"a.ts"}' },
        })),
      },
      finish_reason: "tool_calls",
    },
  ],
});
const usage = { usage: { prompt_tokens: 10, completion_tokens: 4 } };
const unknown = calls("read", "never_available");
const report = JSON.stringify({ summary: "Checked", files: [], findings: [], openQuestions: [] });

async function fixture(replies: unknown[][], gemini = false) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-output-recovery-"));
  dirs.push(cwd);
  const config = defaultConfig();
  const tools = new ToolRegistry(builtinTools(), { limits: config.tools });
  const requests: ModelRequest[] = [];
  const events: Event[] = [];
  const target = runtime("https://offline.invalid/v1");
  target.fetch = async () => {
    const frames = replies.shift();
    if (!frames) throw new Error("Unexpected extra request");
    const body = frames
      .map((frame) => `data: ${typeof frame === "string" ? frame : JSON.stringify(frame)}\n\n`)
      .join("");
    return new Response(body + (gemini ? "" : "data: [DONE]\n\n"), {
      headers: { "content-type": "text/event-stream" },
    });
  };
  const adapter = gemini ? createGemini(target) : createOpenAiChat(target);
  const route = { provider: "offline", model: "test" };
  const source: ModelProvider = {
    ...adapter,
    stream(request, signal) {
      requests.push(structuredClone(request));
      return providerAttempt(adapter.stream(request, signal), { ...route, protocol: adapter.id });
    },
  };
  const provider = createFailoverProvider({
    primary: route,
    plan: () => [route],
    resolve: () => source,
    config: { providers: [], enabled: true, failureThreshold: 1 },
  });
  async function run(maxTokens?: number) {
    const session = createSession({
      cwd,
      provider,
      tools,
      system: "test",
      model: route.model,
      providerId: route.provider,
      limits: config.tools,
      maxOutputTokens: 1000,
      context: { window: 100_000, reserve: 1000 },
      budgets: { maxTokens },
      loop: { maxTurns: 1, continuations: 0, parallelTools: true },
      logDir: () => join(cwd, "logs"),
    });
    session.subscribe((event) => {
      events.push(event);
    });
    try {
      const result = (await session.send({
        type: "run",
        prompt: "Check the project",
      })) as RunResult;
      return { result, history: session.getHistory() };
    } finally {
      await session.dispose();
    }
  }
  return { run, requests, events, cwd, config, provider, tools };
}

test("Chat discards mixed calls as a unit, corrects two different failures and accounts all attempts", async () => {
  const f = await fixture([
    [unknown, usage],
    [usage, "{bad"],
    [answer("Recovered"), usage],
  ]);
  const { result, history } = await f.run();
  expect(result).toMatchObject({ stopReason: "end", turns: 1, usage: { input: 30, output: 12 } });
  expect(f.requests).toHaveLength(3);
  expect(f.requests[1]?.messages.at(-1)).toMatchObject({ synthetic: true, ephemeral: true });
  expect(f.requests[1]?.messages.at(-1)?.content).toContain("read");
  expect(f.requests[2]?.parallelToolCalls).toBe(false);
  expect(f.requests[2]?.messages.at(-1)?.content).toContain("at most one");
  expect(f.requests[2]?.messages).toHaveLength(f.requests[1]?.messages.length ?? 0);
  expect(JSON.stringify(f.requests)).not.toContain("never_available");
  expect(JSON.stringify(history)).not.toContain("discard this draft");
  expect(history.some((m) => m.role === "user" && m.ephemeral)).toBe(false);
  expect(f.events.some((e) => e.type === "tool.started" || e.type === "error")).toBe(false);
  expect(f.events.filter((e) => e.type === "provider.retry").map((e) => e.reason)).toEqual([
    "unknown_tool_call",
    "malformed_json",
  ]);
  expect(f.events.filter((e) => e.type === "provider.response")).toHaveLength(3);
  expect(f.events.filter((e) => e.type === "message.reset")).toHaveLength(1);
});

test("real restricted child corrects an unavailable tool without repeating the assignment", async () => {
  const f = await fixture([
    [unknown, usage],
    [answer(report), usage],
  ]);
  const run = subagentChildRunner({
    cwd: f.cwd,
    config: () => f.config,
    provider: () => f.provider,
    tools: () => f.tools,
    trusted: () => false,
    checkpoints: new CheckpointStore({ cwd: f.cwd }),
    shellCheckpoints: () => undefined,
    sandbox: () => undefined,
    osSandbox: () => undefined,
  });
  const result = await run({
    spec: exploreSubagent,
    systemPrompt: exploreSubagent.systemPrompt,
    permissions: exploreSubagent.permissions,
    allowedTools: ["read"],
    messages: [{ role: "user", content: "Check a.ts" }],
    signal: new AbortController().signal,
    budget: { maxTurns: 1 },
    onEvent: (event) => f.events.push(event),
  });
  expect(result.error).toBeUndefined();
  expect(result).toMatchObject({
    text: report,
    turns: 1,
    toolCalls: [],
    usage: { input: 20, output: 8 },
  });
  expect(f.requests[1]?.messages.at(-1)?.content).toContain(
    "Available tools for this request: read.",
  );
  expect(f.events.filter((e) => e.type === "provider.retry")).toHaveLength(1);
});

test("a rejected output that exhausted the token budget cannot start another attempt", async () => {
  const f = await fixture([[unknown, usage]]);
  const { result } = await f.run(14);
  expect(result.stopReason).toBe("budget");
  expect(f.requests).toHaveLength(1);
  expect(f.events.some((e) => e.type === "error" || e.type === "provider.retry")).toBe(false);
});

test("switching error kinds cannot keep a turn alive indefinitely", async () => {
  const f = await fixture([
    [unknown],
    [{ choices: [{ delta: { reasoning_content: "internal" } }] }],
    [calls()],
  ]);
  const { result } = await f.run();
  expect(result.stopReason).toBe("error");
  expect(result.summary).toContain("missing_tool_call");
  expect(f.requests).toHaveLength(3);
  expect(f.events.filter((e) => e.type === "provider.retry")).toHaveLength(2);
});

for (const finish of ["content_filter", "refusal", "unknown_finish"]) {
  test(`does not retry ${finish}`, async () => {
    const f = await fixture([[{ choices: [{ delta: {}, finish_reason: finish }] }]]);
    expect((await f.run()).result.stopReason).toBe("error");
    expect(f.requests).toHaveLength(1);
  });
}

test("Gemini corrects malformed and unexpected calls without committing a partial batch", async () => {
  const f = await fixture(
    ["MALFORMED_FUNCTION_CALL", "UNEXPECTED_TOOL_CALL", "STOP"].map((finishReason) => [
      {
        candidates: [{ finishReason, content: { parts: [{ text: "answer" }] } }],
      },
    ]),
    true,
  );
  expect((await f.run()).result.stopReason).toBe("end");
  expect(f.requests).toHaveLength(3);
  expect(f.events.filter((e) => e.type === "message.finished")).toHaveLength(1);
});
