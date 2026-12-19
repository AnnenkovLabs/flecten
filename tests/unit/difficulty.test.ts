import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { DIFFICULTIES, type Difficulty, lastDifficulty } from "../../shared/difficulty";
import { sessionHandlers } from "../../src/app/server-session-handlers";
import type { AppService } from "../../src/app/service";
import { parseCliArgs } from "../../src/cli/index";
import { createSession } from "../../src/core/session/session";
import { createSubagentRuntime } from "../../src/core/subagents/factory";
import type { SubagentChildRequest } from "../../src/core/subagents/types";
import type { Event } from "../../src/core/types";
import type { ModelEvent, ModelRequest } from "../../src/providers/types";
import { eventSchema } from "../../src/store/events/read";
import { replayMessages } from "../../src/store/events/replay";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";
import { untimed } from "../helpers/message-time";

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
const say = (delta = "<summary>Done.</summary>"): ModelEvent[] => [
  { type: "text", delta },
  { type: "done", reason: "end" },
];

/** One chat over a real journal; `reopen` starts a fresh process from it. */
async function chat(scripts: ModelEvent[][], spawn?: (request: SubagentChildRequest) => void) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-difficulty-"));
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  const provider = scriptedProvider(scripts);
  const events: Event[] = [];
  const tools = new ToolRegistry(builtinTools(), { limits });
  const runtime = createSubagentRuntime({
    specs: [
      {
        id: "helper",
        name: "Helper",
        description: "Helps",
        systemPrompt: "Help.",
        allowedTools: ["read"],
        permissions: [],
        budget: { maxTurns: 2, maxTokens: 10_000 },
        resultSchema: z.object({ summary: z.string() }),
      },
    ],
    toolRegistry: tools,
    runChild: async (request) => {
      spawn?.(request);
      return {
        text: JSON.stringify({ summary: "Helped." }),
        usage: { input: 0, output: 0, cached: 0 },
      };
    },
  });
  const open = () => {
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
      loop: { maxTurns: 20, continuations: 0, parallelTools: true },
      logDir: (id) => join(cwd, "logs", id),
      subagentRunnerFactory: runtime.factory,
      loadHistory: async () =>
        replayMessages(events.map((event, index) => ({ seq: index + 1, event }))).messages,
      onEvent: (event) => {
        events.push(eventSchema.parse(JSON.parse(JSON.stringify(event))) as Event);
      },
    });
    cleanup.push(() => session.dispose());
    return session;
  };
  let session = open();
  return {
    events,
    requests: provider.requests,
    reopen: () => {
      session = open();
    },
    compact: () => session.send({ type: "context.compact" }),
    run: (prompt: string, difficulty?: Difficulty) =>
      session.send({
        type: "run",
        sessionId: "chat",
        prompt,
        ...(difficulty ? { difficulty } : {}),
      }),
  };
}

const users = (request: ModelRequest | undefined) =>
  untimed(request?.messages).flatMap((message) =>
    message.role === "user" ? [message.content] : [],
  );
