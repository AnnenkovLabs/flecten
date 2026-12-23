import { expect, test } from "bun:test";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Connection } from "../../src/computers/connection";
import type { MoveHost } from "../../src/computers/move-host";
import { MoveRun } from "../../src/computers/move-run";
import type { Journal } from "../../src/computers/move-store";
import { waitFor } from "../helpers/daemon";

const THERE = "pc_00000000000000aa";

/** A move to `THERE` run against made-up computers. `removed` takes the target off the list. */
function movingRun(patch: Partial<Journal>, answer: (type: string) => unknown) {
  const hangs = (_method: string, _path: string, init: { signal: AbortSignal }) =>
    new Promise<Response>((_, reject) =>
      init.signal.addEventListener("abort", () => reject(new Error("aborted"))),
    );
  const asked: Record<string, unknown>[] = [];
  const calls: string[] = [];
  const connections = new Map<string, Connection>();
  connections.set(THERE, {
    status: "online",
    whenOnline: async () => undefined,
    onDown: () => () => undefined,
    call: (method: string, path: string, init: { signal: AbortSignal }) => {
      calls.push(method);
      // Room is there; the first chunk never arrives.
      return method === "POST"
        ? Promise.resolve(Response.json({ ok: true }))
        : hangs(method, path, init);
    },
  } as unknown as Connection);
  const journal: Journal = {
    id: "mv_00000000000000aa",
    sessionId: "s_1",
    title: "A chat",
    from: { location: null, name: "here", cwd: "/from" },
    to: { location: THERE, name: "there", cwd: "/to" },
    state: "moving",
    phase: "packing",
    bytes: 0,
    total: 10,
    error: null,
    detail: null,
    startedAt: new Date().toISOString(),
    landed: null,
    include: [],
    projectless: { from: false, to: false },
    newFolder: false,
    manifest: null,
    taking: false,
    owes: false,
    finishedAt: null,
    ...patch,
  };
  const host: MoveHost = {
    profile: join(tmpdir(), "flecten-move-run"),
    stop: new AbortController().signal,
    connection: (id) => connections.get(id),
    request: async (_location, _folder, command) => {
      asked.push(command);
      return JSON.stringify(await answer(command.type));
    },
    save: async () => undefined,
    changed: () => undefined,
    refresh: () => undefined,
  };
  const start = () => {
    const run = new MoveRun(host, journal);
    const done = run.run();
    const removed = () => {
      connections.delete(THERE);
      run.removed(THERE);
    };
    return { done, removed };
  };
  const settled = () => asked.filter((command) => command.type === "chat.move.settle");
  return { journal, connections, calls, settled, asked, start };
}

const manifest = {
  version: 1 as const,
  id: "mv_00000000000000aa",
  sessionId: "s_1",
  title: "A chat",
  from: { name: "here", cwd: "/from" },
  files: [{ name: "chat.bundle" as const, bytes: 10, sha256: "a".repeat(64) }],
  git: null,
};
const fine = { ok: true, commits: [], known: [] };

test("a target removed while packing gives the chat back, however often settling fails", async () => {
  const packed = Promise.withResolvers<unknown>();
  let refused = 0;
  const moving = movingRun({}, (type) => {
    if (type === "chat.move.pack") return packed.promise;
    // A refusal before there is any package: the mark may still have been written.
    if (type === "chat.move.settle" && refused++ === 0)
      return { ok: false, code: "failed", error: "not now" };
    return fine;
  });
  const { done, removed } = moving.start();
  await waitFor(() => moving.asked.some((command) => command.type === "chat.move.pack"));
  removed();
  expect(moving.settled()).toEqual([]);
  packed.resolve({ ok: false, code: "failed", error: "disk full" });
  await done;
  expect(moving.settled()).toMatchObject([{ outcome: "stayed" }, { outcome: "stayed" }]);
  expect(moving.journal).toMatchObject({ state: "failed", owes: false });
}, 20_000);

test("a target removed while sending gives the chat back", async () => {
  const moving = movingRun({ phase: "sending", manifest }, () => fine);
  const { done, removed } = moving.start();
  await waitFor(() => moving.calls.includes("PUT"));
  removed();
  await done;
  expect(moving.settled()).toMatchObject([{ outcome: "stayed" }]);
  expect(moving.journal).toMatchObject({ state: "failed", error: "offline", owes: false });
});

test("a target removed while finishing still marks the source chat as gone", async () => {
  const answered = Promise.withResolvers<unknown>();
  const landed = {
    id: "mv_00000000000000aa",
    sessionId: "s_1",
    cwd: "/to",
    folder: "/to",
    branch: null,
    place: "folder" as const,
    at: new Date().toISOString(),
  };
  const moving = movingRun({ phase: "finishing", manifest, landed }, () => answered.promise);
  const { done, removed } = moving.start();
  await waitFor(() => moving.settled().length === 1);
  removed();
  answered.resolve(fine);
  await done;
  expect(moving.settled()).toMatchObject([{ outcome: "left", to: { location: THERE } }]);
  expect(moving.journal).toMatchObject({ state: "done", error: null });
});

test("a restart gives the chat back when the target is no longer in the list", async () => {
  for (const phase of ["packing", "sending", "landing"] as const) {
    const moving = movingRun({ phase, manifest, newFolder: true }, () => fine);
    moving.connections.clear();
    await moving.start().done;
    expect(moving.settled()).toMatchObject([{ outcome: "stayed" }]);
    expect(moving.journal).toMatchObject({ state: "failed", error: "offline", owes: false });
  }
});
