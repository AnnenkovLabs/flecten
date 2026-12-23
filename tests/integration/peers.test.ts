import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { AgentHost } from "../../src/app/agent/host";
import { attachPeers, peerService } from "../../src/app/agent/peers/service";
import { whoChangedFileTools } from "../../src/app/agent/who-changed-file";
import { ChatLinks } from "../../src/app/chats/links";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import { shellCheckpointsFor } from "../../src/app/shell-checkpoints";
import type { SessionSummary } from "../../src/core/services/storage";
import type { Event, RoutedCommand, ToolResult } from "../../src/core/types";
import { SandboxManager } from "../../src/sandbox/manager";
import { setHold } from "../../src/security/holds";
import { CheckpointStore } from "../../src/store/checkpoints";
import { isUserMessage } from "../../src/store/events/branches";
import type { ToolContext } from "../../src/tools/types";
import { TaskView } from "../../ui/src/lib/run/view.svelte";
import { tempProject, tempRepo } from "../helpers/review";

const cleanup: Array<() => Promise<unknown>> = [];
const savedHome = process.env.FLECTEN_SANDBOX_HOME;
afterEach(async () => {
  for (const close of cleanup.splice(0).reverse()) await close();
  if (savedHome === undefined) delete process.env.FLECTEN_SANDBOX_HOME;
  else process.env.FLECTEN_SANDBOX_HOME = savedHome;
});

const MINUTE = 60_000;
const ago = (minutes: number) => new Date(Date.now() - minutes * MINUTE).toISOString();

const chat = (id: string, extra: Partial<SessionSummary> = {}): SessionSummary => ({
  id,
  title: `Chat ${id}`,
  project: "p",
  createdAt: ago(30),
  updatedAt: ago(1),
  messageCount: 1,
  lastPrompt: "",
  ...extra,
});

const asked = (id: string, prompt: string, at = Date.now() - 20 * MINUTE) =>
  ({
    type: "session.started",
    sessionId: id,
    provider: "test",
    model: "m",
    prompt,
    timestamp: at,
  }) as Event & { timestamp: number };

async function project(files: Record<string, string> = {}, repo = false) {
  const cwd = await (repo ? tempRepo(files) : tempProject(files));
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  return cwd;
}

/** The service on a fake pool: what it would send is collected. */
function harness(cwd: string, chats: SessionSummary[]) {
  const sent: RoutedCommand[] = [];
  const busy = new Set<string>();
  const logs = new Map<string, (Event & { timestamp?: number })[]>();
  const listeners = new Set<(event: Event) => void>();
  const host = new AgentHost();
  host.peers = peerService({
    cwd,
    sessions: async () => chats,
    events: async (id) => logs.get(id) ?? [],
    pool: {
      busy: (id) => busy.has(id),
      activity: () => [],
      subscribe: (listener) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
      async send(command) {
        sent.push(command);
        if (command.type === "run")
          for (const listener of listeners) listener(asked(command.sessionId as string, "x"));
        return undefined;
      },
    },
  });
  const tool = whoChangedFileTools(host)[0]!;
  const who = (self: string, args: Record<string, unknown>, at = cwd) =>
    tool.execute(args, {
      cwd: at,
      sessionId: self,
      signal: new AbortController().signal,
    } as ToolContext) as Promise<ToolResult>;
  return { peers: host.peers, sent, busy, logs, who };
}

/** What an edit tool leaves behind: the file written and its checkpoint. */
async function edit(cwd: string, sessionId: string, path: string, before: string, after: string) {
  await writeFile(join(cwd, path), after);
  await new CheckpointStore({ cwd }).capture({
    paths: [path],
    label: `edit ${path}`,
    tool: "edit",
    sessionId,
    preImages: { [path]: { content: before } },
    afterImages: { [path]: { content: after } },
  });
  await Bun.sleep(5);
}

