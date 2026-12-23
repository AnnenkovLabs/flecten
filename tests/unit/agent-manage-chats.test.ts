import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, readdir, rm, symlink, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chatTools } from "../../src/app/agent/chat";
import { AgentHost } from "../../src/app/agent/host";
import { storageTools } from "../../src/app/agent/storage";
import { measure } from "../../src/app/agent/storage/measure";
import { createHandlers } from "../../src/app/server-handlers";
import { type AppService, createAppService } from "../../src/app/service";
import { SessionStorage } from "../../src/app/session-storage";
import { Services } from "../../src/core/services/registry";
import { strictSchema } from "../../src/providers/schema";
import { SandboxManager } from "../../src/sandbox/manager";
import type { ToolContext } from "../../src/tools/types";

let cwd = "";
let home = "";
let app: AppService;
const host = new AgentHost();
const previousHome = process.env.FLECTEN_SANDBOX_HOME;

async function chat(id: string, turns: [string, string][]) {
  const storage = new SessionStorage(
    cwd,
    () => [],
    () => new Services(() => []),
    async () => {},
  );
  for (const [prompt, reply] of turns) {
    await storage.persist({
      type: "session.started",
      sessionId: id,
      provider: "test",
      model: "test",
      prompt,
    });
    await storage.persist({
      type: "usage",
      sessionId: id,
      usage: { input: 100, output: 10, cached: 40 },
    });
    await storage.persist({
      type: "message.finished",
      sessionId: id,
      text: reply,
      reasoning: "",
      toolCalls: [],
    });
  }
  await storage.close(id);
}

async function git(...args: string[]) {
  const done = await Bun.spawn(["git", ...args], { cwd, stdout: "ignore", stderr: "ignore" })
    .exited;
  expect(done).toBe(0);
}

beforeAll(async () => {
  cwd = await mkdtemp(join(tmpdir(), "agent-manage-"));
  home = await mkdtemp(join(tmpdir(), "agent-manage-home-"));
  process.env.FLECTEN_SANDBOX_HOME = home;
  await git("init", "-q");
  await git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "start", "--allow-empty");
  app = await createAppService(cwd);
  const handlers = createHandlers(app, () => undefined);
  host.attach({
    command: async (type, args) => handlers[type]({ ...args, type }),
    broadcast: () => {},
  });
  await chat("s_mine", [["hello", "hi"]]);
  await chat("s_other", [
    ["how do we cache thumbnails", "Use an LRU. The key is sk-abcdefghijklmnop123456."],
    ["second question", "second answer"],
  ]);
});

afterAll(async () => {
  await app.dispose();
  if (previousHome === undefined) delete process.env.FLECTEN_SANDBOX_HOME;
  else process.env.FLECTEN_SANDBOX_HOME = previousHome;
  await rm(cwd, { recursive: true, force: true });
  await rm(home, { recursive: true, force: true });
});

const tools = () => new Map([...chatTools(host), ...storageTools(host)].map((t) => [t.name, t]));
const context = () =>
  ({ cwd, sessionId: "s_mine", signal: new AbortController().signal }) as ToolContext;

/** As the loop does it: the approval reads `risk` before the tool runs. */
async function run(name: string, args: unknown, approve = true) {
  const tool = tools().get(name);
  if (!tool) throw new Error(`no tool ${name}`);
  const parsed = tool.schema.parse(args);
  const risk = approve ? tool.risk?.(parsed) : undefined;
  return { ...(await tool.execute(parsed, context())), risk };
}

const ids = async () => (await app.listSessions()).map((entry) => entry.id).sort();

describe("agent chat and storage tools", () => {
  test("have schemas every provider accepts", () => {
    for (const tool of tools().values()) expect(strictSchema(tool.parameters).strict).toBe(true);
  });

  test("search reads replies, numbers the message and hides secrets", async () => {
    const { output } = await run("chat_search", { query: "lru" });
    expect(output).toContain("chatId: s_other");
    expect(output).toContain("reply to message 1");
    expect(output).not.toContain("sk-abcdefghijklmnop123456");
  });

  test("usage adds up the requests of a chat", async () => {
    const { output } = await run("chat_tokens_and_cost", { chatId: "s_other" });
    expect(output).toContain("200 input tokens (80 from cache), 20 output tokens");
  });

  test("a fork at a message ends after its reply", async () => {
    const { output } = await run("chat_fork", { chatId: "s_other", atMessage: 1 });
    const id = output.split("chatId: ")[1]?.split("\n")[0] ?? "";
    const events = JSON.stringify(await app.readSession(id));
    expect(events).toContain("thumbnails");
    expect(events).not.toContain("second question");
  });

  test("delete only happens after an approval that named the chats", async () => {
    const before = await ids();
    expect((await run("chat_delete", { chatIds: ["s_mine"] })).ok).toBe(false);
    await run("chat_delete", { chatIds: ["s_other"] });
    await run("chat_delete", { chatIds: ["s_other"] }, false);
    expect(await ids()).toEqual(before);
    const done = await run("chat_delete", { chatIds: ["s_other"] });
    expect(done.risk?.detail).toContain("thumbnails");
    expect(await ids()).toEqual(before.filter((id) => id !== "s_other"));
  });

  test("usage does not follow links and cleanup empties only old trash", async () => {
    const outside = await mkdtemp(join(tmpdir(), "agent-manage-outside-"));
    await writeFile(join(outside, "big"), Buffer.alloc(3 * 1024 * 1024));
    const linked = join(cwd, ".flecten/linked");
    await mkdir(linked, { recursive: true });
    await symlink(outside, join(linked, "outside"));
    const size = await measure(linked, context().signal, Date.now() + 5_000);
    expect(size).toEqual({ bytes: 0, files: 0, partial: false });
    expect((await run("storage_usage", {})).output).toContain("Free disk space:");

    const trash = join(cwd, ".flecten/trash");
    await mkdir(join(trash, "s_ancient"), { recursive: true });
    const old = new Date(Date.now() - 20 * 86_400_000);
    await utimes(join(trash, "s_ancient"), old, old);
    const args = { what: "trash", olderThanDays: 10 };
    expect((await run("storage_cleanup", args)).output).toContain("Nothing is removed yet");
    const done = await run("storage_cleanup", args);
    expect(done.risk?.detail).toContain("s_ancient");
    expect(await readdir(trash)).toEqual(["s_other"]);
    await rm(outside, { recursive: true, force: true });
  });

  test("a sandbox with work that exists nowhere else stays", async () => {
    const manager = new SandboxManager({ project: cwd });
    const box = await manager.create({ owner: { kind: "chat", label: "work" } });
    await writeFile(join(box.path, "only-here.txt"), "work");
    await manager.finish(box.id, "work");
    const { output } = await run("storage_cleanup", {
      what: "finished_sandboxes",
      olderThanDays: 0,
    });
    expect(output).toContain("1 more hold work that exists nowhere else");
    expect((await manager.list()).map((entry) => entry.id)).toEqual([box.id]);
  });
});
