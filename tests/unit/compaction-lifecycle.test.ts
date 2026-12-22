import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { interruptedCompactions } from "../../src/app/compaction-recovery";
import { createSession } from "../../src/core/session/session";
import type { Event, Message } from "../../src/core/types";
import type { ModelProvider } from "../../src/providers/types";
import { projectBranches } from "../../src/store/events/branches";
import { withEnvelope } from "../../src/store/events/envelope";
import { replayMessages } from "../../src/store/events/replay";
import { ToolRegistry } from "../../src/tools/registry";
import { applyCompaction, settleCompactions } from "../../ui/src/lib/run/compaction-row";
import type { ThreadItem } from "../../ui/src/lib/types";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};
const SUMMARY = JSON.stringify({
  progress: "Did the earlier work",
  locations: "a.ts",
  instructions: "none",
  nextSteps: "continue",
  risks: "none",
});
const words = (tag: string) => Array.from({ length: 700 }, (_, i) => `${tag}${i}`).join(" ");

/** Summaries and turns wait for `release` while `hold` is set, and honour the signal. */
function slowProvider() {
  const state = { hold: false, summaries: 0, release: () => {} };
  const provider: ModelProvider = {
    id: "slow",
    model: "slow-1",
    async *stream(request, signal) {
      const summary =
        request.toolChoice === "none" || request.responseFormat?.name === "page_summary";
      if (summary) state.summaries += 1;
      if (state.hold) {
        await new Promise<void>((resolve, reject) => {
          state.release = resolve;
          signal.addEventListener("abort", () => reject(new Error("aborted")), { once: true });
        });
      }
      yield { type: "text", delta: summary ? SUMMARY : words("reply") };
      yield { type: "done", reason: "end" };
    },
  };
  return { provider, state };
}

async function harness(window = 100_000, saved: Event[] = [], sessionId?: string) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-compaction-life-"));
  dirs.push(cwd);
  const { provider, state } = slowProvider();
  const events = saved;
  const replay = (list: readonly Event[]) =>
    replayMessages(
      projectBranches(list.map((event, index) => withEnvelope(event, index + 1))).envelopes,
    ).messages;
  const session = createSession({
    cwd,
    provider,
    providerId: provider.id,
    model: provider.model,
    system: "system",
    tools: new ToolRegistry([], { limits }),
    limits,
    maxOutputTokens: 500,
    context: { window, reserve: 1000 },
    loop: { maxTurns: 2, continuations: 0, parallelTools: false },
    logDir: () => join(cwd, "logs"),
    onEvent: (event) => void events.push(event),
    loadHistory: async () => replay(events),
    ...(sessionId ? { sessionId } : {}),
  });
  const run = (prompt: string, id?: string) =>
    session.send({ type: "run", prompt, ...(id ? { sessionId: id } : {}) }) as Promise<{
      sessionId: string;
      stopReason: string;
    }>;
  const trail = () =>
    events.flatMap((event) =>
      event.type === "context.compaction"
        ? [`${event.status}:${event.trigger}${event.reason ? `:${event.reason}` : ""}`]
        : event.type === "context.compacted"
          ? [`compacted:${event.trigger}`]
          : [],
    );
  return { session, state, events, run, trail, replay };
}

async function chat(h: Awaited<ReturnType<typeof harness>>): Promise<string> {
  const first = await h.run(`first ${words("a")}`);
  await h.run(`second ${words("b")}`, first.sessionId);
  return first.sessionId;
}

const until = async (ready: () => boolean) => {
  for (let i = 0; i < 500 && !ready(); i += 1) await Bun.sleep(2);
  expect(ready()).toBe(true);
};

const text = (messages: readonly Message[]) => messages.map((m) => m.content).join("\n");

