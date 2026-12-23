import { afterEach, expect, spyOn, test } from "bun:test";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { formatCursor } from "../../shared/daemon-protocol.cjs";
import { FlamewakeTellSchema } from "../../shared/flamewake";
import { selectProject } from "../../shared/project-index.cjs";
import { createAppService } from "../../src/app/service";
import { CONFIG_FILE } from "../../src/config/load";
import { loadSecrets, setSecretBackend } from "../../src/config/secrets";
import { desktopTool } from "../../src/lines/desktop";
import type { ModelEvent } from "../../src/providers/types";
import type { ToolContext } from "../../src/tools/types";
import { isObject } from "../../src/util/json";
import {
  cleanupDaemons,
  type Frame,
  openSocket,
  tempDirectory,
  testDaemon,
  waitFor,
  waitForState,
} from "../helpers/daemon";
import { scriptedProvider } from "../helpers/fake-provider";

afterEach(async () => {
  await cleanupDaemons();
  setSecretBackend(undefined);
});

function tell(frame: Frame) {
  return FlamewakeTellSchema.safeParse(frame.message.tell).data;
}

/** Windows starts only programs, so the script engine gets a command file there. */
async function fakeEngine(profile: string) {
  const script = join(import.meta.dir, "../helpers/fake-flamewake.ts");
  if (process.platform !== "win32") return script;
  const command = join(profile, "fake-flamewake.cmd");
  await Bun.write(command, `@"${process.execPath}" "${script}"\r\n`);
  return command;
}

async function fixture(profile: string, cwd = profile) {
  setSecretBackend("file");
  const logs: string[] = [];
  const { daemon, client } = await testDaemon({
    profile,
    retain: "clients",
    graceMs: 50,
    restartDelaysMs: [20],
    log: (line) => logs.push(line),
    env: {
      PATH: process.env.PATH,
      HOME: profile,
      FLAMEWAKE_HOME: join(profile, "engine"),
      FLECTEN_FLAMEWAKE: await fakeEngine(profile),
    },
  });
  const { id } = await client.open(cwd);
  await waitForState(client, id, cwd === profile ? "stopped" : "running");
  const socket = await openSocket(daemon.record, id);
  const send = (type: string, fields: Record<string, unknown> = {}) =>
    client.send(id, { type, ...fields });
  const ask = (ask: unknown) => send("flamewake.ask", { ask });
  const enable = async () => {
    expect(await send("flamewake.enable", { on: true })).toMatchObject({ ok: true });
    await socket.next((frame) => tell(frame)?.type === "state");
  };
  return { daemon, client, socket, send, ask, enable, id, logs };
}

test("enable, ask and history work on a stopped workspace without starting its runtime", async () => {
  const { client, socket, send, enable } = await fixture(await tempDirectory("flamewake-"));
  expect(await send("flamewake.state")).toMatchObject({
    status: "off",
    history: [{ type: "models", items: [] }],
  });
  await enable();
  socket.send({ type: "flamewake.ask", requestId: "say", ask: { type: "say", text: "Hello" } });
  const reply = await socket.next((frame) => frame.message.requestId === "say");
  expect(reply.message.ok).toBe(true);
  await socket.next((frame) => tell(frame)?.type === "answer");
  expect(await send("flamewake.state")).toMatchObject({
    status: "on",
    error: null,
    history: [
      { type: "models", items: [] },
      { type: "hello" },
      { type: "state", state: "listening" },
      { type: "said", text: "Hello" },
      { type: "answer", text: "Received." },
    ],
  });
  expect((await client.workspaces())[0]?.state).toBe("stopped");
});

