import { describe, expect, test } from "bun:test";
import { formatDuration } from "../../ui/src/lib/agent";
import type { SessionEvent } from "../../ui/src/lib/run/view.svelte";
import type { AgentRunResult, AgentToolCall } from "../../ui/src/lib/types";
import "../helpers/svelte-runes";

const { TaskView } = await import("../../ui/src/lib/run/view.svelte");
const sid = "s-reasoning";
const wid = "s-reasoning_worker";

const doneResult = (id = sid): AgentRunResult => ({
  sessionId: id,
  pass: true,
  stopReason: "end",
  summary: "",
  turns: 1,
  usage: { input: 10, output: 20, cached: 0 },
});
const started = (prompt: string, timestamp: number, role?: "talker"): SessionEvent => ({
  type: "session.started",
  sessionId: sid,
  provider: "p",
  model: "m",
  ...(role ? { role } : {}),
  prompt,
  timestamp,
});
const finished = (timestamp: number): SessionEvent => ({
  type: "session.finished",
  sessionId: sid,
  result: doneResult(),
  timestamp,
});
const msgFinished = (
  text: string,
  reasoning: string,
  toolCalls: AgentToolCall[],
  timestamp: number,
  reasoningStartedAt?: number,
): SessionEvent => ({
  type: "message.finished",
  sessionId: sid,
  text,
  reasoning,
  toolCalls,
  timestamp,
  ...(reasoningStartedAt === undefined ? {} : { reasoningStartedAt }),
});
const wrapWorker = (
  event: Extract<SessionEvent, { type: "worker.event" }>["event"],
  timestamp?: number,
  reasoningStartedAt?: number,
): SessionEvent => ({
  type: "worker.event",
  sessionId: sid,
  event,
  ...(timestamp === undefined ? {} : { timestamp }),
  ...(reasoningStartedAt === undefined ? {} : { reasoningStartedAt }),
});
const runView = (events: SessionEvent[], replay = false) => {
  const view = new TaskView({ checkpointSaved() {} });
  if (replay) view.restore(events);
  else for (const event of events) view.apply(event);
  return view;
};

