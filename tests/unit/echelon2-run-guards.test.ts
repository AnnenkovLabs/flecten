import { describe, expect, test } from "bun:test";
import { sandwichReasoning } from "../../src/core/loop/reasoning-policy";
import { StepReflectionTracker } from "../../src/core/loop/reflection";
import { StuckDetector } from "../../src/core/loop/stuck-detector";

const ok = (output = "") => ({ ok: true, output });
const fail = (error = "boom") => ({ ok: false, output: "", error });
const call = (name: string, args: Record<string, unknown> = {}) => ({ id: "c", name, args });

describe("cache-safe reasoning policy", () => {
  test("preserves top-level effort constant across turns to avoid KV-cache invalidation", () => {
    expect(sandwichReasoning({ turn: 1, hasMutations: false, boost: false })).toBeUndefined();
    expect(sandwichReasoning({ turn: 1, hasMutations: false, boost: false, base: "high" })).toBe(
      "high",
    );
    expect(sandwichReasoning({ turn: 3, hasMutations: true, boost: false, base: "high" })).toBe(
      "high",
    );
    expect(sandwichReasoning({ turn: 4, hasMutations: true, boost: true, base: "high" })).toBe(
      "high",
    );
  });
  test("keeps explicit low and explicit max effort unchanged on every turn", () => {
    expect(sandwichReasoning({ turn: 1, hasMutations: false, boost: true, base: "low" })).toBe(
      "low",
    );
    expect(sandwichReasoning({ turn: 1, hasMutations: false, boost: false, base: "max" })).toBe(
      "max",
    );
    expect(sandwichReasoning({ turn: 5, hasMutations: true, boost: false, base: "max" })).toBe(
      "max",
    );
  });
});

describe("stuck detector", () => {
  test("flags A -> B -> A edit ping-pong one step up the ladder", () => {
    const stuck = new StuckDetector();
    expect(stuck.observeFileState("a.ts", "one")).toBeUndefined();
    expect(stuck.observeFileState("a.ts", "two")).toBeUndefined();
    const hit = stuck.observeFileState("a.ts", "one");
    expect(hit?.kind).toBe("edit_ping_pong");
    expect(hit?.escalation).toBe("fresh_hypothesis");
    expect(hit?.notice).toContain("a.ts");
  });
  test("a repeated failing command first raises reasoning", () => {
    const stuck = new StuckDetector();
    const bash = call("bash", { command: "bun test" });
    const failed = { ok: false, output: "", error: "exit 1", data: { exitCode: 1 } };
    expect(stuck.observe(bash, failed)).toBeUndefined();
    expect(stuck.observe(bash, failed)).toBeUndefined();
    const hit = stuck.observe(bash, failed);
    expect(hit?.kind).toBe("shell_repeat");
    expect(hit?.escalation).toBe("raise_reasoning");
  });
});

describe("step reflection", () => {
  test("two failures in a row give one notice, then a cooldown", () => {
    const tracker = new StepReflectionTracker();
    expect(tracker.observe(call("edit"), fail())).toBeUndefined();
    expect(tracker.observe(call("edit"), fail())).toContain("2 tool calls in a row failed");
    expect(tracker.observe(call("edit"), fail())).toBeUndefined();
  });
  test("a long exploration streak suggests batch_exec when it is available", () => {
    const tracker = new StepReflectionTracker({ batchExecAvailable: true });
    let seen: string | undefined;
    for (let index = 0; index < 8; index += 1) seen = tracker.observe(call("grep"), ok()) ?? seen;
    expect(seen).toContain("batch_exec");
  });
});

describe("run guards", () => {
  test("an edit that restores an earlier file state gets a ping-pong notice", async () => {
    const { mkdtemp, writeFile } = await import("node:fs/promises");
    const { tmpdir } = await import("node:os");
    const { join } = await import("node:path");
    const { RunGuards } = await import("../../src/core/loop/run-guards");
    const dir = await mkdtemp(join(tmpdir(), "flecten-guards-"));
    const path = join(dir, "a.ts");
    const events: unknown[] = [];
    const guards = new RunGuards({
      emit: (event: unknown) => events.push(event),
      toolContext: { cwd: dir },
      tools: { specs: () => [] },
      guards: {},
    } as never);
    const editResult = { ok: true, output: "", data: { kind: "file", path } };
    const notices: Array<string | undefined> = [];
    for (const content of ["one", "two", "one"]) {
      await writeFile(path, content);
      notices.push((await guards.observe(call("edit", { path }), editResult)).notice);
    }
    expect(notices[0]).toBeUndefined();
    expect(notices[1]).toBeUndefined();
    expect(notices[2]).toContain("ping-pong");
    expect(events).toEqual([{ type: "guard.stuck" }]);
  });
});
