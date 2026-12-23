import { afterEach, describe, expect, test } from "bun:test";
import { rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { formatCursor, readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { DaemonError } from "../../src/daemon/problem";
import {
  cleanupDaemons,
  type Frame,
  openSocket,
  readEvents,
  runningWorkspace,
  tempDirectory,
  testDaemon,
  waitFor,
  waitForState,
} from "../helpers/daemon";
import { processAlive } from "../helpers/process-alive";

afterEach(cleanupDaemons);

function emit(text: string, count: number, extra: Record<string, unknown> = {}) {
  return { type: "status", fake: "emit", text, count, ...extra };
}

/** What a client saw, in order: the request id of a reply, the text of an event, or the type. */
function seen(frames: Frame[]): unknown[] {
  return frames.map((frame) => frame.message.requestId ?? frame.message.text ?? frame.message.type);
}

function document(event: { data: string } | undefined): Record<string, unknown> {
  return JSON.parse(event?.data ?? "{}") as Record<string, unknown>;
}

async function workspace(options: Parameters<typeof testDaemon>[0] = {}) {
  const started = await testDaemon(options);
  const info = await runningWorkspace(
    started.client,
    await tempDirectory("flecten-daemon-stream-"),
  );
  const { record } = started.daemon;
  return { ...started, info, id: info.id, record, epoch: record.epoch };
}

describe("server-sent events", () => {
  test("open with stream.hello and continue from the last event id without a gap", async () => {
    const { client, id, epoch } = await workspace();
    const [first] = await readEvents(client, id, 1);
    expect(document(first)).toEqual({
      type: "stream.hello",
      protocolVersion: 1,
      epoch,
      cursor: 1,
      resumed: false,
    });
    expect(first?.id).toBe(formatCursor(epoch, 1));

    await client.send(id, emit("a", 3));
    const resumed = await readEvents(client, id, 4, first?.id);
    expect(document(resumed[0])).toMatchObject({ resumed: true, cursor: 4 });
    expect(resumed.slice(1).map((event) => event.id)).toEqual(
      [2, 3, 4].map((cursor) => formatCursor(epoch, cursor)),
    );
    expect(resumed.slice(1).map((event) => document(event).text)).toEqual(["a-0", "a-1", "a-2"]);

    const live = readEvents(client, id, 2);
    await waitFor(async () => (await client.workspaces())[0]?.clients === 1);
    await client.send(id, emit("live", 1));
    expect(document((await live)[1]).text).toBe("live-0");
  });

  test("say why a stream cannot continue, so the client reloads state", async () => {
    const { client, id, epoch } = await workspace({ ring: { maxEntries: 2, maxChars: 1_000_000 } });
    await client.send(id, emit("b", 5));
    const outcome = async (after: string) => document((await readEvents(client, id, 1, after))[0]);

    expect(await outcome("nonsense")).toMatchObject({ resumed: false, reason: "invalid_cursor" });
    expect(await outcome(formatCursor("0".repeat(16), 6))).toMatchObject({
      resumed: false,
      reason: "epoch_changed",
    });
    // The ring holds two entries: an older position and one from the future both expire.
    for (const cursor of [1, 99]) {
      expect(await outcome(formatCursor(epoch, cursor))).toMatchObject({
        resumed: false,
        reason: "cursor_expired",
      });
    }
    expect(await outcome(formatCursor(epoch, 4))).toMatchObject({ resumed: true, cursor: 6 });
  });
});

describe("websocket", () => {
  test("accepts the token as a header or a subprotocol and never echoes it", async () => {
    const { record, id } = await workspace();
    expect((await openSocket(record, id)).protocol).toBe("flecten.v1");
    expect((await openSocket(record, id, { auth: "header" })).protocol).toBe("");
    await expect(openSocket(record, id, { token: "0".repeat(64) })).rejects.toThrow("before hello");
    await expect(openSocket(record, id, { client: "not a valid id" })).rejects.toThrow(
      "before hello",
    );
  });

  test("sends a reply to the client that asked and events to everyone, in cursor order", async () => {
    const { record, id } = await workspace();
    const a = await openSocket(record, id, { client: "client-a" });
    const b = await openSocket(record, id, { client: "client-b" });
    a.send(emit("x", 2, { requestId: "r1" }));
    await a.next((frame) => frame.message.requestId === "r1");
    b.send(emit("y", 1, { requestId: "r2" }));
    await b.next((frame) => frame.message.requestId === "r2");
    await a.next((frame) => frame.message.text === "y-0");

    expect(seen(a.frames)).toEqual(["x-0", "x-1", "r1", "y-0"]);
    expect(seen(b.frames)).toEqual(["x-0", "x-1", "y-0", "r2"]);
    const cursors = a.frames.map((frame) => frame.cursor ?? 0);
    expect(cursors).toEqual([...cursors].sort((left, right) => left - right));
    expect(new Set(cursors).size).toBe(cursors.length);
  });

  test("replays what a dropped client missed, its own reply included", async () => {
    const { client, record, id, epoch } = await workspace();
    const first = await openSocket(record, id, { client: "client-a" });
    first.send(emit("before", 1, { requestId: "r0" }));
    const last = await first.next((frame) => frame.message.requestId === "r0");
    first.send({ type: "status", requestId: "late", delayMs: 150 });
    await first.close(4000);
    await client.send(id, emit("missed", 2));

    const after = formatCursor(epoch, last.cursor ?? 0);
    const back = await openSocket(record, id, { client: "client-a", after });
    expect(back.hello).toMatchObject({ resumed: true });
    await back.next((frame) => frame.message.text === "missed-1");
    expect(seen(back.frames)).toEqual(["late", "missed-0", "missed-1"]);

    const stranger = await openSocket(record, id, { client: "client-b", after });
    await stranger.next((frame) => frame.message.text === "missed-1");
    expect(seen(stranger.frames)).toEqual(["missed-0", "missed-1"]);
  });

  test("stays open after a frame it cannot read and refuses what it cannot run", async () => {
    const { record, id } = await workspace();
    const socket = await openSocket(record, id, { client: "client-a" });
    const other = await openSocket(record, id, { client: "client-b" });
    socket.sendRaw("not json");
    const invalid = await socket.next((frame) => frame.message.type === "stream.error");
    expect(invalid.cursor).toBeUndefined();
    expect(invalid.message.code).toBe("invalid_frame");

    socket.send({ type: "no.such.command", requestId: "bad" });
    const bad = await socket.next((frame) => frame.message.requestId === "bad");
    expect(bad.message).toEqual({
      type: "response",
      requestId: "bad",
      ok: false,
      error: "unknown command: no.such.command",
    });
    socket.send({ type: "no.such.command" });
    await socket.next((frame) => frame.message.code === "invalid_input");

    socket.send({ type: "status", requestId: "twice", delayMs: 150 });
    socket.send({ type: "status", requestId: "twice" });
    const refused = await socket.next((frame) => frame.message.requestId === "twice");
    expect(refused.message).toMatchObject({ ok: false, error: "requestId is already in flight" });

    socket.send({ type: "status", requestId: "still-works" });
    await socket.next((frame) => frame.message.requestId === "still-works");
    expect(other.frames).toEqual([]);
  });
});

describe("runtime supervision", () => {
  test("reports a crash, fails what was waiting and starts again on the next command", async () => {
    const { client, record, id, info } = await workspace();
    const socket = await openSocket(record, id, { client: "client-a" });
    socket.send({ type: "status", fake: "silent", requestId: "waiting" });
    const failure = await client
      .send(id, { type: "status", fake: "crash" })
      .catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(DaemonError);
    expect((failure as DaemonError).code).toBe("runtime_exited");

    const exit = await socket.next((frame) => frame.message.type === "agent.exit");
    expect(exit.message).toEqual({ type: "agent.exit", code: 3 });
    expect(seen(socket.frames)).toEqual(["waiting", "agent.exit"]);
    expect(socket.frames[0]?.message.ok).toBe(false);

    expect(await client.send(id, { type: "status" })).toMatchObject({ ok: true });
    expect((await waitForState(client, id, "running")).pid).not.toBe(info.pid);
  });

  test("reports a line that is not JSON without losing the stream", async () => {
    const { client, record, id } = await workspace();
    const socket = await openSocket(record, id);
    expect(await client.send(id, { type: "status", fake: "garbage" })).toMatchObject({ ok: true });
    const error = await socket.next((frame) => frame.message.code === "protocol");
    expect(error.message).toEqual({
      type: "error",
      code: "protocol",
      message: "agent sent invalid JSON",
    });
  });

  test("a locked project restarts only on a retry, a new task or a reopen", async () => {
    const { daemon, client } = await testDaemon();
    const cwd = await tempDirectory("flecten-daemon-locked-");
    await writeFile(join(cwd, "locked.flag"), "");
    const { id } = await client.open(cwd);
    await waitForState(client, id, "locked");
    const socket = await openSocket(daemon.record, id, {
      client: "client-a",
      after: formatCursor(daemon.record.epoch, 0),
    });
    const count = (match: (frame: Frame) => boolean) => socket.frames.filter(match).length;
    const starts = () => count((frame) => frame.message.code === "project_locked");
    const exits = () => count((frame) => frame.message.type === "agent.exit");
    await waitFor(() => exits() === 1);

    for (let cycle = 0; cycle < 3; cycle += 1) {
      socket.send({ type: "status" });
      socket.send({ type: "modules.list", requestId: `poll-${cycle}` });
      const answer = await socket.next((frame) => frame.message.requestId === `poll-${cycle}`);
      expect(answer.message).toEqual({
        type: "response",
        requestId: `poll-${cycle}`,
        ok: false,
        error: "project is open in another Flecten process",
      });
    }
    expect(starts()).toBe(1);
    expect((await client.workspaces())[0]?.state).toBe("locked");

    for (const type of ["hello", "run"]) {
      socket.send({ type, requestId: `retry-${type}` });
      await socket.next((frame) => frame.message.requestId === `retry-${type}`);
    }
    expect(starts()).toBe(3);
    await client.open(cwd);
    await waitFor(() => exits() === 4);
    expect(starts()).toBe(4);

    await rm(join(cwd, "locked.flag"));
    socket.send({ type: "hello", requestId: "free" });
    const free = await socket.next((frame) => frame.message.requestId === "free");
    expect(free.message).toMatchObject({ ok: true });
    await waitForState(client, id, "running");
  });

  test("a clients workspace stops when its last client lets go and starts again on demand", async () => {
    const { client, record, id, info } = await workspace({ retain: "clients", graceMs: 60_000 });
    const first = await openSocket(record, id);
    const second = await openSocket(record, id);
    await first.close(1000);
    await Bun.sleep(100);
    expect((await client.workspaces())[0]?.state).toBe("running");
    await second.close(1000);
    // A stop the daemon asked for is not reported as a crash: the cursor did not move.
    expect((await waitForState(client, id, "stopped")).cursor).toBe(info.cursor);
    expect(await client.send(id, { type: "status" })).toMatchObject({ ok: true });
  });

  test("a clients workspace waits for a dropped client before it stops", async () => {
    const { daemon, client } = await testDaemon({ retain: "clients", graceMs: 400 });
    const { id } = await client.open(await tempDirectory("flecten-daemon-grace-"));
    const socket = await openSocket(daemon.record, id);
    await waitForState(client, id, "running");
    await socket.close(4000);
    const back = await openSocket(daemon.record, id);
    await Bun.sleep(600);
    expect((await client.workspaces())[0]?.state).toBe("running");
    await back.close(4000);
    await waitForState(client, id, "stopped");
  });

  test("a dropped client does not cut off an agent at work", async () => {
    const { daemon, client } = await testDaemon({ retain: "clients", graceMs: 100 });
    const cwd = await tempDirectory("flecten-daemon-busy-");
    await Bun.write(join(cwd, "busy.flag"), "");
    const { id } = await client.open(cwd);
    const socket = await openSocket(daemon.record, id);
    await waitForState(client, id, "running");
    await socket.close(4000);
    await Bun.sleep(500);
    expect((await client.workspaces())[0]?.state).toBe("running");
    await rm(join(cwd, "busy.flag"));
    await waitForState(client, id, "stopped");
  });

  test("closing a workspace ends its streams, and shutdown leaves nothing behind", async () => {
    const { daemon, client, record, id, info, profile } = await workspace();
    const socket = await openSocket(record, id);
    const events = readEvents(client, id, 99);
    await waitFor(async () => (await client.workspaces())[0]?.clients === 2);
    await client.close(id);
    expect(await socket.closed).toBe(1001);
    expect(await events).toHaveLength(1);
    expect(await client.workspaces()).toEqual([]);
    expect(processAlive(info.pid ?? 0)).toBe(false);

    const next = await runningWorkspace(client, info.cwd);
    expect(next.id).toBe(id);
    const open = await openSocket(record, id);
    await client.shutdown();
    await daemon.stopped;
    expect(await open.closed).toBe(1001);
    expect(readDaemonRecord(profile)).toBeNull();
    expect(processAlive(next.pid ?? 0)).toBe(false);
  });
});
