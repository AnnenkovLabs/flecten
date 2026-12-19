import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Difficulty } from "../../shared/difficulty";
import { FRESH_LOOK_AGENT } from "../../shared/fresh-look";
import { safeToResume } from "../../src/app/recovery-safety";
import { PageRuntime } from "../../src/core/pages/runtime";
import type { SessionOptions } from "../../src/core/session/options";
import { createSession } from "../../src/core/session/session";
import { createSubagentRuntime } from "../../src/core/subagents/factory";
import type { SubagentChildRequest, SubagentChildResult } from "../../src/core/subagents/types";
import type { Event, Message, RunResult, SessionEvent } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { eventSchema } from "../../src/store/events/read";
import { replayMessages } from "../../src/store/events/replay";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";

const cleanup: Array<() => Promise<unknown>> = [];
afterEach(async () => {
  for (const close of cleanup.splice(0).reverse()) await close();
});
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
const finish = (summary: string) => say(`<summary>${summary}</summary>`);
let calls = 0;
const use = (name: string, args: unknown): ModelEvent[] => [
  { type: "tool_call", id: `call-${++calls}`, name, args },
  { type: "done", reason: "tool_use" },
];
const write = (path: string) => use("write", { path, content: `${path} content` });

const usage = { input: 10, output: 5, cached: 0 };
const opinion = (verdict: "agree" | "disagree", reason = ""): SubagentChildResult => ({
  text: JSON.stringify({ verdict, reason }),
  usage,
});
type Look = SubagentChildResult | ((request: SubagentChildRequest) => Promise<SubagentChildResult>);

async function play(
  scripts: ModelEvent[][],
  looks: Look[],
  {
    difficulty = "persistent",
    ...extra
  }: Partial<SessionOptions> & { difficulty?: Difficulty } = {},
) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-fresh-look-"));
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  const provider = scriptedProvider(scripts);
  const events: Event[] = [];
  const reviews: SubagentChildRequest[] = [];
  const tools = new ToolRegistry(builtinTools(), { limits });
  const runtime = createSubagentRuntime({
    toolRegistry: tools,
    runChild: async (request) => {
      reviews.push(request);
      const look = looks.shift();
      if (!look) throw new Error("unexpected look");
      return typeof look === "function" ? look(request) : look;
    },
  });
  const session = createSession({
    cwd,
    sessionId: "chat",
    provider,
    providerId: "scripted",
    model: "scripted-1",
    tools,
    system: "test",
    limits,
    maxOutputTokens: 1000,
    context: { window: 100_000, reserve: 1000 },
    loop: { maxTurns: 40, continuations: 0, parallelTools: true },
    logDir: (id) => join(cwd, "logs", id),
    subagentRunnerFactory: runtime.factory,
    onEvent: (event) => {
      events.push(eventSchema.parse(JSON.parse(JSON.stringify(event))) as Event);
    },
    ...extra,
  });
  cleanup.push(() => session.dispose());
  const running = session.send({
    type: "run",
    sessionId: "chat",
    prompt: "Build a garage",
    difficulty,
  }) as Promise<RunResult>;
  return { running, session, events, reviews, requests: provider.requests };
}
const material = (request: SubagentChildRequest | undefined) => {
  const message = request?.messages[0];
  return message?.role === "user" ? message.content : "";
};
const turns = (events: Event[]) =>
  events.flatMap((event) => (event.type === "turn.started" ? [event.turn] : []));

test("an objection sends the author back to work until the fresh look agrees", async () => {
  const h = await play(
    [
      write("garage.txt"),
      finish("The garage is ready."),
      write("door.txt"),
      finish("The door opens now."),
    ],
    [opinion("disagree", "There is no door."), opinion("agree")],
  );
  const result = await h.running;

  expect(result).toMatchObject({ pass: true, stopReason: "done", summary: "The door opens now." });
  expect(h.reviews).toHaveLength(2);
  expect(h.reviews[0]?.spec.id).toBe(FRESH_LOOK_AGENT);
  expect(h.reviews[0]?.allowedTools).toEqual(["read", "grep", "glob", "lsp"]);
  expect(h.reviews[0]?.chat).toBeUndefined();
  expect(h.reviews[0]?.parentContext).toBeUndefined();

  const first = material(h.reviews[0]);
  expect(first).toContain("Build a garage");
  expect(first).toContain("The garage is ready.");
  expect(first).toContain("- garage.txt");
  expect(first).not.toContain("Earlier objection");
  const second = material(h.reviews[1]);
  expect(second).toContain("- door.txt");
  expect(second).toContain("There is no door.");
  expect(second).toContain("The door opens now.");

  const sentBack = h.requests[2]?.messages.at(-1);
  expect(sentBack?.role === "user" ? sentBack.content : "").toContain("There is no door.");
  expect(turns(h.events)).toEqual([1, 2, 3, 4]);
  const replayed = replayMessages(h.events.map((event, index) => ({ seq: index + 1, event })));
  expect(replayed.messages).toHaveLength(h.session.getHistory().length);
});

