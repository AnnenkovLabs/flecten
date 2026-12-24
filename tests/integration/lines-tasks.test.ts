import { expect, spyOn, test } from "bun:test";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { Event } from "../../src/core/types";
import type { Line } from "../../src/lines/line";
import { checkGate } from "../../src/lines/model";
import type { ModelEvent } from "../../src/providers/types";
import { waitFor } from "../helpers/daemon";
import { fixture } from "../helpers/lines";

test("tasks name every missing field, continue sends the given words, and stopping keeps a queued task", () =>
  fixture([], async (app, project) => {
    const line = app.lines?.first;
    if (!line) throw new Error("Missing Lines workspace");
    await expect(line.tasks.perform({ operation: "status" }, line.signal)).rejects.toThrow(
      "status needs project and sessionId.",
    );
    const sent: unknown[] = [];
    spyOn(line.tasks, "connect").mockResolvedValue(async (type, args) => {
      sent.push([type, args]);
      return { ok: true };
    });
    await line.tasks.perform(
      { operation: "continue", project, sessionId: "s", text: "Also add tests" },
      line.signal,
    );
    expect(sent).toEqual([
      ["run", { sessionId: "s", prompt: "Also add tests", continuation: false, origin: "lines" }],
    ]);
  }));

/** One queued sandbox task whose computer is online and answers through `send`. */
function queue(line: Line, project: string, send: (type: string) => Promise<unknown>) {
  const at = new Date().toISOString();
  const item = { sessionId: "queued_1", project, title: "Later", threadId: "later" };
  const rest = { prompt: "Later", sandbox: true, computer: "Laptop", createdAt: at };
  line.tasks.queue.push({ ...item, ...rest });
  line.book.tasks.push({ ...item, state: "queued", startedAt: at, updatedAt: at });
  spyOn(line.tasks, "computers").mockResolvedValue([
    { id: "laptop", name: "Laptop", online: true, projects: [{ name: "app", path: project }] },
  ] as never);
  spyOn(line.tasks, "connect").mockResolvedValue(send as never);
}
const box = { ok: true, sandbox: { id: "box" }, sessionId: "s_box" };

test("a queued task stays queued until its sandbox is ready and it runs", () =>
  fixture([], async (app, project) => {
    const line = app.lines?.first;
    if (!line) throw new Error("Missing Lines workspace");
    const ready = Promise.withResolvers<unknown>();
    const sent: string[] = [];
    queue(line, project, async (type) => {
      sent.push(type);
      return type === "sandboxes.create" ? ready.promise : { ok: true };
    });
    const started = line.tasks.startQueued(line.signal);
    await waitFor(() => sent.length === 1);
    expect(line.tasks.queue).toHaveLength(1);
    await line.tasks.startQueued(line.signal);
    expect(sent).toEqual(["sandboxes.create"]);
    ready.resolve(box);
    await started;
    expect(sent).toEqual(["sandboxes.create", "run"]);
    expect(line.tasks.queue).toHaveLength(0);
    expect(line.book.tasks[0]).toMatchObject({ sessionId: "s_box", state: "running" });
  }));

test("stopping while a sandbox is made keeps the task queued and removes the sandbox", () =>
  fixture([], async (app, project) => {
    const line = app.lines?.first;
    if (!line) throw new Error("Missing Lines workspace");
    const ready = Promise.withResolvers<unknown>();
    const sent: string[] = [];
    queue(line, project, async (type) => {
      sent.push(type);
      return type === "sandboxes.create" ? ready.promise : { ok: true };
    });
    const stopping = new AbortController();
    const started = line.tasks.startQueued(stopping.signal);
    await waitFor(() => sent.length === 1);
    stopping.abort();
    await started;
    expect(line.tasks.queue).toHaveLength(1);
    expect(line.book.tasks[0]?.state).toBe("queued");
    ready.resolve(box);
    await waitFor(() => sent.length === 2);
    expect(sent).toEqual(["sandboxes.create", "sandboxes.remove"]);
  }));

