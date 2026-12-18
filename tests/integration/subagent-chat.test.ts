import { afterEach, expect, test } from "bun:test";
import { readFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { SessionLogs } from "../../src/app/session-logs";
import { createSingleSession } from "../../src/app/single-session";
import { subagentChildRunner } from "../../src/app/subagent-child";
import { defaultConfig } from "../../src/config/defaults";
import { createSubagentRuntime } from "../../src/core/subagents/factory";
import { SubagentTasks } from "../../src/core/subagents/tasks";
import type { SubagentChildRequest } from "../../src/core/subagents/types";
import type { Event } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { CheckpointStore } from "../../src/store/checkpoints";
import { readSession } from "../../src/store/events/read";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import type { TaskToolContext } from "../../src/tools/task/run";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { abortable } from "../../src/util/abort";
import { scriptedProvider } from "../helpers/fake-provider";
import { tempProject } from "../helpers/review";

const dirs: string[] = [];
afterEach(async () => {
  for (const cwd of dirs.splice(0)) await rm(cwd, { recursive: true, force: true });
});
const report = JSON.stringify({ summary: "Verified", files: [], findings: [], openQuestions: [] });
function call(id: string, name: string, args: object): ModelEvent[] {
  return [
    { type: "tool_call", id, name, args },
    { type: "done", reason: "tool_use" },
  ];
}
const finished: ModelEvent[] = [
  { type: "text", delta: report },
  { type: "done", reason: "end" },
];

async function fixture(scripts: ModelEvent[][]) {
  const cwd = await tempProject();
  dirs.push(cwd);
  const config = defaultConfig();
  const provider = scriptedProvider(scripts);
  const tools = new ToolRegistry(builtinTools(), { limits: config.tools });
  const runChild = subagentChildRunner({
    cwd,
    config: () => config,
    provider: () => provider,
    tools: () => tools,
    trusted: () => false,
    checkpoints: new CheckpointStore({ cwd }),
    shellCheckpoints: () => undefined,
    sandbox: () => undefined,
    osSandbox: () => undefined,
  });
  const runtime = createSubagentRuntime({ runChild, toolRegistry: tools });
  const events: Event[] = [];
  const subagents = new SubagentTasks((e) => events.push(e));
  const context: TaskToolContext = {
    cwd,
    sessionId: "team",
    signal: new AbortController().signal,
    logDir: join(cwd, "logs"),
    limits: config.tools,
    reads: new ReadTracker(),
    subagentRunnerFactory: runtime.factory,
    subagents,
    subagentJournal: async () => events,
    secrets: ["hidden-value"],
  };
  const task = (args: object) =>
    tools.run({ id: crypto.randomUUID(), name: "task", args }, context);
  return { config, provider, tools, runChild, events, context, task, subagents, cwd, runtime };
}

test("real parent and child exchange messages while waiting, log selected lines and restore history", async () => {
  const f = await fixture([
    call("question", "agent_chat", { operation: "send", id: "parent", message: "Which file?" }),
    call("reply", "agent_chat", { operation: "receive", timeoutMs: 1500 }),
    finished,
  ]);
  const provider = scriptedProvider([
    call("start", "task", { agent: "explore", prompt: "Check hidden-value" }),
    call("send", "task", { operation: "send", id: "Milo", message: "Inspect source.ts" }),
    call("wait", "task", { operation: "wait", id: "Milo" }),
    call("inspect", "task", { operation: "log", id: "Milo" }),
    [
      { type: "text", delta: "<summary>Ready</summary>" },
      { type: "done", reason: "end" },
    ],
  ]);
  const logs = new SessionLogs(f.cwd, () => ["hidden-value"]);
  const options = {
    cwd: f.cwd,
    sessionId: "team",
    tools: f.tools,
    provider,
    providerId: "test",
    model: "test",
    system: "test",
    logDir: () => f.context.logDir,
    limits: f.config.tools,
    maxOutputTokens: 1000,
    context: { window: 100000, reserve: 1000 },
    loop: { maxTurns: 8, continuations: 0, parallelTools: true },
    subagentRunnerFactory: f.runtime.factory,
    onEvent: (e: Event) => logs.persist(e),
    readJournal: (id: string) => readSession(f.cwd, id),
  };
  const session = createSingleSession(options, []);
  try {
    await session.send({ type: "run", sessionId: "team", prompt: "Delegate" });
    await session.flush();
    const first = f.provider.requests[0];
    expect(first?.system).toContain("Name: Milo");
    expect(first?.tools.map((t) => t.name)).toContain("agent_chat");
    expect(first?.tools.map((t) => t.name)).not.toContain("task");
    expect(JSON.stringify(provider.requests[1]?.messages)).toContain("Which file?");
    expect(JSON.stringify(f.provider.requests.at(-1)?.messages)).toContain("Inspect source.ts");
    expect(JSON.stringify(provider.requests[3]?.messages)).toContain("Verified");
    const stored = await readSession(f.cwd, "team");
    const inspection = stored.find((e) => e.type === "tool.finished" && e.call.id === "inspect");
    if (inspection?.type !== "tool.finished" || !inspection.result.fullOutputPath)
      throw new Error("Missing log");
    const contents = await readFile(inspection.result.fullOutputPath, "utf8");
    expect(contents).toContain("Which file?");
    expect(contents).not.toContain("hidden-value");
    const line = contents.split("\n").indexOf("## Report") + 1;
    expect(line).toBeGreaterThan(1);
    expect(inspection.result.output).toContain(`Line ${line} · Report`);
    expect(inspection.result.output.length).toBeLessThan(contents.length);
    f.subagents.restore(stored, "team");
    expect((await f.task({ operation: "history", id: "Milo" })).output).toContain(
      "Inspect source.ts",
    );
    f.context.subagentJournal = async () => stored;
    expect(
      (await f.task({ operation: "log", id: "Milo", offset: line, limit: 1 })).output,
    ).toContain(`${line}  ## Report`);
    expect((await f.task({ operation: "delete", id: "Milo" })).ok).toBe(true);
    expect(f.subagents.list()).toEqual([]);
    const restored = new SubagentTasks(() => {});
    restored.restore([...stored, ...f.events], "team");
    expect(restored.list()).toEqual([]);
  } finally {
    await session.dispose();
    await logs.closeAll();
  }
});

test("pause gates real model turns, queued chat reaches resume, delete unblocks paused runs", async () => {
  const f = await fixture([finished]);
  // The registry writes the background result to disk. A fast scripted child can
  // finish before that write returns, so hold startup until pause is acknowledged.
  async function startPaused(id: string) {
    const start = Promise.withResolvers<void>();
    const waiting = Promise.withResolvers<void>();
    const deadline = AbortSignal.timeout(10_000);
    f.context.subagentRunnerFactory = (context) => {
      const invocation = f.runtime.factory(context);
      return {
        ...invocation,
        async runChild(request) {
          await abortable(start.promise, AbortSignal.any([deadline, request.signal]));
          return invocation.runChild(request);
        },
      };
    };
    const launched = await f.task({ agent: "explore", prompt: "Check", background: true });
    expect(launched.output).toContain(id);
    const inbox = f.subagents.get(id)?.inbox;
    if (!inbox) throw new Error("Missing child inbox");
    const checkpoint = inbox.checkpoint.bind(inbox);
    inbox.checkpoint = (signal) => {
      const pending = checkpoint(signal);
      waiting.resolve();
      return pending;
    };
    const paused = await f.task({ operation: "pause", id });
    expect(paused.output).toContain("paused");
    start.resolve();
    await abortable(waiting.promise, deadline);
    expect(inbox.paused).toBe(true);
  }
  try {
    await startPaused("Milo");
    await f.task({ operation: "send", id: "Milo", message: "new evidence" });
    expect((await f.task({ operation: "wait", id: "Milo" })).output).toContain("paused");
    expect(f.provider.requests).toHaveLength(0);
    await f.task({ operation: "resume", id: "Milo" });
    expect((await f.task({ operation: "wait", id: "Milo" })).ok).toBe(true);
    expect(JSON.stringify(f.provider.requests[0]?.messages)).toContain("new evidence");
    await startPaused("Lumi");
    expect((await f.task({ operation: "delete", id: "Lumi" })).ok).toBe(true);
    expect(f.subagents.running).toBe(0);
    expect(f.subagents.get("Lumi")).toBeUndefined();
  } finally {
    await f.subagents.dispose();
  }
});

test("host-bound identities, reply ownership, two-way peer restrictions and timeouts", async () => {
  const f = await fixture([]);
  const requests: SubagentChildRequest[] = [];
  f.context.subagentRunnerFactory = createSubagentRuntime({
    runChild: async (req) => {
      requests.push(req);
      await new Promise<void>((resolve) =>
        req.signal.addEventListener("abort", () => resolve(), { once: true }),
      );
      return { text: report, usage: { input: 0, output: 0, cached: 0 } };
    },
  }).factory;
  try {
    for (const allowPeers of [true, true, false])
      await f.task({ agent: "explore", prompt: "check", background: true, allowPeers });
    const [a, b, c] = requests.map((r) => r.chat);
    if (!a || !b || !c) throw new Error("Missing chat");
    const signal = f.context.signal;
    expect(await a.execute({ operation: "list" }, signal)).not.toContain("Pip");
    const direct = { kind: "direct", ids: [a.self.id, b.self.id] } as const;
    const post = (text: string) =>
      f.subagents.post({ target: { kind: direct.kind, ids: [...direct.ids] }, text });
    const user = post("Human note");
    for (const [recipient, other] of [
      [a, b],
      [b, a],
    ] as const) {
      const notice = recipient.inbox.take();
      expect(notice).toContain("New chat message");
      expect(notice).toContain("Milo ↔ Lumi");
      expect(notice).toContain("Direct dialogue");
      expect(notice).toContain("User");
      expect(notice).toContain(other.self.id);
      expect(notice).toContain(user.id);
      expect(recipient.inbox.pending).toBe(false);
    }
    expect(f.subagents.inbox.pending).toBe(false);
    const teamPost = f.subagents.post({ target: { kind: "team" }, text: "Broadcast" });
    for (const inbox of [a.inbox, b.inbox, f.subagents.inbox]) {
      const notice = inbox.take();
      expect(notice).toContain("All team members");
      expect(notice).toContain(teamPost.id);
      expect(inbox.pending).toBe(false);
    }
    expect(c.inbox.pending).toBe(false);
    await expect(c.execute({ operation: "history", id: "team" }, signal)).rejects.toThrow(
      "disabled",
    );
    await a.execute(
      { operation: "send", id: "team", message: "Team reply", replyTo: teamPost.id },
      signal,
    );
    expect(a.inbox.pending).toBe(false);
    expect(b.inbox.take()).toContain("Team reply");
    expect(f.subagents.inbox.take()).toContain("Team reply");
    expect(c.inbox.pending).toBe(false);
    expect(await b.execute({ operation: "history", id: "Milo" }, signal)).not.toContain(
      "Team reply",
    );
    expect(() =>
      f.subagents.post({ target: { kind: "team" }, text: "bad reply", replyTo: user.id }),
    ).toThrow();
    const restored = SubagentTasks.forSession(() => {}, f.events, "team");
    expect(restored.inbox.history).toHaveLength(2);
    expect(restored.inbox.pending).toBe(false);
    expect(() =>
      f.subagents.post({
        target: { kind: "direct", ids: [a.self.id, c.self.id] },
        text: "blocked",
      }),
    ).toThrow("disabled");
    expect(() =>
      f.subagents.post({ target: { kind: "direct", ids: [a.self.id, a.self.id] }, text: "bad" }),
    ).toThrow();
    const sent = await a.execute({ operation: "send", id: b.self.id, message: "Hello" }, signal);
    const replyTo = JSON.parse(sent).id;
    expect(await b.execute({ operation: "receive" }, signal)).toContain("Hello");
    await b.execute({ operation: "send", id: "Milo", message: "Hi", replyTo }, signal);
    expect(await a.execute({ operation: "history", id: "Lumi", limit: 1 }, signal)).toContain(
      "Reply to",
    );
    expect(
      await a.execute({ operation: "history", id: "Lumi", before: replyTo }, signal),
    ).not.toContain("Hello");
    expect((await f.task({ operation: "send", id: "Milo", replyTo, message: "invalid" })).ok).toBe(
      false,
    );
    await f.task({ operation: "pause", id: "Milo" });
    await f.task({ operation: "peers", id: "Milo", allowPeers: false });
    await f.task({ operation: "resume", id: "Milo" });
    expect(a.inbox.pending).toBe(false);
    for (const [source, target] of [
      [a, b],
      [b, a],
      [c, b],
    ] as const)
      await expect(
        source.execute({ operation: "send", id: target.self.id, message: "blocked" }, signal),
      ).rejects.toThrow("disabled");
    expect((await f.task({ operation: "send", id: "Milo", message: "still reachable" })).ok).toBe(
      true,
    );
    expect(await a.execute({ operation: "receive" }, signal)).toContain("still reachable");
    await f.task({ operation: "peers", id: "Milo", allowPeers: true });
    await a.execute({ operation: "send", id: "Lumi", message: "allowed" }, signal);
    expect((await f.task({ operation: "wait", id: "Milo", timeoutMs: 5 })).output).toContain(
      "running",
    );
    expect(f.subagents.running).toBe(3);
  } finally {
    await f.subagents.dispose();
  }
});

test("a message racing the final stream gets one more child turn with the same history", async () => {
  const f = await fixture([finished, finished]);
  const streaming = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  const original = f.provider.stream.bind(f.provider);
  f.provider.stream = async function* (request, signal) {
    for await (const event of original(request, signal)) {
      if (event.type === "done" && f.provider.requests.length === 1) {
        streaming.resolve();
        await release.promise;
      }
      yield event;
    }
  };
  try {
    await f.task({ agent: "explore", prompt: "First request", background: true });
    await streaming.promise;
    await f.task({ operation: "pause", id: "Milo" });
    const milo = f.subagents.get("Milo");
    if (!milo) throw new Error("Missing Milo");
    f.subagents.post({
      target: { kind: "direct", ids: ["parent", milo.info.id] },
      text: "Consider one more detail",
    });
    expect(f.subagents.inbox.take()).toContain("Consider one more detail");
    release.resolve();
    await f.task({ operation: "resume", id: "Milo" });
    const result = await f.task({ operation: "wait", id: "Milo" });
    expect(result.ok).toBe(true);
    expect(result.notice).toContain("Milo");
    expect(f.provider.requests).toHaveLength(2);
    const first = f.provider.requests[0];
    const next = f.provider.requests[1];
    if (!first || !next) throw new Error("Expected two model requests");
    expect(next.system).toEqual(first.system);
    expect(next.tools).toEqual(first.tools);
    expect(next.messages.slice(0, first.messages.length)).toEqual(first.messages);
    const second = next.messages;
    expect(second.filter((m) => m.content.includes("Consider one more detail"))).toHaveLength(1);
    expect(second.some((m) => m.role === "assistant" && m.content === report)).toBe(true);
    expect((await f.task({ operation: "send", id: "Milo", message: "Too late" })).ok).toBe(false);
  } finally {
    release.resolve();
    await f.subagents.dispose();
  }
});