test("Flamewake lists vision models and streams profile model text and tool calls", async () => {
  const profile = await tempDirectory("flamewake-");
  let body: unknown;
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: 0,
    routes: {
      "/v1/chat/completions": {
        async POST(request) {
          body = await request.json();
          const chunks = [
            { choices: [{ delta: { content: "Hi" } }] },
            {
              choices: [
                {
                  delta: {
                    tool_calls: [
                      {
                        index: 2,
                        id: "call_1",
                        type: "function",
                        function: { name: "hand", arguments: "{" },
                      },
                    ],
                  },
                },
              ],
            },
            {
              choices: [
                {
                  delta: { tool_calls: [{ index: 2, function: { arguments: "}" } }] },
                  finish_reason: "tool_calls",
                },
              ],
            },
            { choices: [], usage: { prompt_tokens: 12, completion_tokens: 4 } },
          ];
          return new Response(
            chunks.map((chunk) => `data: ${JSON.stringify(chunk)}\n\n`).join("") +
              "data: [DONE]\n\n",
            { headers: { "content-type": "text/event-stream" } },
          );
        },
      },
    },
  });
  try {
    await Bun.write(
      join(profile, CONFIG_FILE),
      JSON.stringify({
        useDefaults: false,
        provider: "test",
        model: "seer",
        providers: {
          test: {
            protocol: "openai-chat",
            baseUrl: `http://127.0.0.1:${server.port}/v1`,
            apiKey: "test-key",
            models: { seer: { vision: true, tools: true }, blind: { vision: false } },
          },
        },
      }),
    );
    const { ask, enable, send, socket } = await fixture(profile);
    expect(await send("flamewake.state")).toMatchObject({
      history: [{ type: "models", items: [{ provider: "test", model: "seer" }] }],
    });
    await enable();
    await ask({ type: "say", text: "think" });
    const answer = tell(await socket.next((frame) => tell(frame)?.type === "answer"));
    if (answer?.type !== "answer") throw new Error("Missing Flamewake answer.");
    expect(JSON.parse(answer.text)).toEqual({
      text: "Hi",
      calls: [{ name: "hand", args: "{}" }],
      error: null,
      prompt_tokens: 12,
    });
    expect(body).toMatchObject({
      messages: [
        { role: "system", content: "Rules" },
        {
          role: "user",
          content: [
            { type: "text", text: "past" },
            { type: "image_url", image_url: { url: "data:image/jpeg;base64,AAAA" } },
          ],
        },
        { role: "user", content: "now" },
      ],
    });
  } finally {
    await server.stop(true);
  }
});

test("level goes live without a cursor or replay entry", async () => {
  const { socket, daemon, id, ask, enable } = await fixture(await tempDirectory("flamewake-"));
  await enable();
  await ask({ type: "say", text: "Listen" });
  const said = await socket.next((frame) => tell(frame)?.type === "said");
  const level = await socket.next((frame) => tell(frame)?.type === "level");
  const answer = await socket.next((frame) => tell(frame)?.type === "answer");
  expect(level.cursor).toBeUndefined();
  expect(answer.cursor).toBe(Number(said.cursor) + 1);
  const replay = await openSocket(daemon.record, id, {
    after: formatCursor(daemon.record.epoch, Number(said.cursor)),
  });
  await replay.next((frame) => tell(frame)?.type === "answer");
  expect(replay.frames.map((frame) => tell(frame)?.type)).toEqual(["answer"]);
});

test("the Fireworks key stays in the profile secrets and out of events and logs", async () => {
  const profile = await tempDirectory("flamewake-");
  const { socket, logs, send, enable } = await fixture(profile);
  await enable();
  const value = crypto.randomUUID();
  socket.send({
    type: "flamewake.ask",
    requestId: "key",
    ask: { type: "set", name: "key", value },
  });
  await socket.next((frame) => frame.message.requestId === "key");
  await socket.next((frame) => {
    const event = tell(frame);
    return event?.type === "state" && event.state === "needs";
  });
  await waitFor(() => logs.some((line) => line.includes("[flamewake]")));
  expect((await loadSecrets(profile, ["FIREWORKS_API_KEY"])).FIREWORKS_API_KEY).toBe(value);
  expect(JSON.stringify([socket.frames, await send("flamewake.state"), logs])).not.toContain(value);
});

