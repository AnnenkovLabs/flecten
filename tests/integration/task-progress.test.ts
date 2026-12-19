import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TaskProgressSchema } from "../../shared/task-progress";
import { markInterrupted } from "../../src/app/recovery";
import { SessionLogs } from "../../src/app/session-logs";
import type { TwinRuntime } from "../../src/app/session-twin";
import { createSingleSession } from "../../src/app/single-session";
import { HarnessConfigSchema } from "../../src/config/schema";
import { TaskProgressEstimator } from "../../src/core/progress/estimator";
import type { SessionOptions } from "../../src/core/session/options";
import type { Event } from "../../src/core/types";
import { buildAnthropicBody } from "../../src/providers/anthropic-body";
import { buildResponsesBody } from "../../src/providers/openai-responses-body";
import type { ModelEvent } from "../../src/providers/types";
import { readSession } from "../../src/store/events/read";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";
import { runtime } from "../helpers/runtime";

const sessionId = "s_progress";
const receipt = { type: "usage", input: 4000, cached: 3600, output: 15 } as const;
const answer: ModelEvent[] = [
  { type: "text", delta: "<summary>Research delivered.</summary>" },
  receipt,
  { type: "done", reason: "end" },
];
const call = (name: string, args: unknown, id = "call"): ModelEvent[] => [
  { type: "tool_call", name, args, id },
  receipt,
  { type: "done", reason: "tool_use" },
];
const snapshots = (events: Event[]) =>
  events
    .filter((event) => event.type === "task.progress")
    .map((event) => TaskProgressSchema.parse(event.progress));

async function setup(scripts: ModelEvent[][], twin?: TwinRuntime, history: Event[] = []) {
  const cwd = await mkdtemp(join(tmpdir(), "progress-"));
  const config = HarnessConfigSchema.parse({ useDefaults: false });
  const logs = new SessionLogs(cwd, () => []);
  const provider = scriptedProvider(scripts);
  const options: SessionOptions = {
    cwd,
    sessionId,
    provider,
    providerId: provider.id,
    model: provider.model,
    tools: new ToolRegistry(
      builtinTools().filter((t) => t.name !== "todo"),
      { limits: config.tools },
    ),
    system: "test",
    limits: config.tools,
    maxOutputTokens: 2000,
    context: { window: 100000, reserve: 2000 },
    loop: config.loop,
    logDir: (id) => join(cwd, id),
    onEvent: (e) => logs.persist(e),
  };
  const session = createSingleSession({ ...options, ...(twin ? { twin } : {}) }, history);
  const live: Event[] = [];
  session.subscribe((event) => live.push(event));
  return {
    cwd,
    provider,
    session,
    live,
    logs,
    async close() {
      await session.dispose();
      await logs.closeAll();
      await rm(cwd, { recursive: true, force: true });
    },
  };
}

test("warm estimate branches from the served input, costs tokens, never enters chat or replay", async () => {
  const at = Date.now() - 40_000;
  const prior = new TaskProgressEstimator("resumed", at);
  prior.observe({ type: "settled", outcome: "stopped" }, at + 35_000);
  const history: Event[] = [{ type: "task.progress", sessionId, progress: prior.progress }];
  const h = await setup(
    [
      ...["a", "b", "c"].map((path) => call("read", { path }, path)),
      [
        { type: "text", delta: '{"percent":62,"confidence":"medium"}' },
        receipt,
        { type: "done", reason: "end" },
      ],
      answer,
    ],
    undefined,
    history,
  );
  try {
    for (const path of ["a", "b", "c"]) await Bun.write(join(h.cwd, path), path);
    await h.session.send({ type: "run", sessionId, prompt: "Compare sources", resumed: true });
    await h.session.flush();
    const [, , work, probe, next] = h.provider.requests;
    expect(h.provider.requests).toHaveLength(5);
    expect(probe?.purpose).toBe("progress");
    if (!work || !probe) throw new Error("Missing working request or measurement");
    // Check the normalized wire prefix too, including native cache breakpoints and tool results.
    const claude = runtime(
      "https://api.anthropic.com",
      { protocol: "anthropic-messages" },
      "anthropic",
    );
    const openai = runtime("https://api.openai.com/v1", { protocol: "openai-responses" }, "openai");
    const base = buildAnthropicBody(work, claude);
    const branch = buildAnthropicBody(probe, claude);
    expect(JSON.stringify(base.messages)).toContain("cache_control");
    expect((branch.messages as unknown[]).slice(0, -1)).toEqual(base.messages as unknown[]);
    expect(branch.tools).toEqual(base.tools);
    expect(branch.system).toEqual(base.system);
    const primary = buildResponsesBody(work, openai, () => {});
    const sample = buildResponsesBody(probe, openai, () => {});
    expect(sample.prompt_cache_key).toBe(work.promptCacheKey);
    expect((sample.input as unknown[]).slice(0, -1)).toEqual(primary.input as unknown[]);
    expect(sample.instructions).toEqual(primary.instructions);
    expect(sample.tools).toEqual(primary.tools);
    expect(probe.messages.slice(0, -1)).toEqual(work.messages);
    expect(probe?.tools).toEqual(work?.tools);
    expect(probe?.system).toBe(work?.system);
    expect(probe?.promptCacheKey).toBe(work?.promptCacheKey);
    expect(probe?.messages.at(-1)).toMatchObject({ role: "user", ephemeral: true });
    expect(probe?.messages.at(-1)?.content).toContain("Productive rounds: 2");
    const disk = await readSession(h.cwd, sessionId);
    expect(snapshots(disk)).toEqual(snapshots(h.live));
    expect(snapshots(disk).some((p) => p.estimate?.percent === 62)).toBe(true);
    expect(snapshots(disk).at(-1)).toMatchObject({
      taskId: "resumed",
      status: "unverified",
      value: 0.95,
      reviewed: false,
    });
    expect(disk.filter((e) => e.type === "usage" && e.purpose === "progress")).toHaveLength(1);
    expect(disk.findLast((e) => e.type === "task.budget")).toMatchObject({
      budget: { spent: { tokens: 5 * 4015 } },
    });
    const exposed = JSON.stringify([next, h.session.getHistory(), disk]);
    expect(exposed).not.toContain("Private progress estimate");
    expect(exposed).not.toContain('\\"percent\\":62');
  } finally {
    await h.close();
  }
});

