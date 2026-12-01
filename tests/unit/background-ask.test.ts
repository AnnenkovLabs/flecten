import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { QuestionWaiters } from "../../src/core/session/questions";
import { createSession } from "../../src/core/session/session";
import type { Event, RunResult } from "../../src/core/types";
import type { ModelProvider, ModelRequest } from "../../src/providers/types";
import { runAsk } from "../../src/tools/ask/run";
import { askSpec } from "../../src/tools/ask/schema";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { resolveToolAlias } from "../../src/tools/repair/aliases";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { scriptedProvider } from "../helpers/fake-provider";

const dirs: string[] = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2_000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2_000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-bg-ask-"));
  dirs.push(dir);
  return dir;
}

afterEach(async () => {
  while (dirs.length > 0) {
    const dir = dirs.pop();
    if (dir) await rm(dir, { recursive: true, force: true });
  }
});

function toolCtx(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_bg",
    cwd,
    logDir: join(cwd, ".flecten", "logs"),
    signal: new AbortController().signal,
    limits,
    reads: new ReadTracker(),
    ...overrides,
  };
}

function makeSession(cwd: string, provider: ModelProvider) {
  return createSession({
    cwd,
    provider,
    providerId: provider.id,
    model: provider.model,
    system: "You are a helpful assistant.",
    tools: new ToolRegistry(builtinTools(), { limits }),
    limits,
    maxOutputTokens: 1000,
    loop: { maxTurns: 8, continuations: 0, parallelTools: true },
    context: { window: 64_000, reserve: 4_000 },
    logDir: (id) => join(cwd, ".flecten", "sessions", id, "logs"),
  });
}

