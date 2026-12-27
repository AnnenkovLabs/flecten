import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { agentEnv, isType, killAgents, type Message, startCore } from "../helpers/agent-process";
import { removeFolder } from "../helpers/remove-folder";

/** How long the agent waits for a project that another one holds. */
const LOCK_WAIT_MS = 5_000;

const dirs: string[] = [];
const sleepers: Bun.Subprocess[] = [];

afterEach(async () => {
  await killAgents();
  for (const child of sleepers.splice(0)) {
    child.kill("SIGKILL");
    await child.exited;
  }
  await Promise.all(dirs.splice(0).map(removeFolder));
});

const start = (cwd: string) =>
  startCore(cwd, agentEnv(dirname(cwd), { FLECTEN_CONFIG: join(cwd, "flecten.config.json") }));
const status = isType("status");
const response = (id: string) => (message: Message) =>
  message.type === "response" && message.requestId === id;

async function project(): Promise<string> {
  const home = await mkdtemp(join(tmpdir(), "flecten-lock-core-"));
  dirs.push(home);
  const cwd = join(home, "project");
  await mkdir(cwd);
  const config = {
    useDefaults: false,
    provider: "local",
    model: "local-model",
    providers: {
      local: {
        name: "Local",
        protocol: "openai-chat",
        baseUrl: "http://127.0.0.1:9/v1",
        models: { "local-model": { name: "Local", context: 32768, output: 4096, tools: true } },
      },
    },
    catalog: { autoRefresh: false, ttlMs: 43_200_000 },
  };
  await writeFile(join(cwd, "flecten.config.json"), JSON.stringify(config));
  return cwd;
}

async function exists(path: string): Promise<boolean> {
  return Bun.file(path).exists();
}

describe("shared core per project", () => {
  test("a second core attaches to the live primary, routes responses per client, broadcasts updates, and promotes on primary exit", async () => {
    const cwd = await project();
    const first = start(cwd);
    await first.next(status);

    // The second core attaches at once while the first is running.
    const second = start(cwd);
    await second.next(status, LOCK_WAIT_MS);

    // The same requestId of both clients stays with each caller.
    first.post({ type: "sessions.list", requestId: "r1" });
    second.post({ type: "commands.list", requestId: "r1" });
    const firstReply = await first.next(response("r1"), 5_000);
    const secondReply = await second.next(response("r1"), 5_000);
    expect(firstReply.ok).toBe(true);
    expect(Array.isArray(firstReply.sessions)).toBe(true);
    expect(firstReply.commands).toBeUndefined();
    expect(secondReply.ok).toBe(true);
    expect(Array.isArray(secondReply.commands)).toBe(true);
    expect(secondReply.sessions).toBeUndefined();

    // A command of the second that changes something shows a fresh status to the first too.
    const shown = first.messages.length;
    await second.send("access.set", { mode: "confirm" });
    await first.next(status, 5_000, shown);

    // When the primary exits cleanly, the attached core takes its place.
    const promoted = second.messages.length;
    expect(await first.exit()).toBe(0);
    await second.next(status, 15_000, promoted);

    await second.send("sessions.list");
    expect(await second.exit()).toBe(0);
    expect(await exists(join(cwd, ".flecten", "sidecar.lock"))).toBe(false);
  }, 40_000);

  test("an unattachable live lock turns the next core away with project_locked", async () => {
    const cwd = await project();
    const init = start(cwd);
    await init.next(status);
    expect(await init.exit()).toBe(0);

    const other = Bun.spawn(["sleep", "30"], { stdout: "ignore", stderr: "ignore" });
    sleepers.push(other);
    await mkdir(join(cwd, ".flecten"), { recursive: true });
    await writeFile(
      join(cwd, ".flecten", "sidecar.lock"),
      JSON.stringify({ pid: other.pid, token: "foreign", startedAt: new Date().toISOString() }),
    );

    const second = start(cwd);
    const error = await second.next(isType("error"), LOCK_WAIT_MS + 15_000);
    expect(error).toMatchObject({ type: "error", code: "project_locked" });
    expect(String(error.message)).toContain(`pid ${other.pid}`);
    expect(await second.child.exited).toBe(1);
    expect(await exists(join(cwd, ".flecten", "sidecar.lock"))).toBe(true);
  }, 40_000);

  test("a killed core leaves its project to the next one at once", async () => {
    const cwd = await project();
    const first = start(cwd);
    await first.next(status);
    first.child.kill("SIGKILL");
    await first.child.exited;
    expect(await exists(join(cwd, ".flecten", "sidecar.lock"))).toBe(true);
    await start(cwd).next(status, LOCK_WAIT_MS);
  }, 30_000);
});