test("restart stops an orphan even after session.finished, then resumes the same task once", async () => {
  const h = await setup([]);
  try {
    const at = Date.now() - 1000;
    const estimator = new TaskProgressEstimator("old", at);
    estimator.observe({ type: "edited", paths: ["out"] }, at + 100);
    estimator.observe({ type: "claimed" }, at + 200);
    await h.logs.persist({
      type: "session.started",
      sessionId,
      model: "m",
      provider: "p",
      prompt: "write",
    });
    await h.logs.persist({
      type: "session.finished",
      sessionId,
      result: {
        sessionId,
        pass: true,
        stopReason: "done",
        summary: "out",
        turns: 1,
        usage: { input: 1, output: 1, cached: 0 },
      },
    });
    await h.logs.persist({ type: "task.progress", sessionId, progress: estimator.progress });
    for (let i = 0; i < 2; i++) await markInterrupted(h.cwd, (event) => h.logs.persist(event));
    const events = await readSession(h.cwd, sessionId);
    expect(snapshots(events)).toHaveLength(2);
    const last = snapshots(events).at(-1);
    expect(last).toMatchObject({
      status: "stopped",
      activeMs: 200,
      value: estimator.progress.value,
    });
    await h.logs.closeAll();
    const resumed = await setup([answer], undefined, events);
    try {
      await resumed.session.send({
        type: "run",
        sessionId,
        prompt: "Continue",
        continuation: true,
      });
      expect(snapshots(resumed.live)[0]).toMatchObject({
        taskId: "old",
        check: "required",
        value: last?.value,
        revision: (last?.revision ?? 0) + 1,
      });
      expect(snapshots(resumed.live).at(-1)?.status).toBe("unverified");
    } finally {
      await resumed.close();
    }
  } finally {
    await h.close();
  }
});

test("single chat waits for the actual Twin decision and a marked successful check after edits", async () => {
  const release = Promise.withResolvers<void>();
  const entered = Promise.withResolvers<void>();
  const twin: TwinRuntime = {
    async get() {
      return {
        enabled: true,
        sources: [],
        candidates: [],
        entries: [],
        training: {
          state: "idle",
          message: "",
          sessions: 0,
          messages: 0,
          usage: { input: 0, output: 0, cached: 0 },
          provider: "",
          model: "",
        },
        limits: { maxCandidates: 12, maxProfileEntries: 200 },
      };
    },
    async delegate() {
      entered.resolve();
      await release.promise;
      return {
        verdict: "pass",
        voice: "Good",
        instructions: "",
        emotion: "pleased",
        entryIds: [],
        areas: [],
        provider: "test",
        model: "test",
        usage: { input: 1, output: 1, cached: 0 },
      };
    },
  };
  const h = await setup(
    [
      call("write", { path: "out.txt", content: "result" }, "write"),
      call("bash", { command: "echo inspection" }, "inspect"),
      call("bash", { command: "echo verified", verification: true }, "check"),
      answer,
    ],
    twin,
  );
  try {
    await h.session.send({ type: "run", sessionId, prompt: "Create output" });
    await entered.promise;
    expect(snapshots(h.live).at(-1)).toMatchObject({
      phase: "reviewing",
      status: "running",
      check: "passed",
      reviewed: false,
    });
    const inspection = h.live.findIndex((e) => e.type === "tool.started" && e.call.id === "check");
    expect(snapshots(h.live.slice(0, inspection)).at(-1)?.check).toBe("required");
    expect(snapshots(h.live).every((p) => p.value <= 0.95)).toBe(true);
    release.resolve();
    const deadline = Date.now() + 2000;
    while (snapshots(h.live).at(-1)?.status === "running" && Date.now() < deadline)
      await Bun.sleep(5);
    expect(snapshots(h.live).at(-1)).toMatchObject({
      reviewed: true,
      check: "passed",
      status: "complete",
      value: 1,
    });
  } finally {
    release.resolve();
    await h.close();
  }
});
