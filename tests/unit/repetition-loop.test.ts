import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TwinActivitySchema } from "../../shared/twin-activity";
import { SessionTwinDriver, type TwinRuntime } from "../../src/app/session-twin";
import { runLoop } from "../../src/core/loop/loop";
import {
  detectRepetitionLoop,
  RepetitionGuard,
  RepetitionLoopError,
} from "../../src/core/loop/repetition";
import { RunBudget } from "../../src/core/session/budget";
import type { Command, Event } from "../../src/core/types";
import type { ModelProvider } from "../../src/providers/types";
import { ToolRegistry } from "../../src/tools/registry";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { delegate } from "../../src/twin/inference";
import { TwinInferenceError } from "../../src/twin/inference-error";
import { TwinRevisionLoopGuard } from "../../src/twin/revision-loop";

test("detectRepetitionLoop catches repeated letters, particles, words, and sentences", () => {
  expect(detectRepetitionLoop(`Prefix ${"а".repeat(40)}`)?.kind).toBe("character");
  expect(detectRepetitionLoop(`Prefix ${"не-".repeat(18)}`)?.kind).toBe("substring");
  expect(detectRepetitionLoop(`Prefix ${"ля".repeat(20)}`)?.kind).toBe("substring");
  expect(detectRepetitionLoop(`Prefix ${"проверить ".repeat(12)}`)?.kind).toBe("substring");

  const punctuatedWordLoop =
    "Wait, wait! Wait. wait? Wait, wait! Wait. wait? Wait, wait! Wait. wait?";
  expect(detectRepetitionLoop(punctuatedWordLoop)?.kind).toBe("word");

  const sentence = "Я должен проверить этот файл перед ответом. ";
  expect(detectRepetitionLoop(`Начало. ${sentence.repeat(4)}`)).toBeUndefined();
  expect(detectRepetitionLoop(`Начало. ${sentence.repeat(6)}`)?.kind).toBe("sentence");

  const alternating = "Check A first. Then check B next. ".repeat(6);
  expect(detectRepetitionLoop(alternating)?.kind).toBe("sentence");

  const rows = [
    "| File alpha | Pass | Clean |",
    "| File beta | Pass | Clean |",
    "| File alpha | Pass | Clean |",
    "| File alpha | Pass | Clean |",
  ];
  expect(detectRepetitionLoop(rows.join("\n"))).toBeUndefined();
});

test("detectRepetitionLoop avoids false positives on normal prose, code, tables, and rules", () => {
  const normal = [
    "# Summary",
    "--------------------------------------------------------------------------------",
    "================================================================================",
    "| Col A | Col B | Col C |",
    "| ----- | ----- | ----- |",
    "| 1     | 2     | 3     |",
    "```ts",
    "const items = [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3];",
    "function compute(a: number, b: number) { return a + b; }",
    "```",
    "Хахахаха, это нормально. Вот обычный русский и English текст без зацикливания...",
  ].join("\n");
  expect(detectRepetitionLoop(normal)).toBeUndefined();
});

test("RepetitionGuard aborts Twin provider stream immediately on text or reasoning loops", async () => {
  for (const channel of ["text", "reasoning"] as const) {
    let aborted = false;
    let yielded = 0;
    const provider: ModelProvider = {
      id: "test",
      model: "test",
      async *stream(_request, signal) {
        signal.addEventListener("abort", () => {
          aborted = true;
        });
        for (let i = 0; i < 200; i += 1) {
          if (signal.aborted) break;
          yielded += 1;
          if (channel === "text") yield { type: "text", delta: "подожди " };
          else yield { type: "reasoning", delta: "подожди " };
        }
        yield { type: "done", reason: "end" };
      },
    };
    const error = await delegate(
      { provider, providerId: "test", model: "test", price: () => 0 },
      {
        phase: "final",
        userMessages: ["Fix layout"],
        task: "Fix layout",
        directive: "Review",
        evidence: [],
      },
      [],
      new AbortController().signal,
    ).catch((cause: unknown) => cause);

    expect(error).toBeInstanceOf(TwinInferenceError);
    expect((error as TwinInferenceError).cause).toBeInstanceOf(RepetitionLoopError);
    expect(aborted).toBe(true);
    expect(yielded).toBeLessThan(40);
  }
});