test("a working chat reads a colleague at its next step, an idle one wakes", async () => {
  const h = harness(await project(), [chat("a"), chat("b"), chat("c")]);
  h.busy.add("b");
  const busy = await h.peers.send("a", "b", "I changed src/x.ts, keep it.");
  expect(busy.ok).toBe(true);
  expect(busy.data).toEqual({ kind: "chat", sessionId: "b", title: "Chat b" });
  await h.peers.send("a", "c", "Same for you.");
  expect(h.sent.map((command) => command.type)).toEqual(["queue.add", "run"]);
  expect(h.sent[0]).toMatchObject({
    sessionId: "b",
    mode: "steer",
    actor: "agent",
    orchestrator: "a",
    contexts: [{ source: "a", label: "Chat a" }],
  });
  expect(h.sent[1]).toMatchObject({ sessionId: "c", actor: "agent", orchestrator: "a" });
});

test("old, stopped, foreign, own and led chats are refused", async () => {
  const cwd = await project();
  await new ChatLinks(cwd).put({
    chat: "led",
    leader: "a",
    title: "Led",
    started: true,
    state: "working",
    delivered: false,
    questionIds: [],
  });
  const h = harness(cwd, [
    chat("a"),
    chat("old", { updatedAt: ago(61) }),
    chat("fresh", { updatedAt: ago(59) }),
    chat("stopped", { stopReason: "stopped" }),
    chat("led"),
  ]);
  const refusal = async (id: string) => {
    const result = await h.peers.send("a", id, "Hello.");
    expect(result.ok).toBe(false);
    return result.error;
  };
  expect(await refusal("a")).toContain("itself");
  expect(await refusal("elsewhere")).toContain("no chat");
  expect(await refusal("old")).toContain("hour");
  expect(await refusal("stopped")).toContain("stopped");
  expect(await refusal("led")).toContain("`chats` tool");
  expect(h.sent).toHaveLength(0);
  const list = (await h.peers.list("a", new AbortController().signal)).output;
  expect(list).toContain("chatId: fresh");
  expect(list).not.toContain("chatId: old");
  expect(list).not.toContain("chatId: led");
});

test("while a plan is made, no other chat is asked to work", async () => {
  const h = harness(await project(), [chat("a"), chat("b")]);
  setHold("a", "plan", true);
  const held = await h.peers.send("a", "b", "Change src/x.ts for me.");
  setHold("a", "plan", false);
  expect(held).toMatchObject({ ok: false, output: "" });
  expect(held.error).toContain("A plan is being made");
  expect(h.sent).toHaveLength(0);
});

test("two chats stop after six messages until the user writes again", async () => {
  const h = harness(await project(), [chat("a"), chat("b")]);
  h.busy.add("a");
  h.busy.add("b");
  for (let index = 0; index < 6; index++)
    expect((await h.peers.send(index % 2 ? "b" : "a", index % 2 ? "a" : "b", "Hi.")).ok).toBe(true);
  expect((await h.peers.send("a", "b", "Hi.")).error).toContain("6 messages");
  await Bun.sleep(5);
  h.logs.set("b", [asked("b", "Go on.", Date.now())]);
  await Bun.sleep(5);
  expect((await h.peers.send("a", "b", "Hi.")).ok).toBe(true);
});

test("the note on colleagues travels once and again only when the picture changes", async () => {
  const cwd = await project({ "x.ts": "one\n" });
  const h = harness(cwd, [chat("a"), chat("b")]);
  expect(await h.peers.alongside("a", [])).toEqual([]);
  h.busy.add("b");
  h.logs.set("b", [asked("b", "Rework the parser\nand more")]);
  const [note] = await h.peers.alongside("a", []);
  expect(note?.text).toContain("Rework the parser");
  expect(note?.label).toBe("Chat b");
  h.logs.set("a", [{ ...asked("a", "Hi"), contexts: [note!] } as Event]);
  expect(await h.peers.alongside("a", [])).toEqual([]);
  await edit(cwd, "b", "x.ts", "one\n", "two\n");
  expect((await h.peers.alongside("a", []))[0]?.text).toContain("x.ts");
});

