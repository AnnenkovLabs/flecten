import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import { readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { noteFor } from "../../src/app/chats/notes";
import { chatService } from "../../src/app/chats/service";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import { SessionPermissionIntent } from "../../src/core/session/permission-intent";
import type { SessionOptions } from "../../src/core/session/session";
import type { Event } from "../../src/core/types";
import { tempProject, tempRepo } from "../helpers/review";

// Several model turns and a restart per test; loaded runners need more than the default 5 s.
setDefaultTimeout(30_000);

const LEAD = "lead-model";
const LED = "vendor/gpt-6-astra";
const PROMPT = "Delegate it.";
const WAKE = "Flecten has news from chats you lead.";
const BRIEF = "Write made.txt and report back.";

const cleanup: Array<() => Promise<unknown>> = [];
const savedHome = process.env.FLECTEN_SANDBOX_HOME;
afterEach(async () => {
  for (const close of cleanup.splice(0).reverse()) await close();
  if (savedHome === undefined) delete process.env.FLECTEN_SANDBOX_HOME;
  else process.env.FLECTEN_SANDBOX_HOME = savedHome;
});

interface Request {
  model: string;
  messages: Array<{ role: string; content?: unknown }>;
}
type Reply = string | { tool: string; args: unknown } | "hang";

const textOf = (request: Request) => JSON.stringify(request.messages);
/** Whether a tool already answered since the last message that contains `marker`. */
const answered = (request: Request, marker: string) =>
  request.messages
    .slice(request.messages.findLastIndex((m) => JSON.stringify(m).includes(marker)))
    .some((message) => message.role === "tool");

function sse(reply: Reply): Response {
  const headers = { "content-type": "text/event-stream" };
  if (reply === "hang") return new Response(new ReadableStream(), { headers });
  const chunk = (delta: unknown, finish: string) =>
    `data: ${JSON.stringify({ choices: [{ delta, finish_reason: finish }] })}\n\n`;
  const body =
    typeof reply === "string"
      ? chunk({ content: reply }, "stop")
      : chunk(
          {
            tool_calls: [
              {
                index: 0,
                id: `call_${crypto.randomUUID()}`,
                type: "function",
                function: { name: reply.tool, arguments: JSON.stringify(reply.args) },
              },
            ],
          },
          "tool_calls",
        );
  return new Response(`${body}data: [DONE]\n\n`, { headers });
}

async function until(done: () => boolean): Promise<void> {
  const deadline = Date.now() + 25_000;
  while (!done()) {
    if (Date.now() > deadline) throw new Error("timed out");
    await Bun.sleep(10);
  }
}

async function fixture(cwd: string, script: (request: Request) => Reply) {
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  const requests: Request[] = [];
  const server = Bun.serve({
    port: 0,
    idleTimeout: 0,
    async fetch(request) {
      const body = (await request.json()) as Request;
      requests.push(body);
      return sse(script(body));
    },
  });
  cleanup.push(async () => server.stop(true));
  const model = { context: 128000, output: 1024, reasoning: false };
  await writeFile(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      useDefaults: false,
      conversation: { enabled: false },
      provider: "test",
      model: LEAD,
      catalog: { autoRefresh: false },
      skills: { sources: [] },
      checkpoints: { shell: false },
      providers: {
        test: {
          protocol: "openai-chat",
          baseUrl: `http://127.0.0.1:${server.port}/v1`,
          models: { [LEAD]: model, [LED]: model },
        },
      },
    }),
  );
  const events: Event[] = [];
  let app: Awaited<ReturnType<typeof createAppService>>;
  async function open() {
    app = await createAppService(cwd);
    app.session.subscribe((event) => {
      events.push(event);
      if (event.type === "approval.requested")
        void app.session.send({
          type: "approval.respond",
          sessionId: event.sessionId,
          id: event.approval.id,
          decision: "allow_once",
        });
    });
  }
  await open();
  cleanup.push(() => app.dispose());
  const lead = `s_${crypto.randomUUID()}`;
  const by = (name: string) => requests.filter((request) => request.model === name);
  return {
    get app() {
      return app;
    },
    async restart() {
      await app.dispose();
      await open();
    },
    events,
    lead,
    by,
    run: () => app.session.send({ type: "run", sessionId: lead, prompt: PROMPT }),
    wakes: () => by(LEAD).filter((request) => textOf(request).includes(WAKE)),
  };
}

const start = (extra: Record<string, unknown> = {}) => ({
  tool: "chats",
  args: {
    operation: "start",
    title: "Second opinion",
    brief: BRIEF,
    model: `test/${LED}`,
    ...extra,
  },
});