describe("compaction lifecycle", () => {
  test("an idle compaction is announced, reads as busy and ends once", async () => {
    const h = await harness();
    await chat(h);
    h.state.hold = true;
    const first = h.session.send({ type: "context.compact" });
    await until(() => h.state.summaries === 1);
    expect(h.session.isBusy()).toBe(true);
    expect(await h.session.send({ type: "context.compact" })).toEqual({
      compacted: false,
      running: true,
    });
    h.state.hold = false;
    h.state.release();
    expect(await first).toMatchObject({ compacted: true });
    expect(h.trail()).toEqual(["started:manual", "compacted:manual"]);
    expect(h.state.summaries).toBe(1);
    expect(h.session.isBusy()).toBe(false);
    // Asking again cannot grow the history.
    const summarized = text(h.session.getHistory());
    expect(await h.session.send({ type: "context.compact" })).toMatchObject({ compacted: false });
    expect(text(h.session.getHistory())).toBe(summarized);
  });

  test("stop cancels it and leaves the history untouched", async () => {
    const h = await harness();
    await chat(h);
    const before = text(h.session.getHistory());
    h.state.hold = true;
    const compacting = h.session.send({ type: "context.compact" });
    await until(() => h.state.summaries === 1);
    expect(await h.session.send({ type: "stop" })).toMatchObject({ stopped: true });
    expect(await compacting).toMatchObject({ compacted: false, reason: "aborted" });
    expect(h.trail()).toEqual(["started:manual", "cancelled:manual:aborted"]);
    expect(text(h.session.getHistory())).toBe(before);
  });

  test.each(["queue", "steer"] as const)(
    "a %s message sent during it goes out after",
    async (mode) => {
      const h = await harness();
      await chat(h);
      h.state.hold = true;
      const compacting = h.session.send({ type: "context.compact" });
      await until(() => h.state.summaries === 1);
      await h.session.send({ type: "queue.add", text: "queued question", mode });
      h.state.hold = false;
      h.state.release();
      await compacting;
      await until(() =>
        h.events.some((e) => e.type === "session.started" && e.prompt === "queued question"),
      );
      await until(() => !h.session.isBusy());
    },
  );

  test("a reopened chat compacts without a run first", async () => {
    const h = await harness();
    const id = await chat(h);
    const reopened = await harness(100_000, h.events, id);
    expect(await reopened.session.send({ type: "context.compact", action: "check" })).toMatchObject(
      { compactable: true },
    );
    expect(await reopened.session.send({ type: "context.compact" })).toMatchObject({
      compacted: true,
    });
  });

  test("a request scheduled in a run without another step is carried out after it", async () => {
    const h = await harness();
    const id = await chat(h);
    h.state.hold = true;
    const running = h.run("third", id);
    await until(() => h.events.filter((e) => e.type === "session.started").length === 3);
    await Bun.sleep(10);
    expect(await h.session.send({ type: "context.compact" })).toEqual({ scheduled: true });
    await h.session.send({ type: "context.compact" });
    h.state.hold = false;
    h.state.release();
    await running;
    await until(() => h.trail().includes("compacted:manual"));
    expect(h.trail()).toEqual(["scheduled:manual", "started:manual", "compacted:manual"]);
  });

  test("cancel drops a scheduled request", async () => {
    const h = await harness();
    const id = await chat(h);
    h.state.hold = true;
    const running = h.run("third", id);
    await until(() => h.events.filter((e) => e.type === "session.started").length === 3);
    await Bun.sleep(10);
    await h.session.send({ type: "context.compact" });
    expect(await h.session.send({ type: "context.compact", action: "cancel" })).toEqual({
      cancelled: true,
    });
    h.state.hold = false;
    h.state.release();
    await running;
    expect(h.trail()).toEqual(["scheduled:manual", "cancelled:manual:aborted"]);
  });

  test("stopping an automatic compaction does not count against the summarizer", async () => {
    const h = await harness(6000);
    const id = await chat(h);
    h.events.length = 0;
    for (let attempt = 0; attempt < 3; attempt += 1) {
      h.state.hold = true;
      const calls = h.state.summaries;
      const running = h.run(`again ${words(`c${attempt}`)}`, id);
      await until(() => h.state.summaries > calls);
      await h.session.send({ type: "stop", mode: "graceful" });
      expect((await running).stopReason).toBe("stopped");
    }
    h.state.hold = false;
    expect((await h.run("final", id)).stopReason).toBe("end");
    expect(h.trail().filter((line) => line.startsWith("cancelled:automatic"))).toHaveLength(3);
    expect(h.trail().at(-1)).toBe("compacted:automatic");
  });
});