test("pass starts a normal project session and reports acceptance then its last message", async () => {
  const profile = await tempDirectory("flamewake-");
  const cwd = join(profile, "project");
  await mkdir(cwd);
  selectProject(profile, cwd);
  const { daemon, client, socket, ask, enable } = await fixture(profile);
  const project = daemon.registry.open({ cwd });
  const requests = spyOn(project, "request");
  await enable();
  await ask({ type: "study" });
  await socket.next((frame) => tell(frame)?.type === "answer");
  const command = requests.mock.calls[0]?.[0];
  expect(command).toMatchObject({ type: "run", prompt: "Read the changes." });
  expect(command?.origin).toBeUndefined();
  const sessionId = command?.sessionId;
  await client.send(project.id, {
    type: "status",
    fake: "events",
    events: [
      { type: "message.finished", sessionId, text: "All clear." },
      { type: "session.finished", sessionId, result: { stopReason: "end", summary: "Done" } },
    ],
  });
  await socket.next((frame) => {
    const event = tell(frame);
    return event?.type === "answer" && event.text === "project: All clear.";
  });
  expect(socket.frames.map(tell).filter((event) => event?.type === "answer")).toMatchObject([
    { text: "Accepted." },
    { text: "project: All clear." },
  ]);
});

test("desktop wakes the requesting line and asks before a background turn reaches the screen", async () => {
  const profile = await tempDirectory("flamewake-");
  const home = join(profile, "lines");
  await mkdir(home);
  const before = {
    FLECTEN_PROFILE: process.env.FLECTEN_PROFILE,
    FLECTEN_CONFIG: process.env.FLECTEN_CONFIG,
    FLECTEN_LINES: process.env.FLECTEN_LINES,
  };
  process.env.FLECTEN_PROFILE = profile;
  process.env.FLECTEN_LINES = "1";
  delete process.env.FLECTEN_CONFIG;
  const tool = (name: string, args: unknown): ModelEvent[] => [
    { type: "tool_call", name, id: crypto.randomUUID(), args },
    { type: "done", reason: "tool_use" },
  ];
  const done = () => tool("say", { text: "Received", done: true });
  const provider = scriptedProvider([
    tool("desktop", { operation: "do", text: "Open calendar" }),
    done(),
    tool("desktop", { operation: "do", text: "Open mail" }),
    done(),
  ]);
  const app = await createAppService(home, null, undefined, provider);
  try {
    const { enable, socket } = await fixture(profile, home);
    const runtime = app.lines;
    if (!runtime) throw new Error("Missing Lines home");
    const line = runtime.first;
    // Switched off, the tool stays in the list and `do` says where to switch it on.
    const off = await desktopTool(line);
    const context = { signal: new AbortController().signal } as ToolContext;
    await expect(off?.execute({ operation: "do", text: "Open mail" }, context)).rejects.toThrow(
      "Flamewake is off",
    );
    await enable();
    let taskId: unknown;
    app.session.subscribe((event) => {
      if (
        event.type === "tool.finished" &&
        event.call.name === "desktop" &&
        isObject(event.result.data)
      )
        taskId = event.result.data.id;
    });
    await line.voice.person(
      { type: "run", prompt: "Open calendar" },
      { device: "desktop", input: "text" },
    );
    const wake = await socket.next(
      ({ message }) =>
        message.type === "lines.echo" && isObject(message.event) && message.event.kind === "task",
    );
    const event = wake.message.event;
    if (!isObject(event)) throw new Error("Missing task event");
    expect(event).toMatchObject({
      lineId: line.book.line.id,
      body: "Desktop result for Open calendar",
      state: "finished",
      trust: "relay",
      dedupeKey: taskId,
    });
    await runtime.update(line.book.line.id, { initiative: true });
    const background = runtime.relay(event);
    await waitFor(() => runtime.state().inbox.some((item) => item.title === "desktop"));
    const approval = runtime.state().inbox.find((item) => item.title === "desktop");
    expect(approval?.detail).toContain("Work on your screen: Open mail");
    expect(
      line.book.journal.filter((e) => e.source === "Flamewake" && e.kind === "action"),
    ).toHaveLength(1);
    await runtime.inbox.respond(String(approval?.id), { approval: "deny" });
    await background;
    expect(line.book.journal.find((entry) => entry.dedupeKey === event.dedupeKey)?.excerpt).toBe(
      "Desktop result for Open calendar",
    );
  } finally {
    await app.dispose();
    for (const [key, value] of Object.entries(before)) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
  }
}, 30000);

test("an unexpected engine exit starts a fresh engine", async () => {
  const { socket, enable, ask, send } = await fixture(await tempDirectory("flamewake-"));
  await enable();
  await ask({ type: "stop" });
  await waitFor(() => socket.frames.filter((frame) => tell(frame)?.type === "hello").length === 2);
  expect(await send("flamewake.state")).toMatchObject({ status: "on" });
});