const headings = (request: ModelRequest | undefined) =>
  users(request)
    .join("\n")
    .match(/^## Difficulty: .+$/gm) ?? [];
const starts = (events: Event[]) =>
  events.filter((event) => event.type === "session.started") as Extract<
    Event,
    { type: "session.started" }
  >[];

describe("a chat with a difficulty", () => {
  test("receives the mode once, keeps it, and is told when it is switched off", async () => {
    const h = await chat(Array.from({ length: 5 }, () => say()));
    await h.run("Fix the login bug", "cardinal");
    await h.run("Now the logout bug", "cardinal");
    await h.run("And this one");
    await h.run("Rename a variable", "standard");
    await h.run("One more", "standard");

    expect(headings(h.requests[0])).toEqual(["## Difficulty: Cardinal"]);
    expect(users(h.requests[0])[0]).toStartWith("Fix the login bug\n\n## Difficulty: Cardinal");
    expect(headings(h.requests[2])).toEqual(["## Difficulty: Cardinal"]);
    expect(headings(h.requests[4])).toEqual(["## Difficulty: Cardinal", "## Difficulty: Standard"]);
    expect(starts(h.events).map((event) => [event.prompt, event.difficulty])).toEqual([
      ["Fix the login bug", "cardinal"],
      ["Now the logout bug", "cardinal"],
      ["And this one", "cardinal"],
      ["Rename a variable", "standard"],
      ["One more", "standard"],
    ]);
  });

  test("adds nothing to a chat that never left Standard", async () => {
    const h = await chat([say(), say()]);
    await h.run("Hello", "standard");
    await h.run("Hello again");
    expect(users(h.requests[1])).toEqual(["Hello", "Hello again"]);
    expect(starts(h.events).some((event) => event.input || event.difficulty)).toBe(false);
  });

  test("keeps the mode across a restart without repeating it", async () => {
    const h = await chat([say(), say(), say()]);
    await h.run("First", "flash");
    h.reopen();
    await h.run("Second", "flash");
    await h.run("Third", "crash-test");
    expect(headings(h.requests[1])).toEqual(["## Difficulty: Flash"]);
    expect(headings(h.requests[2])).toEqual(["## Difficulty: Flash", "## Difficulty: Crash Test"]);
  });

  test.each(["ux-overthink", "standard"] as const)(
    "compaction restates %s, also for a restarted chat",
    async (last) => {
      const long = `${"A long report about the work. ".repeat(400)}<summary>Done.</summary>`;
      const h = await chat([say(long), say(long), say(long), say("not a summary"), say()]);
      await h.run("Build a garage", "cardinal");
      await h.run("Paint it", last);
      await h.run("Continue");
      expect(await h.compact()).toMatchObject({ compacted: true });
      const compacted = h.events.find((event) => event.type === "context.compacted");
      expect(compacted).toMatchObject({ difficulty: last });
      h.reopen();
      await h.run("Next", last);
      const heading = last === "standard" ? "Standard" : "UX Overthink";
      const seen = headings(h.requests.at(-1));
      expect(seen.at(-1)).toBe(`## Difficulty: ${heading}`);
      expect(users(h.requests.at(-1)).at(-1)).toBe("Next");
    },
  );

  test.each([
    ["flash", "flash"],
    ["cardinal", undefined],
  ] as const)("in %s hands its subagents %s", async (mode, inherited) => {
    const spawned: SubagentChildRequest[] = [];
    const h = await chat(
      [
        [
          {
            type: "tool_call",
            id: "task-1",
            name: "task",
            args: { agent: "helper", prompt: "Look at the file." },
          },
          { type: "done", reason: "tool_use" },
        ],
        say(),
      ],
      (request) => spawned.push(request),
    );
    await h.run("Split the work", mode);
    expect(spawned).toHaveLength(1);
    expect(spawned[0]?.difficulty).toBe(inherited);
  });
});

test("every mode except Standard has its own instructions", async () => {
  const modes = DIFFICULTIES.filter((mode) => mode !== "standard");
  const texts = new Set<string>();
  for (const mode of modes) {
    const h = await chat([say()]);
    await h.run("Task", mode);
    texts.add(users(h.requests[0])[0] ?? "");
  }
  expect(texts.size).toBe(modes.length);
});

test("the last run of either role decides what a reopened chat shows", () => {
  const started = (difficulty?: Difficulty) => ({
    type: "session.started",
    ...(difficulty ? { difficulty } : {}),
  });
  expect(lastDifficulty([])).toBe("standard");
  expect(lastDifficulty([started("flash"), started()])).toBe("flash");
  expect(
    lastDifficulty([started("flash"), { type: "worker.event", event: started("cardinal") }]),
  ).toBe("cardinal");
});

test("the protocol and the CLI accept known modes and refuse the rest", () => {
  const sent: unknown[] = [];
  const errors: string[] = [];
  const app = {
    session: { send: async (command: unknown) => sent.push(command) },
  } as unknown as AppService;
  const handlers = sessionHandlers(app, (message) => errors.push(message));
  handlers.run({ type: "run", sessionId: "s1", prompt: "Go", difficulty: "flash" });
  expect(sent).toEqual([{ type: "run", sessionId: "s1", prompt: "Go", difficulty: "flash" }]);
  handlers.run({ type: "run", sessionId: "s1", prompt: "Go", difficulty: "impossible" });
  expect(sent).toHaveLength(1);
  expect(errors).toHaveLength(1);

  expect(parseCliArgs(["-p", "Go", "--difficulty", "crash-test"]).difficulty).toBe("crash-test");
  expect(() => parseCliArgs(["--difficulty", "impossible"])).toThrow("Invalid --difficulty");
});