test("who_changed_file names the chat of each line and says what no chat did", async () => {
  const cwd = await project({ "x.ts": "one\ntwo\nthree\n" }, true);
  await edit(cwd, "a", "x.ts", "one\ntwo\nthree\n", "ONE\ntwo\nthree\n");
  // The Worker of a Talker chat writes under its own id.
  await edit(cwd, "b_worker", "x.ts", "ONE\ntwo\nthree\n", "ONE\ntwo\nTHREE\n");
  const h = harness(cwd, [chat("a"), chat("b")]);
  h.logs.set("a", [asked("a", "Shout the first line")]);
  h.logs.set("b", [asked("b", "Shout the last line")]);

  const lines = (await h.who("a", { path: "x.ts", line: 1, endLine: 3 })).output;
  expect(lines).toContain("Lines 3:\n- chat: `Chat b` (chatId: b)");
  expect(lines).toContain("Lines 1:\n- chat: `Chat a` (chatId: a), this chat");
  expect(lines).toContain("request: `Shout the last line`");
  expect(lines).toContain("Lines 2: no recorded change wrote them");
  expect(lines).toContain("Commits:");
  expect(lines).toContain("write to `Chat b` (chatId: b) with message_another_chat");

  const whole = (await h.who("a", { path: "x.ts", showChanges: true })).output;
  expect(whole.indexOf("chatId: b")).toBeLessThan(whole.indexOf("chatId: a"));
  expect(whole).toContain("lines: +1 -1");
  expect(whole).toContain("+THREE");

  expect((await h.who("a", { path: "." })).output).toContain("files: `x.ts`");

  await writeFile(join(cwd, "x.ts"), "ONE\nby hand\nTHREE\n");
  const outside = (await h.who("a", { path: "x.ts", line: 3 })).output;
  expect(outside).toContain("cannot be told");
  expect((await h.who("a", { path: "x.ts" })).output).toContain("changed outside Flecten");

  const refused = await h.who("a", { path: "../elsewhere.ts" });
  expect(refused.ok).toBe(false);
});

test("a command that ran while another chat wrote is uncertain, a worktree is marked", async () => {
  const cwd = await project({ "y.ts": "a\n" }, true);
  const sandboxes = await mkdtemp(join(tmpdir(), "flecten-peers-sandboxes-"));
  cleanup.push(() => rm(sandboxes, { recursive: true, force: true }));
  process.env.FLECTEN_SANDBOX_HOME = sandboxes;

  const store = new CheckpointStore({ cwd });
  const shell = shellCheckpointsFor(
    cwd,
    { checkpoints: { shell: true, maxFiles: 100, maxMegabytes: 8 } } as never,
    store,
  )!;
  await shell.ready();
  const command = await shell.begin({
    sessionId: "a",
    tool: "bash",
    label: "bash",
    command: "bun test",
  });
  await edit(cwd, "b", "y.ts", "a\n", "b\n");
  await command.finish();

  const manager = new SandboxManager({ project: cwd });
  const tree = await manager.create({ owner: { kind: "chat", label: "W", sessionId: "w" } });
  cleanup.push(() => manager.remove(tree.id, { force: true }));
  await edit(tree.path, "w", "y.ts", "a\n", "c\n");

  const h = harness(cwd, [chat("a"), chat("b"), chat("w")]);
  const output = (await h.who("b", { path: "y.ts" })).output;
  expect(output).toContain("attribution uncertain: `Chat b`");
  expect(output).toContain(`branch ${tree.branch}, not in this checkout yet`);
  // The line belongs to the tool that wrote it, not to the command that saw it.
  const line = (await h.who("a", { path: "y.ts", line: 1 })).output;
  expect(line).toContain("chatId: b");
  expect(line).not.toContain("by bash");
});

