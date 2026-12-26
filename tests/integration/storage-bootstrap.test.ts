import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import { chmod, mkdir, mkdtemp, readFile, rename, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { StorageMigrationState } from "../../shared/storage-migration";
import {
  type Message as AgentMessage,
  agentEnv,
  isType,
  killAgents,
  startCore,
} from "../helpers/agent-process";

// Keep the test alive for the fixture's message deadline on slow Windows runners.
setDefaultTimeout(30_000);

type Message = AgentMessage & {
  migration?: StorageMigrationState;
  sessions?: { id: string }[];
};
const directories: string[] = [];
const closed: string[] = [];
afterEach(async () => {
  await killAgents();
  for (const folder of closed.splice(0)) await chmod(folder, 0o755);
  await Promise.all(
    directories
      .splice(0)
      .map((path) => rm(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 })),
  );
});

async function project() {
  const home = await mkdtemp(join(tmpdir(), "flecten-bootstrap-"));
  directories.push(home);
  const cwd = join(home, "project");
  await mkdir(cwd);
  await writeFile(
    join(cwd, "flecten.config.json"),
    JSON.stringify({
      useDefaults: false,
      provider: "test",
      model: "test",
      providers: {
        test: {
          protocol: "openai-chat",
          baseUrl: "http://127.0.0.1:9/v1",
          models: { test: { context: 32768, output: 4096, tools: true } },
        },
      },
      catalog: { autoRefresh: false },
    }),
  );
  return cwd;
}

function core(cwd: string, profile?: string) {
  const started = startCore(
    cwd,
    agentEnv(dirname(cwd), {
      FLECTEN_CONFIG: profile ? "" : join(cwd, "flecten.config.json"),
      FLECTEN_PROFILE: profile ?? "",
    }),
  );
  return {
    ...started,
    messages: started.messages as Message[],
    next: (match: (message: Message) => boolean) => started.next(match) as Promise<Message>,
  };
}
const status = isType("status");

test("existing users are gated before core startup, recover both chats and accept once", async () => {
  const cwd = await project();
  for (const [store, id] of [
    [".liquid", "old"],
    [".flecten", "new"],
  ] as const) {
    const directory = join(cwd, store, "sessions", id);
    await mkdir(directory, { recursive: true });
    const event = {
      type: "session.started",
      sessionId: id,
      provider: "test",
      model: "test",
      prompt: `verbatim ${id}`,
    };
    const envelope = { seq: 1, ts: new Date().toISOString(), schemaVersion: 1, sessionId: id };
    await writeFile(join(directory, "events.jsonl"), `${JSON.stringify({ ...envelope, event })}\n`);
  }
  const first = core(cwd);
  await first.next((message) => message.migration?.phase === "required");
  expect(first.messages.some(status)).toBe(false);
  expect(await Bun.file(join(cwd, ".flecten/sidecar.lock")).exists()).toBe(false);
  first.post({ type: "run", prompt: "must not start", requestId: "blocked" });
  expect(await first.next((message) => message.requestId === "blocked")).toMatchObject({
    ok: false,
  });
  first.post({ type: "storage.accept", requestId: "premature" });
  expect(await first.next((message) => message.requestId === "premature")).toMatchObject({
    ok: false,
  });
  first.post({ type: "storage.migrate", requestId: "start" });
  expect(await first.next((message) => message.requestId === "start")).toMatchObject({ ok: true });
  await first.next((message) => message.migration?.phase === "complete");
  expect(first.messages.some(status)).toBe(false);
  first.child.kill("SIGKILL");
  await first.child.exited;

  const resumed = core(cwd);
  await resumed.next((message) => message.migration?.phase === "complete");
  resumed.post({ type: "storage.accept", requestId: "accept" });
  await resumed.next(status);
  resumed.post({ type: "sessions.list", requestId: "chats" });
  const response = await resumed.next((message) => message.requestId === "chats");
  expect(response.sessions?.map((session) => session.id).sort()).toEqual(["new", "old"]);
  expect(await resumed.exit()).toBe(0);
  const reopened = core(cwd);
  await reopened.next(status);
  expect(reopened.messages.some((message) => message.type === "storage.migration")).toBe(false);
  expect(
    JSON.parse(await readFile(join(cwd, ".flecten-migration/v1/accepted.json"), "utf8")).version,
  ).toBe(1);
});

