import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { readProjectIndex } from "../../shared/project-index.cjs";
import { SessionStateSchema } from "../../shared/session-state";
import { markInterrupted } from "../../src/app/recovery";
import { RunSpend } from "../../src/app/run-spend";
import { SessionLogs } from "../../src/app/session-logs";
import { sessionModels } from "../../src/app/session-models";
import { SessionPool } from "../../src/app/session-pool";
import type { SessionStorage } from "../../src/app/session-storage";
import { WorkerReferences } from "../../src/app/worker-references";
import type { SessionHandle } from "../../src/core/session/session";
import type { Event } from "../../src/core/types";
import { CheckpointStore } from "../../src/store/checkpoints/store";
import { recordSessionEvent } from "../../src/store/events";
import { readTolerant } from "../../src/store/events/envelope";
import { sessionPaths } from "../../src/store/paths";
import { appendEvent } from "../helpers/append-event";

const dirs: string[] = [];
afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-worker2-store-"));
  dirs.push(dir);
  return dir;
}

describe("B3: SessionLogs skips tool.output chunks and deduplicates redundant session.state", () => {
  test("drops streaming tool.output and writing/turns-only session.state snapshots from events.jsonl", async () => {
    const cwd = await tempDir();
    const logs = new SessionLogs(cwd, () => []);
    const id = "s_dedup";
    const baseState = SessionStateSchema.parse({
      sessionId: id,
      epoch: "e1",
      revision: 1,
      phase: "running",
      running: true,
      interrupted: false,
      turns: 1,
      queue: [],
      approvals: [],
      jobs: [],
    });

    try {
      await logs.persist({
        type: "session.started",
        sessionId: id,
        provider: "p",
        model: "m",
        prompt: "go",
      });
      await logs.persist({ type: "tool.output", sessionId: id, callId: "c1", text: "chunk 1\n" });
      await logs.persist({
        type: "worker.event",
        sessionId: id,
        event: { type: "tool.output", sessionId: `${id}_worker`, callId: "c2", text: "chunk 2\n" },
      });
      await logs.persist({
        type: "session.state",
        sessionId: id,
        state: { ...baseState, revision: 1, phase: "running", turns: 1 },
      });
      await logs.persist({
        type: "session.state",
        sessionId: id,
        state: { ...baseState, revision: 2, phase: "writing", turns: 1 },
      });
      await logs.persist({
        type: "session.state",
        sessionId: id,
        state: { ...baseState, revision: 3, phase: "running", turns: 2 },
      });
      await logs.persist({
        type: "session.state",
        sessionId: id,
        state: { ...baseState, revision: 4, phase: "idle", running: false, turns: 2 },
      });
    } finally {
      await logs.closeAll();
    }

    const { envelopes } = await readTolerant(sessionPaths(cwd, id).events);
    expect(envelopes.map(({ event }) => event.type)).toEqual([
      "session.started",
      "session.state",
      "session.state",
    ]);
    const states = envelopes.flatMap(({ event }) =>
      event.type === "session.state" ? [event.state.phase] : [],
    );
    expect(states).toEqual(["running", "idle"]);
  });
});