describe("ThreadView reasoning and Worked segment deduplication", () => {
  test("live reasoning followed by streamed answer produces one Worked block above the answer with exact thinking duration", () => {
    const t0 = 10_000;
    const thought = "The user asks me to ask them some question. Keep it concise.";
    const reply = "Окей, вот вопрос: что сейчас главное?";
    const view = runView([
      started("Задай вопрос", t0),
      { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 1_000 },
      {
        type: "reasoning.delta",
        sessionId: sid,
        text: "The user asks me to ask them some question. ",
        timestamp: t0 + 1_800,
      },
      { type: "reasoning.delta", sessionId: sid, text: "Keep it concise.", timestamp: t0 + 2_400 },
      { type: "message.started", sessionId: sid, timestamp: t0 + 3_200 },
      { type: "message.delta", sessionId: sid, text: "Окей, вот вопрос: ", timestamp: t0 + 3_200 },
      { type: "message.delta", sessionId: sid, text: "что сейчас главное?", timestamp: t0 + 4_800 },
      msgFinished(reply, thought, [], t0 + 5_400, t0 + 1_800),
      finished(t0 + 5_400),
    ]);

    expect(view.thread.items.map((item) => item.kind)).toEqual(["message", "run", "answer"]);
    const run = view.thread.items[1];
    if (run?.kind !== "run") throw new Error("expected run item");
    expect(run.summary.live).toBe(false);
    expect(run.summary.duration).toBe(formatDuration(5_400));
    expect(run.summary.turns).toHaveLength(1);
    expect(run.summary.turns[0]?.reasoning).toBe(thought);
    expect(run.summary.turns[0]?.reasoningMs).toBe(1_400);
    const answer = view.thread.items[2];
    if (answer?.kind !== "answer") throw new Error("expected answer item");
    expect(answer.text).toBe(reply);
    expect(answer.streaming).toBe(false);
  });

  test("replaying a completed turn places the single Worked block above the answer with and without message.started", () => {
    const t0 = 20_000;
    const thought = "Plan the response cleanly.";
    for (const includeMessageStarted of [true, false]) {
      const view = runView(
        [
          started("Hi", t0),
          { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 500 },
          ...(includeMessageStarted
            ? [{ type: "message.started" as const, sessionId: sid, timestamp: t0 + 2_400 }]
            : []),
          msgFinished("Here is the answer.", thought, [], t0 + 4_600, t0 + 1_000),
          finished(t0 + 4_600),
        ],
        true,
      );
      expect(view.thread.items.map((item) => item.kind)).toEqual(["message", "run", "answer"]);
      const run = view.thread.items[1];
      if (run?.kind !== "run") throw new Error("expected run item");
      expect(run.summary.turns).toHaveLength(1);
      expect(run.summary.turns[0]?.reasoning).toBe(thought);
      expect(run.summary.turns[0]?.reasoningMs).toBe(includeMessageStarted ? 1_400 : 3_600);
    }
  });

  test("turn with reasoning, intermediate status text, and tool call keeps thought above status and tool below without duplicating thought", () => {
    const t0 = 30_000;
    const readCall = { id: "call-read", name: "read", args: { path: "README.md" } };
    for (const replay of [false, true]) {
      const view = runView(
        [
          started("Check README", t0),
          { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 100 },
          ...(replay
            ? [{ type: "message.started" as const, sessionId: sid, timestamp: t0 + 1_200 }]
            : [
                {
                  type: "reasoning.delta" as const,
                  sessionId: sid,
                  text: "I should read README first.",
                  timestamp: t0 + 200,
                },
                { type: "message.started" as const, sessionId: sid, timestamp: t0 + 1_200 },
                {
                  type: "message.delta" as const,
                  sessionId: sid,
                  text: "<status><p>Reading README</p></status>",
                  timestamp: t0 + 1_200,
                },
              ]),
          msgFinished(
            "<status><p>Reading README</p></status>",
            "I should read README first.",
            [readCall],
            t0 + 2_000,
            t0 + 200,
          ),
          { type: "tool.started", sessionId: sid, call: readCall, timestamp: t0 + 2_000 },
          {
            type: "tool.finished",
            sessionId: sid,
            call: readCall,
            result: { ok: true, output: "ok" },
            timestamp: t0 + 3_500,
          },
          finished(t0 + 3_500),
        ],
        replay,
      );
      expect(view.thread.items.map((item) => item.kind)).toEqual([
        "message",
        "run",
        "answer",
        "run",
      ]);
      const firstRun = view.thread.items[1];
      const secondRun = view.thread.items[3];
      if (firstRun?.kind !== "run" || secondRun?.kind !== "run")
        throw new Error("expected two runs");
      expect(firstRun.summary.turns.map((t) => t.reasoning)).toEqual([
        "I should read README first.",
      ]);
      expect(firstRun.summary.actions).toBe(0);
      expect(secondRun.summary.turns.map((t) => t.reasoning)).toEqual([""]);
      expect(secondRun.summary.actions).toBe(1);
      expect(secondRun.summary.duration).toBe(formatDuration(1_500));
    }
  });

  test("empty message.started before a tool call never splits reasoning from its tool calls", () => {
    const t0 = 40_000;
    const readCall = { id: "c-1", name: "read", args: { path: "package.json" } };
    const view = runView([
      started("Inspect", t0),
      { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 100 },
      { type: "reasoning.delta", sessionId: sid, text: "Check package.json", timestamp: t0 + 200 },
      { type: "message.started", sessionId: sid, timestamp: t0 + 600 },
      msgFinished("", "Check package.json", [readCall], t0 + 800, t0 + 200),
      { type: "tool.started", sessionId: sid, call: readCall, timestamp: t0 + 800 },
      {
        type: "tool.finished",
        sessionId: sid,
        call: readCall,
        result: { ok: true, output: "{}" },
        timestamp: t0 + 1_200,
      },
      finished(t0 + 1_200),
    ]);
    expect(view.thread.items.map((item) => item.kind)).toEqual(["message", "run"]);
    const run = view.thread.items[1];
    if (run?.kind !== "run") throw new Error("expected single run");
    expect(run.summary.actions).toBe(1);
    expect(run.summary.turns[0]?.reasoning).toBe("Check package.json");
  });

  test("message.reset clears partial reasoning on retry without leaving an empty Worked block, while preserving reasoning on completion_deferred", () => {
    const t0 = 50_000;
    const retryView = runView([
      started("Retry test", t0),
      { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 100 },
      {
        type: "reasoning.delta",
        sessionId: sid,
        text: "Partial stale thought",
        timestamp: t0 + 200,
      },
      { type: "message.reset", sessionId: sid, reason: "network", timestamp: t0 + 500 },
      { type: "message.started", sessionId: sid, timestamp: t0 + 800 },
      { type: "message.delta", sessionId: sid, text: "Clean reply", timestamp: t0 + 800 },
      msgFinished("Clean reply", "", [], t0 + 1_000),
      finished(t0 + 1_000),
    ]);
    expect(retryView.thread.items.map((item) => item.kind)).toEqual(["message", "answer"]);

    const deferredView = runView([
      started("Defer test", t0),
      { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 100 },
      { type: "reasoning.delta", sessionId: sid, text: "Verified reasoning", timestamp: t0 + 200 },
      { type: "message.started", sessionId: sid, timestamp: t0 + 1_200 },
      {
        type: "message.delta",
        sessionId: sid,
        text: "<complete>Premature</complete>",
        timestamp: t0 + 1_200,
      },
      {
        type: "message.reset",
        sessionId: sid,
        reason: "completion_deferred",
        timestamp: t0 + 1_500,
      },
      msgFinished("Still checking.", "Verified reasoning", [], t0 + 1_600, t0 + 200),
      finished(t0 + 1_600),
    ]);
    expect(deferredView.thread.items.map((item) => item.kind)).toEqual([
      "message",
      "run",
      "answer",
    ]);
    const run = deferredView.thread.items[1];
    if (run?.kind !== "run") throw new Error("expected run");
    expect(run.summary.turns[0]?.reasoning).toBe("Verified reasoning");
    expect(run.summary.turns[0]?.reasoningMs).toBe(1_000);
  });

  test("Talker mid-run chat with reasoning while Worker is thinking never duplicates Worker thought and seals Talker thought promptly", () => {
    const t0 = 60_000;
    const bashCall = { id: "w-bash", name: "bash", args: { command: "bun test" } };
    const view = runView([
      started("Run tests", t0, "talker"),
      wrapWorker(
        { type: "session.started", sessionId: wid, provider: "p", model: "m", prompt: "Run tests" },
        t0 + 100,
      ),
      finished(t0 + 150),
      wrapWorker({ type: "turn.started", sessionId: wid, turn: 1 }, t0 + 200),
      wrapWorker(
        { type: "reasoning.delta", sessionId: wid, text: "Worker planning tests." },
        t0 + 300,
      ),
      started("Quick question", t0 + 1_000, "talker"),
      { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 1_100 },
      {
        type: "reasoning.delta",
        sessionId: sid,
        text: "Talker answering user.",
        timestamp: t0 + 1_200,
      },
      { type: "message.started", sessionId: sid, timestamp: t0 + 1_500 },
      {
        type: "message.delta",
        sessionId: sid,
        text: "Sure, still running.",
        timestamp: t0 + 1_500,
      },
      msgFinished("Sure, still running.", "Talker answering user.", [], t0 + 1_800, t0 + 1_200),
      finished(t0 + 1_800),
      wrapWorker(
        {
          type: "message.finished",
          sessionId: wid,
          text: "",
          reasoning: "Worker planning tests.",
          toolCalls: [bashCall],
        },
        t0 + 2_200,
        t0 + 300,
      ),
      wrapWorker({ type: "tool.started", sessionId: wid, call: bashCall }, t0 + 2_200),
      wrapWorker(
        {
          type: "tool.finished",
          sessionId: wid,
          call: bashCall,
          result: { ok: true, output: "pass" },
        },
        t0 + 3_000,
      ),
      wrapWorker({ type: "session.finished", sessionId: wid, result: doneResult(wid) }, t0 + 3_000),
    ]);

    const visible = view.thread.items.filter((item) => item.kind !== "worker");
    expect(visible.map((item) => item.kind)).toEqual([
      "message",
      "run",
      "message",
      "run",
      "answer",
      "run",
    ]);
    const runs = visible.filter((item) => item.kind === "run");
    expect(runs[0]?.summary.turns.map((t) => t.reasoning)).toEqual(["Worker planning tests."]);
    expect(runs[0]?.summary.live).toBe(false);
    expect(runs[1]?.summary.turns.map((t) => t.reasoning)).toEqual(["Talker answering user."]);
    expect(runs[1]?.summary.live).toBe(false);
    expect(runs[2]?.summary.turns.map((t) => t.reasoning)).toEqual([""]);
    expect(runs[2]?.summary.actions).toBe(1);
    expect(runs[2]?.summary.live).toBe(false);
  });

  test("interleaved message.delta then reasoning.delta then message.finished produces one Worked block above the answer", () => {
    const t0 = 70_000;
    const view = runView([
      started("Interleaved", t0),
      { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 100 },
      { type: "message.started", sessionId: sid, timestamp: t0 + 200 },
      { type: "message.delta", sessionId: sid, text: "First part ", timestamp: t0 + 200 },
      { type: "reasoning.delta", sessionId: sid, text: "Mid-turn check", timestamp: t0 + 400 },
      { type: "message.delta", sessionId: sid, text: "second part.", timestamp: t0 + 900 },
      msgFinished("First part second part.", "Mid-turn check", [], t0 + 1_100, t0 + 400),
      finished(t0 + 1_100),
    ]);
    expect(view.thread.items.map((item) => item.kind)).toEqual(["message", "run", "answer"]);
    const run = view.thread.items[1];
    if (run?.kind !== "run") throw new Error("expected run");
    expect(run.summary.turns).toHaveLength(1);
    expect(run.summary.turns[0]?.reasoning).toBe("Mid-turn check");
    expect(run.summary.turns[0]?.reasoningMs).toBe(700);
  });

  test("steer.applied mid-run starts the next turn in a fresh segment with its own timestamp and already-registered calls never spawn an empty trailing run", () => {
    const t0 = 80_000;
    const read1 = { id: "r1", name: "read", args: { path: "a.ts" } };
    const read2 = { id: "r2", name: "read", args: { path: "b.ts" } };
    const view = runView([
      started("Read a.ts", t0),
      { type: "turn.started", sessionId: sid, turn: 1, timestamp: t0 + 100 },
      { type: "tool.started", sessionId: sid, call: read1, timestamp: t0 + 200 },
      {
        type: "tool.finished",
        sessionId: sid,
        call: read1,
        result: { ok: true, output: "a" },
        timestamp: t0 + 1_000,
      },
      { type: "steer.applied", sessionId: sid, text: "Also read b.ts", timestamp: t0 + 1_500 },
      { type: "turn.started", sessionId: sid, turn: 2, timestamp: t0 + 2_000 },
      { type: "reasoning.delta", sessionId: sid, text: "Now reading b.ts", timestamp: t0 + 2_200 },
      { type: "tool.started", sessionId: sid, call: read2, timestamp: t0 + 2_500 },
      {
        type: "tool.finished",
        sessionId: sid,
        call: read2,
        result: { ok: true, output: "b" },
        timestamp: t0 + 3_000,
      },
      msgFinished("Read both.", "Now reading b.ts", [read2], t0 + 3_100),
      finished(t0 + 3_100),
    ]);
    expect(view.thread.items.map((item) => item.kind)).toEqual([
      "message",
      "run",
      "message",
      "run",
      "answer",
    ]);
    const runs = view.thread.items.filter((item) => item.kind === "run");
    expect(runs).toHaveLength(2);
    expect(runs[0]?.summary.turns).toHaveLength(1);
    expect(runs[1]?.summary.turns).toHaveLength(1);
    expect(runs[1]?.summary.turns[0]?.reasoning).toBe("Now reading b.ts");
    expect(runs[1]?.summary.duration).toBe(formatDuration(1_100));
  });
});