test("Twin tool inspection enforces the default finite turn cap, allows explicit override, and halts cleanly on repeated tool loops", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-twin-bounded-tools-"));
  try {
    await Bun.write(join(cwd, "note.txt"), "hello world\n");
    let cappedTurns = 0;
    let sawDefaultCapFinalTurn = false;
    const cappedProvider: ModelProvider = {
      id: "test",
      model: "test",
      async *stream(request) {
        cappedTurns += 1;
        if (request.tools.length === 0) {
          sawDefaultCapFinalTurn = true;
          yield {
            type: "text",
            delta: JSON.stringify({
              verdict: "pass",
              voice: "Достаточно проверок.",
              instructions: "",
              entryIds: [],
              emotion: "calm",
            }),
          };
          yield { type: "done", reason: "end" };
          return;
        }
        yield {
          type: "tool_call",
          id: `cap-${cappedTurns}`,
          name: "read",
          args: { path: "note.txt", offset: cappedTurns, limit: 1 },
        };
        yield { type: "done", reason: "tool_use" };
      },
    };
    const cappedDecision = await delegate(
      { provider: cappedProvider, providerId: "test", model: "test", cwd, price: () => 0 },
      {
        phase: "final",
        userMessages: ["Audit"],
        task: "Audit",
        directive: "Check files",
        evidence: [],
      },
      [],
      new AbortController().signal,
      { cwd },
    );
    expect(sawDefaultCapFinalTurn).toBe(true);
    expect(cappedTurns).toBe(8);
    expect(cappedDecision.verdict).toBe("pass");

    let distinctTurns = 0;
    const distinctProvider: ModelProvider = {
      id: "test",
      model: "test",
      async *stream() {
        distinctTurns += 1;
        if (distinctTurns <= 10) {
          yield {
            type: "tool_call",
            id: `tc-${distinctTurns}`,
            name: "read",
            args: { path: "note.txt", offset: distinctTurns, limit: 1 },
          };
          yield { type: "done", reason: "tool_use" };
          return;
        }
        yield {
          type: "text",
          delta: JSON.stringify({
            verdict: "pass",
            voice: "Всё проверил, порядок.",
            instructions: "",
            entryIds: [],
            emotion: "pleased",
          }),
        };
        yield { type: "done", reason: "end" };
      },
    };
    const decision = await delegate(
      { provider: distinctProvider, providerId: "test", model: "test", cwd, price: () => 0 },
      {
        phase: "final",
        userMessages: ["Audit"],
        task: "Audit",
        directive: "Check files",
        evidence: [],
      },
      [],
      new AbortController().signal,
      { cwd, maxToolTurns: 12 },
    );
    expect(distinctTurns).toBe(11);
    expect(decision.verdict).toBe("pass");

    // Repeated identical tool calls force a final non-tool turn instead of looping forever.
    let loopTurns = 0;
    let sawToolFreeFinalTurn = false;
    const loopingProvider: ModelProvider = {
      id: "test",
      model: "test",
      async *stream(request) {
        loopTurns += 1;
        if (request.tools.length === 0) {
          sawToolFreeFinalTurn = true;
          yield {
            type: "text",
            delta: JSON.stringify({
              verdict: "pass",
              voice: "Хватит перечитывать одно и то же.",
              instructions: "",
              entryIds: [],
              emotion: "calm",
            }),
          };
          yield { type: "done", reason: "end" };
          return;
        }
        yield {
          type: "tool_call",
          id: `loop-${loopTurns}`,
          name: "read",
          args: { path: "note.txt", offset: 1, limit: 1 },
        };
        yield { type: "done", reason: "tool_use" };
      },
    };
    const loopDecision = await delegate(
      { provider: loopingProvider, providerId: "test", model: "test", cwd, price: () => 0 },
      {
        phase: "final",
        userMessages: ["Audit"],
        task: "Audit",
        directive: "Check files",
        evidence: [],
      },
      [],
      new AbortController().signal,
      { cwd },
    );
    expect(sawToolFreeFinalTurn).toBe(true);
    expect(loopTurns).toBeLessThanOrEqual(6);
    expect(loopDecision.verdict).toBe("pass");
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
});