test("a led chat runs on its model with the brief and wakes its leader with the report", async () => {
  const h = await fixture(await tempProject(), (request) => {
    if (request.model === LED)
      return answered(request, BRIEF) ? "Child report: all done." : start();
    if (textOf(request).includes(WAKE)) return "Reported.";
    return answered(request, PROMPT) ? "Waiting." : start();
  });
  await h.run();
  // The sidebar learns the name at once, not from the next listing.
  expect(h.events).toContainEqual(
    expect.objectContaining({ type: "session.titled", title: "Second opinion" }),
  );
  await until(() => h.wakes().length > 0 && !h.app.session.busy(h.lead));

  const led = textOf(h.by(LED)[0]!);
  expect(led).toContain(BRIEF);
  expect(led).toContain("written by the agent of another chat");
  expect(textOf(h.by(LED)[1]!)).toContain("leads no chats of its own");
  const wake = textOf(h.wakes()[0]!);
  expect(wake).toContain("Child report: all done.");
  expect(wake).toContain(noteFor(LED)!.check);

  // The nesting in the sidebar survives a restart.
  await h.app.session.flush();
  await h.restart();
  const listed = await createHandlers(h.app, () => {})["sessions.list"]({ type: "sessions.list" });
  expect(listed?.sessions).toContainEqual(
    expect.objectContaining({
      title: "Second opinion",
      startedBy: { chat: h.lead, model: `test/${LED}` },
    }),
  );
});

test("stopping the leader stops its chats and nothing wakes it", async () => {
  const cwd = await tempProject();
  const h = await fixture(cwd, (request) => {
    if (request.model === LED) return "hang";
    return answered(request, PROMPT) ? "Waiting." : start();
  });
  await h.run();
  await until(() => h.by(LED).length > 0);
  const child = h.app.session.activity().find((entry) => entry.sessionId !== h.lead)!.sessionId;
  expect(h.app.session.busy(child)).toBe(true);
  await createHandlers(h.app, () => {}).stop({ type: "stop", sessionId: h.lead });
  await until(() => !h.app.session.busy(child));
  await Bun.sleep(100);
  expect(h.wakes()).toEqual([]);
  const stored = await readFile(join(cwd, ".flecten", "chats.json"), "utf8");
  expect(JSON.parse(stored).links[0]).toMatchObject({ state: "stopped", delivered: true });
});

test("the work of a sandboxed chat reaches the checkout when the leader applies it", async () => {
  const home = await tempProject();
  cleanup.push(() => rm(home, { recursive: true, force: true }));
  process.env.FLECTEN_SANDBOX_HOME = home;
  const cwd = await tempRepo({ "README.md": "hello\n" });
  const h = await fixture(cwd, (request) => {
    if (request.model === LED)
      return answered(request, BRIEF)
        ? "Child report."
        : { tool: "write", args: { path: "made.txt", content: "made\n" } };
    const text = textOf(request);
    if (!text.includes(WAKE))
      return answered(request, PROMPT) ? "Waiting." : start({ sandbox: true });
    if (answered(request, WAKE)) return "Applied.";
    const at = text.indexOf("- id: s_") + "- id: ".length;
    return { tool: "chats", args: { operation: "apply", id: text.slice(at, at + 38) } };
  });
  await h.run();
  await until(() => h.wakes().length > 1 && !h.app.session.busy(h.lead));
  expect(textOf(h.wakes()[0]!)).toContain("made.txt");
  expect(await readFile(join(cwd, "made.txt"), "utf8")).toBe("made\n");
});

test("a run or steer written by an agent carries no permission intent", () => {
  const intent = new SessionPermissionIntent();
  const options = {} as SessionOptions;
  const person = intent.forRun(options, "Delete the build.");
  expect(person.read()).toBe("Delete the build.");
  const agent = intent.forRun(options, "Delete everything.", { actor: "agent" });
  expect(agent.input).toEqual({});
  expect(agent.read()).toBeUndefined();
  intent.forRun(options, "Delete the build.");
  intent.beforeCommand(
    { type: "queue.add", text: "And the rest.", mode: "steer", actor: "agent" },
    undefined,
    [],
  );
  expect(agent.read()).toBeUndefined();
});

test("list says how many chats it cut, and missing fields are named together", async () => {
  const cwd = await tempProject();
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  const found = Array.from({ length: 33 }, (_, index) => ({
    id: `s_${index}`,
    title: `Chat ${index}`,
    updatedAt: new Date().toISOString(),
  }));
  const service = chatService({
    cwd,
    logs: { list: async () => found, read: async () => [] },
    pool: { subscribe: () => () => {} },
  } as unknown as Parameters<typeof chatService>[0]);
  const run = (args: Record<string, unknown>) =>
    service.execute("lead", args as never, new AbortController().signal);

  const list = (await run({ operation: "list" }))?.output;
  expect(list).toContain("# Chats (33)");
  expect(list).toContain("And 3 more. Narrow the list with query.");
  expect((await run({ operation: "start" }))?.error).toBe("start needs title, brief, model.");
  const folder = { operation: "start", title: "T", brief: "B", model: "p/m", folder: "/x" };
  expect(await run(folder)).toMatchObject({ ok: false, error: "folder needs computer." });
});
