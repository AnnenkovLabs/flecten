import { afterEach, describe, expect, test } from "bun:test";
import { rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { formatCursor } from "../../shared/daemon-protocol.cjs";
import {
  cleanupDaemons,
  openSocket,
  runningWorkspace,
  tempDirectory,
  testDaemon,
  waitFor,
  waitForState,
} from "../helpers/daemon";

afterEach(cleanupDaemons);

const CRASH = { type: "status", fake: "crash" };

describe("unattended runtime restarts", () => {
  test("an always workspace comes back on its own with nobody attached", async () => {
    const { client } = await testDaemon({ retain: "always", restartDelaysMs: [20, 20] });
    const first = await runningWorkspace(client, await tempDirectory("flecten-daemon-always-"));
    await client.send(first.id, CRASH).catch(() => undefined);

    await waitFor(async () => {
      const [now] = await client.workspaces();
      return now?.state === "running" && now.pid !== first.pid;
    });
    expect((await client.workspaces())[0]?.clients).toBe(0);
  });

  test("a clients workspace stays down until a command asks for it", async () => {
    const { client, daemon } = await testDaemon({ retain: "clients", restartDelaysMs: [20] });
    const first = await runningWorkspace(client, await tempDirectory("flecten-daemon-clients-"));
    const socket = await openSocket(daemon.record, first.id);
    socket.send(CRASH);
    await socket.next((frame) => frame.message.type === "agent.exit");

    await Bun.sleep(120);
    expect((await client.workspaces())[0]?.state).toBe("stopped");
    socket.send({ type: "hello" });
    expect((await waitForState(client, first.id, "running")).pid).not.toBe(first.pid);
  });

  test("a command that comes while the runtime is stopping is answered by the next one", async () => {
    const { client, daemon } = await testDaemon({ retain: "clients" });
    const cwd = await tempDirectory("flecten-daemon-stopping-");
    const first = await runningWorkspace(client, cwd);
    const workspace = daemon.registry.open({ cwd });
    const sink = { clientId: "leaving", deliver: () => {}, close: () => {} };
    workspace.attach(sink as unknown as Parameters<typeof workspace.attach>[0])(true);
    expect(JSON.parse(await workspace.request({ type: "hello" }, 5_000))).toMatchObject({
      ok: true,
    });
    expect((await waitForState(client, first.id, "running")).pid).not.toBe(first.pid);
  });

  test("a runtime producing status before each crash still exhausts its budget", async () => {
    const log: string[] = [];
    const { client, daemon } = await testDaemon({
      retain: "always",
      restartDelaysMs: [10, 10],
      log: (line) => log.push(line),
    });
    const cwd = await tempDirectory("flecten-flapping-");
    await writeFile(join(cwd, "flap.flag"), "");
    const { id } = await client.open(cwd);
    const socket = await openSocket(daemon.record, id, {
      after: formatCursor(daemon.record.epoch, 0),
    });
    await waitFor(() => log.some((line) => line.includes("keeps exiting")));
    await socket.next((frame) => frame.message.type === "agent.exit");
    await waitFor(
      () => socket.frames.filter((frame) => frame.message.type === "agent.exit").length === 3,
    );
    expect(socket.frames.filter((frame) => frame.message.type === "status")).toHaveLength(3);
    expect((await client.workspaces())[0]?.state).toBe("stopped");
  });

  test("gives up on a runtime that cannot start and tries again when asked", async () => {
    const logged: string[] = [];
    const { client, daemon } = await testDaemon({
      retain: "always",
      restartDelaysMs: [20, 20],
      log: (line) => logged.push(line),
    });
    const cwd = await tempDirectory("flecten-daemon-broken-");
    await writeFile(join(cwd, "crash.flag"), "");
    const { id } = await client.open(cwd);
    const socket = await openSocket(daemon.record, id, {
      after: formatCursor(daemon.record.epoch, 0),
    });
    const exits = () => socket.frames.filter((frame) => frame.message.type === "agent.exit");

    // The first start and one restart per delay, then silence.
    await waitFor(() => exits().length === 3);
    await waitFor(() => logged.some((line) => line.includes("keeps exiting")));
    await Bun.sleep(120);
    expect(exits().map((frame) => frame.message.code)).toEqual([4, 4, 4]);
    expect((await client.workspaces())[0]?.state).toBe("stopped");

    await rm(join(cwd, "crash.flag"));
    expect(await client.send(id, { type: "status" })).toMatchObject({ ok: true });
    await waitForState(client, id, "running");
  });
});