describe("B4 & D7: FD leak prevention, active subagent eviction protection, and bounded maps", () => {
  test("SessionPool invokes onEvict and never evicts handles with active subagents", async () => {
    const evicted: string[] = [];
    const subagentCounts = new Map<string, number>([["s_0", 1]]);
    const makeHandle = (sessionId: string): SessionHandle => ({
      update: () => undefined,
      isBusy: () => false,
      peek: () =>
        ({
          running: false,
          turns: 0,
          queue: 0,
          approvals: 0,
          jobs: 0,
          subagents: subagentCounts.get(sessionId) ?? 0,
        }) as ReturnType<SessionHandle["peek"]>,
      waitsFor: () => false,
      getSessionId: () => sessionId,
      getHistory: () => [],
      flush: async () => undefined,
      dispose: async () => undefined,
      subscribe: () => () => undefined,
      send: async () => ({ ok: true }),
    });

    const pool = new SessionPool({
      maxActive: () => 4,
      create: async (id) => makeHandle(id ?? "s_new"),
      onEvict: (id) => {
        evicted.push(id);
      },
    });
    try {
      for (let i = 0; i < 12; i += 1) {
        await pool.send({ type: "status", sessionId: `s_${i}` });
      }
      await Bun.sleep(10);
      expect(evicted.length).toBeGreaterThan(0);
      // s_0 has an active subagent so it must never be evicted as idle.
      expect(evicted).not.toContain("s_0");
      expect(pool.activity().some((entry) => entry.sessionId === "s_0")).toBe(true);
    } finally {
      await pool.dispose();
    }
  });

  test("SessionLogs caps open FileHandle count via LRU eviction and seamlessly reopens", async () => {
    const cwd = await tempDir();
    const logs = new SessionLogs(cwd, () => [], 3);
    try {
      for (let i = 0; i < 8; i += 1) {
        await logs.persist({
          type: "session.started",
          sessionId: `s_lru_${i}`,
          provider: "p",
          model: "m",
          prompt: `task ${i}`,
        });
      }
      expect(logs.openCount).toBeLessThanOrEqual(3);
      // Re-persisting to an evicted session works cleanly.
      await logs.persist({ type: "turn.started", sessionId: "s_lru_0", turn: 1 });
      const { envelopes } = await readTolerant(sessionPaths(cwd, "s_lru_0").events);
      expect(envelopes.map(({ event }) => event.type)).toEqual(["session.started", "turn.started"]);
    } finally {
      await logs.closeAll();
    }
  });

  test("RunSpend, sessionModels, and WorkerReferences evict stale entries over long uptime", () => {
    const spend = new RunSpend();
    for (let i = 0; i < 200; i += 1) {
      const id = `s_${i}`;
      spend.note({
        type: "session.started",
        sessionId: id,
        provider: "p",
        model: "m",
        prompt: "x",
      });
      spend.note({
        type: "budget",
        sessionId: id,
        budget: { spent: { tokens: i, costUsd: i, wallClockMs: 0 }, limits: {}, remaining: {} },
      });
    }
    expect(spend.get("s_0")).toBeUndefined();
    expect(spend.get("s_199")?.cost).toBe(199);

    const models = sessionModels({} as SessionStorage);
    for (let i = 0; i < 200; i += 1) {
      models.note({
        type: "session.started",
        sessionId: `s_${i}`,
        provider: "p",
        model: `m_${i}`,
        prompt: "x",
      });
    }
    expect(models.choice("s_0")).toBeUndefined();
    expect(models.choice("s_199")?.model).toBe("m_199");

    const refs = new WorkerReferences();
    const first = refs.event({
      type: "tool.started",
      sessionId: "w",
      call: { id: "raw-0", name: "read", args: {} },
    });
    expect(first.type).toBe("tool.started");
    for (let i = 1; i <= 1_200; i += 1) {
      refs.event({
        type: "message.finished",
        sessionId: "w",
        text: "",
        reasoning: "",
        toolCalls: [{ id: `raw-${i}`, name: "read", args: {} }],
      });
    }
    // Active call raw-0 stays mapped even after 1200 later calls.
    if (first.type === "tool.started") {
      expect(refs.raw(first.call.id)).toBe("raw-0");
    }
  });
});