describe("background ask", () => {
  test("parses background flags and resolves request_user_input_async alias", () => {
    expect(
      askSpec.schema.parse({
        background: true,
        question: "Prefer tabs or spaces?",
        options: ["Spaces (Recommended)", "Tabs"],
      }).background,
    ).toBe(true);
    expect(
      askSpec.schema.parse({
        nonBlocking: true,
        questions: [{ header: "Format", question: "JSON or YAML?", options: [] }],
      }).background,
    ).toBe(true);
    expect(
      askSpec.schema.parse({
        async: true,
        questions: [{ header: "Format", question: "JSON or YAML?", options: [] }],
      }).background,
    ).toBe(true);
    expect(resolveToolAlias("request_user_input_async", new Set(["ask"])).name).toBe("ask");
  });

  test("runAsk with background: true returns immediately and keeps question non-blocking", async () => {
    const cwd = await tempDir();
    const events: Event[] = [];
    const waiters = new QuestionWaiters((event) => events.push(event));
    const parsed = askSpec.schema.parse({
      background: true,
      questions: [
        {
          id: "db",
          header: "Database",
          question: "Which database should we target?",
          options: [{ label: "PostgreSQL (Recommended)" }, { label: "SQLite" }],
        },
      ],
    });

    const result = await runAsk(
      parsed,
      toolCtx(cwd, { callId: "c_bg", questions: waiters.gate("s1") }),
    );
    expect(result.ok).toBe(true);
    expect(result.output).toContain("background");
    expect(result.data).toMatchObject({
      kind: "question",
      status: "pending",
      background: true,
    });
    expect(waiters.pending()).toHaveLength(1);
    expect(waiters.pending()[0]?.background).toBe(true);
    expect(waiters.blockingPendingIds()).toEqual([]);
    expect(events.map((e) => e.type)).toEqual(["question.requested"]);

    waiters.dispose();
    expect(waiters.pending()).toEqual([]);
    expect(events.map((e) => e.type)).toEqual(["question.requested", "question.resolved"]);
  });

  test("delivers background answer mid-run via steering without pausing initial execution", async () => {
    const cwd = await tempDir();
    const requests: ModelRequest[] = [];
    let releaseTurn2!: () => void;
    const turn2Started = new Promise<void>((resolve) => {
      releaseTurn2 = resolve;
    });
    let continueTurn2!: () => void;
    const waitTurn2 = new Promise<void>((resolve) => {
      continueTurn2 = resolve;
    });
    let callCount = 0;

    const provider: ModelProvider = {
      id: "scripted",
      model: "scripted-1",
      async *stream(request) {
        requests.push({ ...request, messages: structuredClone(request.messages) });
        callCount += 1;
        if (callCount === 1) {
          yield {
            type: "tool_call",
            id: "tc_ask",
            name: "ask",
            args: {
              background: true,
              questions: [
                {
                  id: "style",
                  header: "Style",
                  question: "Pick a theme?",
                  options: [{ label: "Minimal (Recommended)" }, { label: "Bold" }],
                },
              ],
            },
          };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        if (callCount === 2) {
          releaseTurn2();
          await waitTurn2;
          yield { type: "text", delta: "Continuing independent work..." };
          yield { type: "done", reason: "end" };
          return;
        }
        yield { type: "text", delta: "Applied Bold theme from your answer." };
        yield { type: "done", reason: "end" };
      },
    };

    const session = makeSession(cwd, provider);
    const events: Event[] = [];
    session.subscribe((event) => events.push(event));

    const runPromise = session.send({
      type: "run",
      prompt: "Build the settings page",
    }) as Promise<RunResult>;

    // Turn 2 starts immediately without waiting for the user to answer the background question.
    await turn2Started;
    const pending = session.peek().state?.questions ?? [];
    expect(pending).toHaveLength(1);
    const firstPending = pending[0];
    expect(firstPending?.background).toBe(true);
    expect(session.peek().approvals).toBe(0);
    if (!firstPending) throw new Error("expected pending background question");

    // User answers while the agent is still working in turn 2.
    await session.send({
      type: "question.respond",
      id: firstPending.id,
      answers: [{ id: "style", values: ["Bold"] }],
    });
    continueTurn2();

    const result = await runPromise;
    expect(result.stopReason).toBe("end");
    expect(events.some((event) => event.type === "steer.applied")).toBe(true);
    expect(requests.length).toBeGreaterThanOrEqual(3);
    const thirdMessages = JSON.stringify(requests[2]?.messages ?? []);
    expect(thirdMessages).toContain("Background question answered:");
    expect(thirdMessages).toContain("Bold");

    await session.dispose();
  });

  test("keeps background question open after run ends and starts follow-up when answered later", async () => {
    const cwd = await tempDir();
    const provider = scriptedProvider([
      [
        {
          type: "tool_call",
          id: "tc_ask",
          name: "ask",
          args: {
            background: true,
            questions: [
              {
                id: "deploy",
                header: "Deploy",
                question: "Deploy target?",
                options: [{ label: "Staging (Recommended)" }, { label: "Production" }],
              },
            ],
          },
        },
        { type: "done", reason: "tool_use" },
      ],
      [
        { type: "text", delta: "Finished local work; answer whenever ready." },
        { type: "done", reason: "end" },
      ],
      [
        { type: "text", delta: "Configured Production deploy." },
        { type: "done", reason: "end" },
      ],
    ]);

    const session = makeSession(cwd, provider);
    const finished: RunResult[] = [];
    let resolveFollowUp!: () => void;
    const followUpDone = new Promise<void>((resolve) => {
      resolveFollowUp = resolve;
    });
    session.subscribe((event) => {
      if (event.type === "session.finished") {
        finished.push(event.result);
        if (finished.length === 2) resolveFollowUp();
      }
    });

    const first = (await session.send({ type: "run", prompt: "Prepare release" })) as RunResult;
    expect(first.stopReason).toBe("end");
    expect(session.isBusy()).toBe(false);

    // Background question stays pending after the run completes.
    const pending = session.peek().state?.questions ?? [];
    expect(pending).toHaveLength(1);
    const firstPending = pending[0];
    expect(firstPending?.background).toBe(true);
    if (!firstPending) throw new Error("expected pending background question");

    // Answering later starts a follow-up run with the user's answer.
    await session.send({
      type: "question.respond",
      id: firstPending.id,
      answers: [{ id: "deploy", values: ["Production"] }],
    });
    await followUpDone;

    expect(finished).toHaveLength(2);
    expect(session.peek().state?.questions ?? []).toHaveLength(0);
    const followUpMessages = JSON.stringify(provider.requests.at(-1)?.messages ?? []);
    expect(followUpMessages).toContain("Background question answered:");
    expect(followUpMessages).toContain("Production");

    await session.dispose();
  });

  test("dismissing a background question while idle resolves it without starting a new run", async () => {
    const cwd = await tempDir();
    const provider = scriptedProvider([
      [
        {
          type: "tool_call",
          id: "tc_ask",
          name: "ask",
          args: {
            background: true,
            questions: [
              {
                id: "opt",
                header: "Optional",
                question: "Add extra examples?",
                options: [{ label: "Yes" }, { label: "No" }],
              },
            ],
          },
        },
        { type: "done", reason: "tool_use" },
      ],
      [
        { type: "text", delta: "Done." },
        { type: "done", reason: "end" },
      ],
    ]);

    const session = makeSession(cwd, provider);
    await session.send({ type: "run", prompt: "Write docs" });
    const requestsBeforeDismiss = provider.requests.length;
    const pending = session.peek().state?.questions ?? [];
    expect(pending).toHaveLength(1);
    const firstPending = pending[0];
    if (!firstPending) throw new Error("expected pending background question");

    await session.send({ type: "question.dismiss", id: firstPending.id });
    expect(session.peek().state?.questions ?? []).toHaveLength(0);
    expect(session.isBusy()).toBe(false);
    expect(provider.requests).toHaveLength(requestsBeforeDismiss);

    await session.dispose();
  });
});