describe("going back across a compaction", () => {
  test("each branch keeps exactly the history of its message", async () => {
    const h = await harness();
    const id = await chat(h);
    await h.session.send({ type: "context.compact" });
    await h.run("after the summary", id);
    const envelopes = () => h.events.map((event, index) => withEnvelope(event, index + 1, id));
    const seqOf = (prompt: string) => {
      const found = envelopes().find(
        ({ event }) => event.type === "session.started" && event.prompt.startsWith(prompt),
      );
      if (!found) throw new Error(prompt);
      return found.seq;
    };
    const edit = (branchId: string, parentBranchId: string, seq: number, prompt: string) => {
      h.events.push(
        {
          type: "history.edited",
          sessionId: id,
          branchId,
          parentBranchId,
          messageId: `m_${seq}`,
          targetSequence: seq,
        },
        { type: "session.started", sessionId: id, provider: "p", model: "m", prompt },
      );
    };
    const history = () => text(h.replay(h.events));
    const summary = "Context summary from earlier work";

    // Later than the compaction: the summary stays in force.
    edit("v_late", "original", seqOf("after the summary"), "late edit");
    expect(history()).toContain(summary);
    expect(history()).toContain("late edit");

    // Earlier than the compaction: the original messages come back in full.
    edit("v_early", "v_late", seqOf("second"), "early edit");
    expect(history()).not.toContain(summary);
    expect(history()).toContain(words("a"));

    // Back to the other version and again: the compaction comes and goes with it.
    for (let round = 0; round < 2; round += 1) {
      h.events.push({ type: "history.selected", sessionId: id, branchId: "original" });
      expect(history()).toContain(summary);
      h.events.push({ type: "history.selected", sessionId: id, branchId: "v_early" });
      expect(history()).not.toContain(summary);
    }
  });
});

test("a compaction a dead process never ended reads as interrupted", () => {
  const started = {
    type: "context.compaction" as const,
    sessionId: "w",
    id: "c_1",
    status: "started" as const,
    trigger: "automatic" as const,
  };
  const events: Event[] = [{ type: "worker.event", sessionId: "s", event: started }];
  const [closed] = interruptedCompactions("s", events);
  expect(closed).toMatchObject({
    type: "worker.event",
    event: { id: "c_1", status: "cancelled", reason: "interrupted" },
  });
  expect(interruptedCompactions("s", [...events, closed as Event])).toEqual([]);
});

test("one compaction is one thread row that moves only when it starts", () => {
  const items: ThreadItem[] = [];
  const event = (status: "scheduled" | "started") => ({
    type: "context.compaction" as const,
    sessionId: "s",
    id: "c_1",
    status,
    trigger: "manual" as const,
  });
  expect(applyCompaction(items, event("scheduled")).placed).toBe(false);
  items.push({ kind: "notice", id: "n", icon: "layers", tone: "info", text: "work" });
  expect(applyCompaction(items, event("started")).placed).toBe(true);
  applyCompaction(items, {
    type: "context.compacted",
    sessionId: "s",
    id: "c_1",
    pruned: 2,
    before: 182_000,
    after: 24_000,
    summary: "done so far",
  });
  settleCompactions(items, undefined, true);
  expect(items.map((item) => item.kind)).toEqual(["notice", "compaction"]);
  expect(items[1]).toMatchObject({ state: "done", after: 24_000, summary: "done so far" });
});