test("the gate reads fenced JSON, cuts a long reason and wakes when it fails, unless stopping", () => {
  const answer = (delta: string): ModelEvent[] => [
    { type: "text", delta },
    { type: "done", reason: "end" },
  ];
  const long = JSON.stringify({ act: false, reason: "x".repeat(400) });
  return fixture(
    [answer("```json\n" + long + "\n```"), answer("no idea"), answer("no idea")],
    async (app, _project, model) => {
      const line = app.lines?.first;
      if (!line) throw new Error("Missing Lines workspace");
      const entry = line.book.entry({
        kind: "plugin",
        source: "Mail",
        reason: "plugin",
        decision: "woke",
      });
      expect(await checkGate(line, entry, "New mail")).toEqual({
        act: false,
        reason: "x".repeat(300),
      });
      expect(model.requests[0]).toMatchObject({ reasoning: "none", maxTokens: 4096 });
      expect(await checkGate(line, entry, "New mail")).toEqual({
        act: true,
        reason: "gate failed",
      });
      line.controller.abort();
      expect(await checkGate(line, entry, "New mail")).toEqual({
        act: false,
        reason: "gate failed",
      });
    },
  );
});

test("the wake check runs on the small tasks model, not on a free one nobody chose, and logs why it failed", () =>
  fixture(
    [
      [
        { type: "text", delta: '{"act": false, "reason": "Routine"}' },
        { type: "done", reason: "end" },
      ],
    ],
    async (app, _project, model) => {
      const home = app.lines;
      if (!home) throw new Error("Missing Lines workspace");
      const free = { models: { free: { cost: { input: 0, output: 0 } } } };
      const paid = { models: { small: { cost: { input: 1, output: 1 } } }, apiKey: "key-12345" };
      const provider = { protocol: "openai-chat", baseUrl: "https://example.test/v1" };
      const config = HarnessConfigSchema.parse({
        ...home.options.config(),
        providers: { broken: { ...provider, ...free }, works: { ...provider, ...paid } },
        smallTasks: { provider: "works", model: "small" },
        provider: "works",
        model: "small",
      });
      spyOn(home.options, "config").mockReturnValue(config);
      const events: Event[] = [];
      home.record = (event) => events.push(event);
      const { first } = home;
      const entry = first.book.entry({
        kind: "watch",
        source: "Checks",
        reason: "watch",
        decision: "woke",
      });
      expect(await checkGate(first, entry, "Checks passed")).toEqual({
        act: false,
        reason: "Routine",
      });
      expect(model.requests.at(-1)?.model).toBe("small");
      expect(events).toEqual([]);
      // biome-ignore lint/correctness/useYield: the provider fails before its first event.
      spyOn(model, "stream").mockImplementation(async function* () {
        throw new Error("404 for key-12345");
      });
      expect((await checkGate(first, entry, "Checks passed")).act).toBe(true);
      expect(events).toMatchObject([{ type: "error", code: "gate_failed" }]);
      expect(JSON.stringify(events)).toContain("works/small: Error: 404");
      expect(JSON.stringify(events)).not.toContain("key-12345");
    },
  ));

test("a scout is stopped by ten minutes of silence, not by its total time", () =>
  fixture([], async (app, _project, model) => {
    const line = app.lines?.first;
    if (!line) throw new Error("Missing Lines workspace");
    const idle: (() => void)[] = [];
    const real = globalThis.setTimeout;
    const timers = spyOn(globalThis, "setTimeout").mockImplementation(((
      run: () => void,
      ms?: number,
    ) => {
      if (ms === 600_000 && new Error().stack?.includes("scout.ts")) idle.push(run);
      return real(run, ms);
    }) as typeof setTimeout);
    const stream = spyOn(model, "stream").mockImplementation(async function* (_request, signal) {
      yield { type: "text", delta: "Looking" };
      await new Promise((_resolve, reject) =>
        signal?.addEventListener("abort", () => reject(signal.reason), { once: true }),
      );
    });
    try {
      const id = await line.watches.save({
        title: "Mail",
        instruction: "Check mail",
        news: "New mail",
        when: { every: { minutes: 60 } },
        respectRest: false,
        enabled: true,
      });
      const run = line.watches.start(line.watches.get(id), Date.now());
      await waitFor(() => stream.mock.calls.length > 0);
      // Every session event arms a new timer, so only the last one is live.
      await waitFor(() => idle.length > 1);
      await Bun.sleep(50);
      idle.at(-1)?.();
      await run;
      expect(line.watches.get(id).lastResult).toBe("failed");
    } finally {
      timers.mockRestore();
    }
  }));