test("SessionTwinDriver caps automatic revisions per run and stops immediately on repeating revision loops", async () => {
  expect(
    TwinActivitySchema.safeParse({
      phase: "final",
      state: "revise",
      emotion: "angry",
      voice: "Fix item 3",
      instructions: "Fix item 3",
      entryIds: [],
      corrections: 3,
      provider: "test",
      model: "test",
    }).success,
  ).toBe(true);

  let call = 0;
  const twin: TwinRuntime = {
    async get() {
      return {
        enabled: true,
        sources: [],
        candidates: [],
        entries: [
          {
            id: "t1",
            kind: "preference",
            reaction: "anger",
            strength: 3,
            voice: "Делай чисто.",
            summary: "Clean work",
            content: "Fix all distinct issues.",
            appliesWhen: "Always",
            evidence: [
              {
                sourceId: "flecten",
                sessionId: "s1",
                reference: "s1",
                quote: "Делай чисто.",
                digest: "d1",
              },
            ],
            revision: 1,
            updatedAt: new Date().toISOString(),
          },
        ],
        training: {
          state: "ready",
          message: "",
          sessions: 0,
          messages: 0,
          usage: { input: 0, output: 0, cached: 0 },
          provider: "test",
          model: "test",
        },
        limits: { maxCandidates: 12, maxProfileEntries: 200 },
      };
    },
    async delegate() {
      call += 1;
      // Even distinct paraphrased revisions stop at the per-run cap (3).
      return {
        verdict: "revise",
        voice: `Исправь проблему номер ${call}.`,
        instructions: `Fix distinct issue number ${call} right now.`,
        entryIds: ["t1"],
        emotion: "angry",
        usage: { input: 20, output: 10, cached: 0 },
        provider: "test",
        model: "test",
      };
    },
  };

  const emitted: Event[] = [];
  const commands: Command[] = [];
  const driver = new SessionTwinDriver({
    twin,
    sessionId: () => "s_bounded",
    ledger: new RunBudget({}),
    emit: (event) => emitted.push(event),
    sendToChat: async (cmd) => {
      commands.push(cmd);
    },
  });

  driver.note({
    type: "session.started",
    sessionId: "s_bounded",
    provider: "test",
    model: "test",
    prompt: "Large multi-part task",
  });

  for (let round = 1; round <= 4; round += 1) {
    driver.note({
      type: "session.finished",
      sessionId: "s_bounded",
      result: {
        sessionId: "s_bounded",
        pass: true,
        stopReason: "done",
        summary: `Completed iteration ${round}`,
        turns: 1,
        usage: { input: 10, output: 10, cached: 0 },
      },
    });
    for (let wait = 0; wait < 100; wait += 1) {
      const settled = emitted.filter(
        (event) =>
          event.type === "twin.activity" &&
          (event.activity.state === "revise" || event.activity.state === "exhausted"),
      );
      if (settled.length >= round) break;
      await new Promise((r) => setTimeout(r, 5));
    }
  }

  expect(commands).toHaveLength(3);
  const activities = emitted
    .filter((e): e is Extract<Event, { type: "twin.activity" }> => e.type === "twin.activity")
    .map((e) => e.activity);
  const revisions = activities.filter((a) => a.state === "revise");
  expect(revisions.map((a) => a.corrections)).toEqual([1, 2, 3]);
  expect(activities.at(-1)?.state).toBe("exhausted");
  expect(activities.at(-1)?.corrections).toBe(3);
  driver.dispose();
});

test("TwinRevisionLoopGuard catches stalled agent output immediately on small tasks", () => {
  const guard = new TwinRevisionLoopGuard();
  expect(
    guard.observe({
      phase: "final",
      voice: "Fix A",
      instructions: "Fix issue A",
      resultText: "Same broken output",
      lastEvidence: "edit(a.ts): ok",
    }),
  ).toBeUndefined();
  const hit = guard.observe({
    phase: "final",
    voice: "Still broken, fix B",
    instructions: "Now try approach B",
    resultText: "Same broken output",
    lastEvidence: "edit(a.ts): ok",
  });
  expect(hit?.kind).toBe("stalled_output");
});

test("runLoop aborts streaming repetition doom loops and recovers cleanly", async () => {
  let turn = 0;
  let aborted = false;
  const provider: ModelProvider = {
    id: "test",
    model: "test",
    async *stream(_request, signal) {
      turn += 1;
      if (turn === 1) {
        signal.addEventListener("abort", () => {
          aborted = true;
        });
        for (let i = 0; i < 150; i += 1) {
          if (signal.aborted) break;
          yield { type: "text", delta: "loopword " };
        }
        yield { type: "done", reason: "end" };
        return;
      }
      yield { type: "text", delta: "Clean recovered answer." };
      yield { type: "done", reason: "end" };
    },
  };
  const events: string[] = [];
  const limits = {
    readLimitLines: 100,
    maxOutputBytes: 4096,
    maxOutputLines: 100,
    bashTimeoutMs: 1000,
  };
  const result = await runLoop("Say hello", {
    provider,
    system: "You are helpful.",
    tools: new ToolRegistry([], { limits }),
    toolContext: {
      sessionId: "s_loop",
      cwd: process.cwd(),
      logDir: tmpdir(),
      limits,
      reads: new ReadTracker(),
      secrets: [],
    },
    maxTurns: 0,
    maxTokens: 1024,
    contextWindow: 32_000,
    reserveTokens: 1024,
    parallelTools: false,
    continuations: 1,
    signal: new AbortController().signal,
    emit: (event) => {
      events.push(event.type === "message.reset" ? `reset:${event.reason}` : event.type);
    },
  });

  expect(aborted).toBe(true);
  expect(turn).toBe(2);
  expect(events).toContain("reset:repetition_loop");
  expect(result.summary).toBe("Clean recovered answer.");
  // Degenerate repeating text must not remain in conversation history.
  expect(
    result.messages.some((m) => m.role === "assistant" && m.content.includes("loopword")),
  ).toBe(false);
  // Sanity-check guard streaming state directly.
  const guard = new RepetitionGuard();
  expect(guard.push("a".repeat(40))?.kind).toBe("character");
});
