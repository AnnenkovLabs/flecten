import { afterEach, beforeEach, expect, setSystemTime, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { subagentChildRunner } from "../../src/app/subagent-child";
import { defaultConfig } from "../../src/config/defaults";
import { buildPrompt } from "../../src/core/prompt";
import { createSession, type SessionOptions } from "../../src/core/session/session";
import { createSubagentRuntime } from "../../src/core/subagents/factory";
import type { Event } from "../../src/core/types";
import { eventSchema } from "../../src/core/types/event-schema";
import type { ModelEvent } from "../../src/providers/types";
import { CheckpointStore } from "../../src/store/checkpoints";
import { replayMessages } from "../../src/store/events/replay";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";

const zone = process.env.TZ;
const directories: string[] = [];
const limits = defaultConfig().tools;

beforeEach(() => {
  process.env.TZ = "Europe/Helsinki";
});
afterEach(async () => {
  if (zone === undefined) delete process.env.TZ;
  else process.env.TZ = zone;
  setSystemTime();
  await Promise.all(
    directories.splice(0).map((path) => rm(path, { recursive: true, force: true })),
  );
});

const text = (value: string): ModelEvent[] => [
  { type: "text", delta: value },
  { type: "done", reason: "end" },
];
const calls = (...items: [string, unknown][]): ModelEvent[] => [
  ...items.map(
    ([name, args], index): ModelEvent => ({ type: "tool_call", id: `c${index}`, name, args }),
  ),
  { type: "done", reason: "tool_use" },
];

async function directory() {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-time-"));
  directories.push(cwd);
  await Bun.write(join(cwd, "a.txt"), "alpha");
  return cwd;
}

async function fixture(scripts: ModelEvent[][], extra: Partial<SessionOptions> = {}) {
  const cwd = await directory();
  const provider = scriptedProvider(scripts);
  const events: Event[] = [];
  const session = createSession({
    cwd,
    provider,
    providerId: provider.id,
    model: provider.model,
    system: "Frozen prompt.",
    limits,
    tools: new ToolRegistry(builtinTools(), { limits }),
    maxOutputTokens: 1000,
    context: { window: 100_000, reserve: 1000 },
    loop: { maxTurns: 6, continuations: 0, parallelTools: true },
    logDir: () => join(cwd, "logs"),
    ...extra,
  });
  session.subscribe((event) => events.push(event));
  return { cwd, session, provider, events };
}

test("the system prompt names the user's day and zone instead of UTC", async () => {
  setSystemTime(new Date("2026-12-18T23:04:00Z"));
  const { system } = await buildPrompt(await directory());
  expect(system).toContain("Date: Saturday, 2026-12-19");
  expect(system).toContain("User time zone: Europe/Helsinki (UTC+02:00)");
});

test("a chat left open past midnight learns the new date with the next message", async () => {
  setSystemTime(new Date("2026-12-18T21:00:00Z"));
  const f = await fixture([
    text("<summary>One.</summary>"),
    text("<summary>Two.</summary>"),
    text("<summary>Three.</summary>"),
  ]);
  try {
    await f.session.send({ type: "run", sessionId: "s_time", prompt: "first" });
    setSystemTime(new Date("2026-12-21T10:00:00Z"));
    await f.session.send({ type: "run", sessionId: "s_time", prompt: "second" });
    await f.session.send({ type: "run", sessionId: "s_time", prompt: "third" });
    const [first, second, third] = f.provider.requests;
    expect(second?.messages.at(-1)?.content).toBe(
      [
        "second",
        "Message time: 2026-12-21 12:00 in the user's time zone, Europe/Helsinki (UTC+02:00). The previous message came 2 days 13 hours earlier. The date has changed since the previous message: today is Monday, 2026-12-21. Earlier dates in this conversation and in the system prompt are out of date.",
      ].join("\n\n"),
    );
    expect(third?.messages.at(-1)?.content).not.toContain("The date has changed");
    // Nothing before the new message moved, so the provider keeps its prompt cache.
    expect(second?.system).toBe(first?.system);
    expect(second?.messages.slice(0, 1)).toEqual(first?.messages);
    expect(f.events.find((event) => event.type === "session.started")).toMatchObject({
      prompt: "first",
      time: { sentAt: Date.parse("2026-12-18T21:00:00Z") },
    });
  } finally {
    await f.session.dispose();
  }
});

test("a single run sees its limit before it starts and the time left after every tool batch", async () => {
  setSystemTime(new Date("2026-12-18T21:00:00Z"));
  const f = await fixture(
    [
      calls(["read", { path: "a.txt" }], ["read", { path: "missing.txt" }]),
      text("<summary>Done.</summary>"),
    ],
    { budgets: { maxWallClockMs: 600_000 } },
  );
  try {
    await f.session.send({ type: "run", sessionId: "s_time", prompt: "look" });
    const [first, second] = f.provider.requests;
    expect(first?.messages[0]?.content).toContain(
      "This run may take up to 10 minutes, until 2026-12-18 23:10",
    );
    const results = second?.messages.filter((message) => message.role === "tool") ?? [];
    expect(results).toHaveLength(2);
    expect(results[0]?.content).not.toContain("[time:");
    expect(results[1]?.content).toContain("[time: now=2026-12-18 23:00, elapsed=0s, left=");
    expect(results[1]?.content).toEndWith("mode=standard]");
  } finally {
    await f.session.dispose();
  }
});

test("a reopened chat replays the same times byte for byte", async () => {
  const f = await fixture([
    calls(["read", { path: "a.txt" }]),
    text("<summary>Read.</summary>"),
    text("<summary>Again.</summary>"),
  ]);
  try {
    await f.session.send({ type: "run", sessionId: "s_time", prompt: "look" });
    await f.session.send({ type: "run", sessionId: "s_time", prompt: "again" });
    const saved = f.events.map((event, index) => ({
      seq: index + 1,
      event: eventSchema.parse(JSON.parse(JSON.stringify(event))) as Event,
    }));
    expect(replayMessages(saved).messages).toEqual([...f.session.getHistory()]);
  } finally {
    await f.session.dispose();
  }
});

test("a message queued behind a busy run says how long it waited", async () => {
  setSystemTime(new Date("2026-12-18T21:00:00Z"));
  const f = await fixture([text("<summary>One.</summary>"), text("<summary>Two.</summary>")]);
  try {
    const off = f.session.subscribe((event) => {
      if (event.type === "message.finished") setSystemTime(new Date("2026-12-18T21:25:00Z"));
    });
    const finished = Promise.withResolvers<void>();
    let count = 0;
    f.session.subscribe((event) => {
      if (event.type === "session.finished" && ++count === 2) finished.resolve();
    });
    const running = f.session.send({ type: "run", sessionId: "s_time", prompt: "first" });
    await f.session.send({ type: "queue.add", id: "q1", text: "later" });
    await running;
    await finished.promise;
    off();
    expect(f.provider.requests[1]?.messages.at(-1)?.content).toContain(
      "It was written 25 minutes before it reached you.",
    );
  } finally {
    await f.session.dispose();
  }
});

test("a subagent works inside the time its parent has left", async () => {
  const cwd = await directory();
  const config = defaultConfig();
  const child = scriptedProvider([
    calls(["read", { path: "a.txt" }]),
    text(JSON.stringify({ summary: "Looked." })),
  ]);
  const registry = new ToolRegistry(builtinTools(), { limits });
  const runtime = createSubagentRuntime({
    specs: [
      {
        id: "scout",
        name: "Scout",
        description: "Looks.",
        systemPrompt: "Look.",
        allowedTools: ["read"],
        permissions: [{ action: "read", policy: "allow" }],
        budget: {},
        resultSchema: z.object({ summary: z.string() }),
      },
    ],
    toolRegistry: registry,
    runChild: subagentChildRunner({
      cwd,
      config: () => config,
      provider: () => child,
      tools: () => registry,
      trusted: () => false,
      checkpoints: new CheckpointStore({ cwd }),
      shellCheckpoints: () => undefined,
      sandbox: () => undefined,
      osSandbox: () => undefined,
    }),
  });
  const f = await fixture(
    [
      calls(["task", { agent: "scout", prompt: "Look at a.txt" }]),
      text("<summary>Done.</summary>"),
    ],
    {
      cwd,
      subagentRunnerFactory: runtime.factory,
      budgets: { maxWallClockMs: 600_000 },
    },
  );
  try {
    await f.session.send({ type: "run", sessionId: "s_time", prompt: "delegate" });
    expect(child.requests[0]?.messages[0]?.content).toContain("## Time limit");
    const result = child.requests[1]?.messages.find((message) => message.role === "tool");
    expect(result?.content).toContain("left=");
    expect(result?.content).not.toContain("left=unlimited");
  } finally {
    await f.session.dispose();
  }
});