test("fresh installs open the core without a migration prompt", async () => {
  const cwd = await project();
  const fresh = core(cwd);
  await fresh.next(status);
  expect(fresh.messages.some((message) => message.type === "storage.migration")).toBe(false);
});

test("a moved initialized project opens its core after verifying and accepting the new location", async () => {
  const cwd = await project();
  const original = core(cwd);
  await original.next(status);
  expect(await original.exit()).toBe(0);
  await writeFile(join(cwd, ".flecten", "retained.txt"), "latest saved bytes");
  const moved = `${cwd}-moved`;
  directories.push(moved);
  await rename(cwd, moved);
  const relocated = core(moved);
  await relocated.next((message) => message.migration?.phase === "required");
  expect(relocated.messages.some(status)).toBe(false);
  relocated.post({ type: "storage.migrate", requestId: "verify-location" });
  await relocated.next((message) => message.migration?.phase === "complete");
  relocated.post({ type: "storage.accept", requestId: "accept-location" });
  await relocated.next(status);
  expect(await readFile(join(moved, ".flecten", "retained.txt"), "utf8")).toBe(
    "latest saved bytes",
  );
  expect(await relocated.exit()).toBe(0);
});

async function rememberedProject(profile: string, path: string): Promise<void> {
  await writeFile(
    join(profile, "projects.json"),
    JSON.stringify({
      version: 1,
      selected: null,
      projects: [{ path, name: "Remembered project", trust: "unknown" }],
    }),
  );
}

// A mode of 0 closes a folder to everybody but root, and Windows has no such modes.
const closes = process.platform !== "win32" && process.getuid?.() !== 0;

/** A remembered folder that fails with this error when somebody looks at it. */
async function broken(kind: "EACCES" | "ENOTDIR" | "ELOOP"): Promise<string> {
  const parent = await project();
  const path = join(parent, "remembered");
  if (kind === "ELOOP") await symlink(path, path);
  if (kind === "ENOTDIR") return join(parent, "flecten.config.json", "remembered");
  if (kind === "EACCES") await close(parent);
  return path;
}

async function close(folder: string) {
  await chmod(folder, 0);
  closed.push(folder);
}

test.skipIf(!closes).each(["EACCES", "ENOTDIR"] as const)(
  "remembered %s projects do not prevent the selected core from opening",
  async (code) => {
    const cwd = await project();
    const profile = await project();
    const unavailable = await broken(code);
    await rememberedProject(profile, unavailable);
    const index = await readFile(join(profile, "projects.json"), "utf8");
    const selected = core(cwd, profile);
    await selected.next(status);
    expect(selected.messages.some((message) => message.type === "storage.migration")).toBe(false);
    expect(await Bun.file(join(cwd, ".flecten-migration/v1/accepted.json")).exists()).toBe(true);
    expect(await readFile(join(profile, "projects.json"), "utf8")).toBe(index);
    expect(await selected.exit()).toBe(0);
  },
);

test.skipIf(!closes)("a selected EACCES project remains blocked before core startup", async () => {
  const parent = await project();
  const cwd = join(parent, "selected");
  await mkdir(cwd);
  const profile = await project();
  await rememberedProject(profile, cwd);
  await close(parent);
  const selected = startCore(
    profile,
    agentEnv(dirname(profile), { FLECTEN_CWD: cwd, FLECTEN_PROFILE: profile }),
  );
  const failed = (await selected.next(
    (message) => (message as Message).migration?.phase === "failed",
  )) as Message;
  expect(failed.migration?.error).toContain(cwd);
  expect(failed.migration?.error).toContain("ermission denied");
  expect(selected.messages.some(status)).toBe(false);
});

test.skipIf(!closes)(
  "unexpected remembered-project IO errors remain visible and block startup",
  async () => {
    const cwd = await project();
    const profile = await project();
    const unavailable = await broken("ELOOP");
    await rememberedProject(profile, unavailable);
    const selected = core(cwd, profile);
    const failed = await selected.next((message) => message.migration?.phase === "failed");
    expect(failed.migration?.error).toContain(unavailable);
    expect(selected.messages.some(status)).toBe(false);
    expect(await Bun.file(join(cwd, ".flecten/sidecar.lock")).exists()).toBe(false);
  },
);