describe("B5 & D6: resilient project index, checkpoint listing, and crash recovery", () => {
  test("readProjectIndex skips malformed/relative entries while keeping valid ones and throwing on corrupt JSON", async () => {
    const dir = await tempDir();
    const validPath = join(dir, "valid-project");
    await mkdir(validPath);
    await writeFile(
      join(dir, "projects.json"),
      JSON.stringify({
        version: 1,
        selected: "relative/selected",
        projects: [
          { path: validPath, name: "valid", trust: "trusted" },
          { path: "relative/path", name: "bad-rel", trust: "trusted" },
          { path: 123, name: null },
        ],
      }),
    );
    expect(readProjectIndex(dir)).toEqual({
      version: 1,
      selected: null,
      projects: [{ path: validPath, name: "valid", trust: "trusted" }],
    });

    await writeFile(join(dir, "projects.json"), "{not-valid-json");
    expect(() => readProjectIndex(dir)).toThrow("Cannot read the project index");
  });

  test("CheckpointStore.list() and prune() skip a corrupt manifest without failing valid checkpoints", async () => {
    const cwd = await tempDir();
    await writeFile(join(cwd, "a.txt"), "v1");
    const store = new CheckpointStore({ cwd });
    const cp = await store.capture({ paths: ["a.txt"], label: "first", tool: "edit" });
    await writeFile(join(store.root, "manifests", "cp_corrupt.json"), "{broken json");

    const listed = await store.list();
    expect(listed.map((item) => item.id)).toEqual([cp.id]);

    const pruned = await store.prune({ keep: 0 });
    expect(pruned.removed).toEqual([cp.id]);
  });

  test("markInterrupted isolates broken sessions and closes orphaned top-level and worker subagents", async () => {
    const cwd = await tempDir();
    const log = async (event: Event) => {
      await appendEvent(sessionPaths(cwd, event.sessionId ?? "").events, event);
      await recordSessionEvent(cwd, event);
    };

    // Session with orphaned top-level subagent (even though parent finished)
    await log({
      type: "session.started",
      sessionId: "s_orphan_top",
      provider: "p",
      model: "m",
      prompt: "run",
    });
    await log({
      type: "subagent.started",
      sessionId: "s_orphan_top",
      subagent: {
        id: "sub-1",
        callId: "c1",
        name: "Milo",
        avatar: 0,
        agent: "scout",
        prompt: "search",
      },
    });
    await log({
      type: "session.finished",
      sessionId: "s_orphan_top",
      result: {
        sessionId: "s_orphan_top",
        pass: false,
        stopReason: "stopped",
        summary: "",
        turns: 1,
        usage: { input: 1, output: 1, cached: 0 },
      },
    });

    // Session with orphaned worker subagent + active run
    await log({
      type: "session.started",
      sessionId: "s_orphan_worker",
      provider: "p",
      model: "m",
      prompt: "delegate",
    });
    await log({
      type: "worker.event",
      sessionId: "s_orphan_worker",
      event: {
        type: "subagent.started",
        sessionId: "s_orphan_worker_worker",
        subagent: {
          id: "sub-w1",
          callId: "cw1",
          name: "Lumi",
          avatar: 1,
          agent: "scout",
          prompt: "inspect",
        },
      },
    });

    const persisted: Event[] = [];
    const persist = async (event: Event) => {
      persisted.push(event);
      await log(event);
    };
    const fakeStorage = {
      list: async () => [
        { id: "s_broken", running: true },
        { id: "s_orphan_top", running: false },
        { id: "s_orphan_worker", running: true },
      ],
      envelopes: async (id: string) => {
        if (id === "s_broken") throw new Error("corrupt journal");
        return (await readTolerant(sessionPaths(cwd, id).events)).envelopes;
      },
    } as unknown as Pick<SessionStorage, "list" | "envelopes">;

    const runs = await markInterrupted(cwd, persist, fakeStorage);
    expect(runs.map((r) => r.sessionId)).toEqual(["s_orphan_worker"]);
    expect(
      persisted.some(
        (e) => e.type === "subagent.finished" && e.sessionId === "s_orphan_top" && e.id === "sub-1",
      ),
    ).toBe(true);
    expect(
      persisted.some(
        (e) =>
          e.type === "worker.event" &&
          e.sessionId === "s_orphan_worker" &&
          e.event.type === "subagent.finished" &&
          e.event.id === "sub-w1",
      ),
    ).toBe(true);

    // Second pass is idempotent: no duplicate subagent.finished events.
    const secondPersisted: Event[] = [];
    await markInterrupted(
      cwd,
      async (event) => {
        secondPersisted.push(event);
      },
      fakeStorage,
    );
    expect(secondPersisted.filter((e) => e.type === "subagent.finished")).toHaveLength(0);
    expect(
      secondPersisted.filter(
        (e) => e.type === "worker.event" && e.event.type === "subagent.finished",
      ),
    ).toHaveLength(0);
  });
});

describe("E9: syncDirectory tolerates POSIX FUSE/NFS/WSL unsupported codes while propagating IO errors", () => {
  test("ignores EINVAL/ENOTSUP/EOPNOTSUPP/ENOSYS/EROFS on linux and propagates EIO/ENOSPC/EPERM", async () => {
    const directory = await tempDir();
    const durablePath = resolve("src/util/durable.ts");
    const child = Bun.spawn(
      [
        process.execPath,
        "--eval",
        `
        import { mock } from "bun:test";
        const actual = { ...await import("node:fs/promises") };
        let failure;
        mock.module("node:fs/promises", () => ({
          ...actual,
          open: async (...args) => {
            const handle = await actual.open(...args);
            return {
              sync: async () => { throw Object.assign(new Error("sync err"), { code: failure }); },
              close: () => handle.close(),
            };
          },
        }));
        const { syncDirectory } = await import(${JSON.stringify(durablePath)});
        Object.defineProperty(process, "platform", { value: "linux" });
        const out = [];
        for (const code of ["EINVAL", "ENOTSUP", "EOPNOTSUPP", "ENOSYS", "EROFS", "EIO", "ENOSPC", "EPERM"]) {
          failure = code;
          try { await syncDirectory(${JSON.stringify(directory)}); out.push("ok"); }
          catch (err) { out.push(err.code); }
        }
        process.stdout.write(JSON.stringify(out));
        `,
      ],
      { stdout: "pipe", stderr: "pipe" },
    );
    const [exitCode, stdout, stderr] = await Promise.all([
      child.exited,
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
    ]);
    expect(stderr).toBe("");
    expect(exitCode).toBe(0);
    expect(JSON.parse(stdout)).toEqual(["ok", "ok", "ok", "ok", "ok", "EIO", "ENOSPC", "EPERM"]);
  });
});
