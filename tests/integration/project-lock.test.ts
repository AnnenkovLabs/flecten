import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { LOCK_WAIT_MS } from "../../src/app/project-lock";

const SERVER = join(import.meta.dir, "..", "..", "src", "app", "server.ts");
const START_MS = 15_000;

type Message = Record<string, unknown>;

interface Core {
  child: Bun.Subprocess<"pipe", "pipe", "pipe">;
  seen: Message[];
  send(command: Record<string, unknown>): void;
  /** The first matching message from `fromIndex`, or null when none came within `timeoutMs`. */
  next(
    predicate: string | ((message: Message) => boolean),
    timeoutMs?: number,
    fromIndex?: number,
  ): Promise<Message | null>;
}

const dirs: string[] = [];
const cores: Core[] = [];
const sleepers: Bun.Subprocess[] = [];

afterEach(async () => {
  for (const core of cores.splice(0)) {
    core.child.kill("SIGKILL");
    await core.child.exited;
  }
  for (const child of sleepers.splice(0)) {
    child.kill("SIGKILL");
    await child.exited;
  }
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function project(): Promise<string> {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-lock-core-"));
  dirs.push(cwd);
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

function startCore(cwd: string): Core {
  const child = Bun.spawn([process.execPath, SERVER], {
    cwd,
    env: { ...process.env, FLECTEN_CWD: cwd, FLECTEN_CONFIG: join(cwd, "flecten.config.json") },
    stdin: "pipe",
    stdout: "pipe",
    stderr: "pipe",
  });
  const seen: Message[] = [];
  const waiters = new Set<() => void>();
  void (async () => {
    const decoder = new TextDecoder();
    let buffer = "";
    for await (const chunk of child.stdout) {
      buffer += decoder.decode(chunk, { stream: true });
      for (let end = buffer.indexOf("\n"); end >= 0; end = buffer.indexOf("\n")) {
        const line = buffer.slice(0, end);
        buffer = buffer.slice(end + 1);
        if (line.trim().length > 0) seen.push(JSON.parse(line) as Message);
      }
      for (const wake of waiters) wake();
    }
  })();
  const core: Core = {
    child,
    seen,
    send(command) {
      child.stdin.write(`${JSON.stringify(command)}\n`);
    },
    next(predicate, timeoutMs = START_MS, fromIndex = 0) {
      const match =
        typeof predicate === "string"
          ? (message: Message) => message.type === predicate
          : predicate;
      return new Promise((resolve) => {
        const check = (): boolean => {
          for (let i = fromIndex; i < seen.length; i++) {
            const candidate = seen[i];
            if (candidate && match(candidate)) {
              finish(candidate);
              return true;
            }
          }
          return false;
        };
        const timer = setTimeout(() => finish(null), timeoutMs);
        const finish = (value: Message | null): void => {
          clearTimeout(timer);
          waiters.delete(wake);
          resolve(value);
        };
        const wake = (): void => void check();
        if (!check()) waiters.add(wake);
      });
    },
  };
  cores.push(core);
  return core;
}

async function exists(path: string): Promise<boolean> {
  return Bun.file(path).exists();
}

describe("shared core per project", () => {
  test("a second core attaches to the live primary, routes responses per client, broadcasts updates, and promotes on primary exit", async () => {
    const cwd = await project();
    const first = startCore(cwd);
    expect(await first.next("status")).not.toBeNull();

    // Second core attaches immediately while first is running.
    const started = Date.now();
    const second = startCore(cwd);
    expect(await second.next("status", LOCK_WAIT_MS)).not.toBeNull();
    expect(Date.now() - started).toBeLessThan(LOCK_WAIT_MS);

    // Same requestId sent by both clients stays isolated to each caller.
    const firstMark = first.seen.length;
    const secondMark = second.seen.length;
    first.send({ type: "sessions.list", requestId: "r1" });
    second.send({ type: "commands.list", requestId: "r1" });

    const firstReply = await first.next(
      (m) => m.type === "response" && m.requestId === "r1",
      5_000,
      firstMark,
    );
    const secondReply = await second.next(
      (m) => m.type === "response" && m.requestId === "r1",
      5_000,
      secondMark,
    );
    expect(firstReply?.ok).toBe(true);
    expect(Array.isArray(firstReply?.sessions)).toBe(true);
    expect(firstReply?.commands).toBeUndefined();
    expect(secondReply?.ok).toBe(true);
    expect(Array.isArray(secondReply?.commands)).toBe(true);
    expect(secondReply?.sessions).toBeUndefined();

    // Mutating command from second core broadcasts fresh status to first core too.
    const firstStatusMark = first.seen.length;
    second.send({ type: "access.set", requestId: "r2", mode: "confirm" });
    const accessReply = await second.next(
      (m) => m.type === "response" && m.requestId === "r2",
      5_000,
    );
    expect(accessReply?.ok).toBe(true);
    const broadcastStatus = await first.next("status", 5_000, firstStatusMark);
    expect(broadcastStatus).not.toBeNull();

    // When primary exits cleanly, attached second core promotes itself seamlessly.
    const promoteMark = second.seen.length;
    first.child.stdin.end();
    expect(await first.child.exited).toBe(0);
    expect(await second.next("status", START_MS, promoteMark)).not.toBeNull();

    // Promoted core serves new commands and cleans up sidecar.lock on exit.
    second.send({ type: "sessions.list", requestId: "r3" });
    const promotedReply = await second.next(
      (m) => m.type === "response" && m.requestId === "r3",
      5_000,
    );
    expect(promotedReply?.ok).toBe(true);
    second.child.stdin.end();
    expect(await second.child.exited).toBe(0);
    expect(await exists(join(cwd, ".flecten", "sidecar.lock"))).toBe(false);
  }, 40_000);

  test("an unattachable live lock turns the next core away with project_locked", async () => {
    const cwd = await project();
    const init = startCore(cwd);
    expect(await init.next("status")).not.toBeNull();
    init.child.stdin.end();
    expect(await init.child.exited).toBe(0);

    const other = Bun.spawn(["sleep", "30"], { stdout: "ignore", stderr: "ignore" });
    sleepers.push(other);
    await mkdir(join(cwd, ".flecten"), { recursive: true });
    await writeFile(
      join(cwd, ".flecten", "sidecar.lock"),
      JSON.stringify({ pid: other.pid, token: "foreign", startedAt: new Date().toISOString() }),
    );

    const second = startCore(cwd);
    const error = await second.next("error", LOCK_WAIT_MS + START_MS);
    expect(error).toMatchObject({ type: "error", code: "project_locked" });
    expect(String(error?.message)).toContain(`pid ${other.pid}`);
    expect(await second.child.exited).toBe(1);
    expect(await exists(join(cwd, ".flecten", "sidecar.lock"))).toBe(true);
  }, 40_000);

  test("a killed core leaves its project to the next one at once", async () => {
    const cwd = await project();
    const first = startCore(cwd);
    expect(await first.next("status")).not.toBeNull();
    first.child.kill("SIGKILL");
    await first.child.exited;
    expect(await exists(join(cwd, ".flecten", "sidecar.lock"))).toBe(true);
    const started = Date.now();
    const second = startCore(cwd);
    expect(await second.next("status")).not.toBeNull();
    expect(Date.now() - started).toBeLessThan(LOCK_WAIT_MS);
  }, 30_000);
});