test("an author that stands by its answer ends the run and the user sees both positions", async () => {
  const h = await play(
    [
      write("garage.txt"),
      finish("Ready."),
      use("todo", { items: [{ content: "Garage", status: "completed" }] }),
      finish("A door was never requested."),
    ],
    [opinion("disagree", "There is no door.")],
  );
  const result = await h.running;
  expect(result.stopReason).toBe("done");
  expect(result.summary).toContain("A door was never requested.");
  expect(result.summary).toContain("There is no door.");
  expect(h.reviews).toHaveLength(1);
});

test("repeating a call that already gave the same result is not new work", async () => {
  const look = () => use("glob", { pattern: "*.nothing" });
  const h = await play(
    [look(), finish("Ready."), look(), finish("Still ready.")],
    [opinion("disagree", "There is no garage.")],
  );
  expect((await h.running).summary).toContain("There is no garage.");
  expect(h.reviews).toHaveLength(1);
});

test("a completed checklist gets a fresh look, and a promise after it does not end the run", async () => {
  const h = await play(
    [
      use("todo", { items: [{ content: "Garage", status: "in_progress" }] }),
      write("garage.txt"),
      use("todo", { items: [{ content: "Garage", status: "completed" }] }),
      say("Everything on the list is done."),
      write("door.txt"),
      say("Now I will paint the door."),
      write("paint.txt"),
      finish("Painted."),
    ],
    [opinion("disagree", "There is no door."), opinion("agree")],
  );
  expect(await h.running).toMatchObject({ stopReason: "done", summary: "Painted." });
  expect(h.reviews).toHaveLength(2);
});

test("other modes and chats reviewed by Twin do not get a second reviewer", async () => {
  const flash = await play([write("a.txt"), finish("Done.")], [], { difficulty: "flash" });
  expect((await flash.running).summary).toBe("Done.");
  const twin = await play([write("a.txt"), finish("Done.")], [], {
    reviewedOutside: async () => true,
  });
  expect((await twin.running).summary).toBe("Done.");
  const talker = await play([finish("Hi.")], [], { role: "talker" });
  await talker.running;
  expect([flash, twin, talker].flatMap((h) => h.reviews)).toEqual([]);
});

test("a look that fails is reported instead of passing for agreement", async () => {
  const failed = await play(
    [finish("Ready.")],
    [{ text: "", usage, error: "Provider is unavailable." }],
  );
  const result = await failed.running;
  expect(result.stopReason).toBe("done");
  expect(result.summary).toContain("Ready.");
  expect(result.summary).toContain("Provider is unavailable.");
});

const untilAborted = (started: () => void) => (request: SubagentChildRequest) =>
  new Promise<SubagentChildResult>((resolve) => {
    started();
    request.signal.addEventListener("abort", () => resolve({ text: "", usage, error: "aborted" }));
  });

test("Stop ends the fresh look together with the run", async () => {
  const started = Promise.withResolvers<void>();
  const h = await play([finish("Ready.")], [untilAborted(started.resolve)]);
  await started.promise;
  await h.session.send({ type: "stop" });
  expect((await h.running).stopReason).toBe("stopped");
});

test("time running out during the look keeps the finished result and says it was not checked", async () => {
  const h = await play([finish("Ready.")], [untilAborted(() => {})], {
    budgets: { maxWallClockMs: 300 },
  });
  const result = await h.running;
  expect(result.stopReason).toBe("done");
  expect(result.summary).toStartWith("Ready.\n\nThe independent look");
});

test("a run that was sent back for more work can recover after a crash", async () => {
  const h = await play(
    [finish("Ready."), write("door.txt"), finish("Done.")],
    [opinion("disagree", "There is no door."), opinion("agree")],
  );
  await h.running;
  const journal = h.events as SessionEvent[];
  const claimed = journal.findIndex((event) => event.type === "message.finished");
  const resumedTurn = journal.findIndex(
    (event) => event.type === "turn.started" && event.turn === 2,
  );
  expect(safeToResume(journal.slice(0, claimed + 1))).toBe(false);
  expect(safeToResume(journal.slice(0, resumedTurn + 1))).toBe(true);
});

test("a published page result cannot finish the work that follows it", () => {
  const summary = (finalResult: string): Message =>
    ({
      role: "user",
      content: "Checkpoint",
      contextSummary: { checkpoint: { finalResult } },
    }) as unknown as Message;
  const history: Message[] = [summary("The garage is ready.")];
  expect(new PageRuntime(history).finalResult()).toBe("The garage is ready.");
  for (const content of ["<summary>The garage is ready.</summary>", "The garage is ready."])
    expect(
      new PageRuntime([
        ...history,
        { role: "assistant", content, reasoning: "", toolCalls: [] },
      ]).finalResult(),
    ).toBeUndefined();
});
