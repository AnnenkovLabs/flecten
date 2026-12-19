import { describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createSession } from "../../src/core/session/session";
import type { RunResult } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

const say = (delta: string): ModelEvent[] => [
  { type: "text", delta },
  { type: "done", reason: "end" },
];
let calls = 0;
const use = (name: string, args: unknown): ModelEvent[] => {
  calls += 1;
  return [
    { type: "tool_call", id: `call-${calls}`, name, args },
    { type: "done", reason: "tool_use" },
  ];
};
const look = () => use("glob", { pattern: "*" });
const todo = (...items: [content: string, status: string][]) =>
  use("todo", { items: items.map(([content, status]) => ({ content, status })) });

async function play(scripts: ModelEvent[][]) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-premature-end-"));
  try {
    const provider = scriptedProvider(scripts);
    const reasons: string[] = [];
    const outputs: string[] = [];
    const session = createSession({
      cwd,
      provider,
      providerId: "scripted",
      model: "scripted-1",
      tools: new ToolRegistry(builtinTools(), { limits }),
      system: "test",
      limits,
      maxOutputTokens: 1000,
      context: { window: 100_000, reserve: 1000 },
      loop: { maxTurns: 60, continuations: 0, parallelTools: true },
      logDir: (id) => join(cwd, "logs", id),
    });
    session.subscribe((event) => {
      if (event.type === "turn.finished") reasons.push(event.reason);
      if (event.type === "tool.finished") outputs.push(event.result.output);
    });
    const result = (await session.send({ type: "run", prompt: "build it" })) as RunResult;
    const { goal } = (await session.send({ type: "status" })) as {
      goal: { status: string; remainingCriteria: string[] };
    };
    return { result, reasons, outputs, goal, requests: provider.requests.length };
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
}

describe("announcing work without doing it", () => {
  test("every announcement after real work gets a reminder, not only the first", async () => {
    const run = await play([
      look(),
      say("Now I will write feature two."),
      look(),
      say("Next I will write feature three."),
      say("Starting feature three now."),
      look(),
      say("<summary>All three features work.</summary>"),
    ]);
    expect(run.reasons.filter((reason) => reason === "continue_protocol")).toHaveLength(3);
    expect(run.result).toMatchObject({ stopReason: "done", summary: "All three features work." });
  });

  test("a model that ignores three reminders in a row ends without a completion claim", async () => {
    const run = await play([look(), ...Array.from({ length: 10 }, () => say("I will do it now."))]);
    expect(run.requests).toBe(5);
    expect(run.reasons.at(-1)).toBe("completion_missing");
    expect(run.result.pass).toBe(false);
  });

  test("alternating one call and one announcement cannot run forever", async () => {
    const run = await play(
      Array.from({ length: 30 }, (_, index) => [
        use("glob", { pattern: `*.${index}` }),
        say(`Checked ${index}.`),
      ]).flat(),
    );
    expect(run.reasons.filter((reason) => reason === "continue_protocol")).toHaveLength(12);
    expect(run.reasons.at(-1)).toBe("completion_missing");
  });

  test("a plain answer without tools still ends at once", async () => {
    const run = await play([say("Hello.")]);
    expect(run.reasons).toEqual(["end"]);
  });
});

describe("a checklist update that leaves items out", () => {
  test("unfinished items stay open and visible until they get an explicit status", async () => {
    const run = await play([
      todo(["one", "pending"], ["two", "pending"], ["three", "pending"]),
      todo(["one", "completed"]),
      say("Done."),
      todo(["two", "completed"], ["three", "cancelled"]),
      say("<summary>Finished one and two.</summary>"),
    ]);
    expect(run.outputs[1]).toContain("1/3 completed, 2 pending");
    expect(run.outputs[1]).toContain("[ ] two");
    expect(run.outputs[1]).toContain("[ ] three");
    expect(run.reasons).not.toContain("goal_met");
    expect(run.requests).toBe(5);
    expect(run.result.stopReason).toBe("done");
    expect(run.goal).toMatchObject({ status: "met", remainingCriteria: [] });
  });

  test("dropped items block completion instead of counting as done", async () => {
    const run = await play([
      todo(["one", "pending"], ["two", "pending"]),
      todo(["one", "completed"]),
      say("Done."),
      say("Done."),
      say("Done."),
    ]);
    expect(run.reasons.at(-1)).toBe("goal_no_progress");
    expect(run.goal).toMatchObject({ status: "blocked", remainingCriteria: ["two"] });
  });

  test("clearing the checklist is not proof that the work is finished", async () => {
    const run = await play([
      todo(["one", "pending"], ["two", "pending"]),
      todo(),
      say("Done."),
      say("<summary>The plan changed; the fix is one line.</summary>"),
    ]);
    expect(run.reasons).not.toContain("goal_met");
    expect(run.reasons).toContain("continue_protocol");
    expect(run.result.stopReason).toBe("done");
  });
});