test("a colleague's message wakes a real chat with no authority of the user", async () => {
  const cwd = await project();
  const bodies: string[] = [];
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const body = await request.text();
      bodies.push(body);
      if (body.includes("Hang.") && !body.includes("While you work.")) await held;
      const chunk = { choices: [{ delta: { content: "Noted." }, finish_reason: "stop" }] };
      return new Response(`data: ${JSON.stringify(chunk)}\n\ndata: [DONE]\n\n`, {
        headers: { "content-type": "text/event-stream" },
      });
    },
  });
  cleanup.push(async () => server.stop(true));
  await writeFile(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      useDefaults: false,
      conversation: { enabled: false },
      provider: "test",
      model: "m",
      catalog: { autoRefresh: false },
      skills: { sources: [] },
      checkpoints: { shell: false },
      providers: {
        test: {
          protocol: "openai-chat",
          baseUrl: `http://127.0.0.1:${server.port}/v1`,
          models: { m: { context: 128000, output: 1024, reasoning: false } },
        },
      },
    }),
  );
  const app = await createAppService(cwd);
  cleanup.push(() => app.dispose());
  attachPeers(cwd, app);
  const peers = app.agentHost.peers!;
  const finished = new Set<string>();
  const view = new TaskView({ checkpointSaved() {} });
  let second = "";
  /** What the thread shows of colleagues, as the person sees it. */
  const colleagues = (thread: TaskView) =>
    thread.thread.items.flatMap((item) =>
      item.kind === "message" && item.actor === "agent"
        ? [{ text: item.text, orchestrator: item.orchestrator }]
        : [],
    );
  app.session.subscribe((event) => {
    if (event.sessionId === second) view.apply(event as never);
    if (event.type === "session.finished") finished.add(event.sessionId);
  });
  const settled = async (id: string) => {
    const deadline = Date.now() + 15_000;
    while (!finished.has(id) || app.session.busy(id)) {
      if (Date.now() > deadline) throw new Error("timed out");
      await Bun.sleep(10);
    }
    finished.delete(id);
  };
  const first = `s_${crypto.randomUUID()}`;
  second = `s_${crypto.randomUUID()}`;
  for (const id of [first, second]) {
    await app.session.send({ type: "run", sessionId: id, prompt: "Start." });
    await settled(id);
  }
  expect((await peers.send(first, second, "I changed x.ts, keep it.")).ok).toBe(true);
  await settled(second);
  const events = await app.readSession(second);
  const received = events.findLast((event) => event.type === "session.started");
  expect(received).toMatchObject({ actor: "agent", orchestrator: first });
  expect(isUserMessage(received!)).toBe(false);
  expect(bodies.at(-1)).toContain("not by the user");

  // Busy: it arrives as a steer at the next step.
  void app.session.send({ type: "run", sessionId: second, prompt: "Hang." });
  while (!bodies.at(-1)?.includes("Hang.")) await Bun.sleep(10);
  expect((await peers.send(first, second, "While you work.")).ok).toBe(true);
  release();
  await settled(second);
  const shown = [
    { text: "I changed x.ts, keep it.", orchestrator: first },
    { text: "While you work.", orchestrator: first },
  ];
  expect(colleagues(view)).toEqual(shown);
  const reloaded = new TaskView({ checkpointSaved() {} });
  reloaded.restore((await app.readSession(second)) as never);
  expect(colleagues(reloaded)).toEqual(shown);

  // The user's own message is what carries the note on a working colleague.
  const busy = app.session.busy.bind(app.session);
  app.session.busy = (id) => id === first || busy(id);
  createHandlers(app, () => undefined).run({ type: "run", sessionId: second, prompt: "Next." });
  await Bun.sleep(100);
  await settled(second);
  const next = (await app.readSession(second)).findLast(
    (event) => event.type === "session.started",
  );
  expect(next).toMatchObject({ prompt: "Next.", contexts: [{ source: "flecten:alongside" }] });
});
