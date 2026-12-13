import { afterEach, describe, expect, test } from "bun:test";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { type HostIo, runHostCli } from "../../src/daemon/cli";
import {
  cleanupDaemons,
  runningWorkspace,
  tempDirectory,
  testDaemon,
  waitFor,
} from "../helpers/daemon";

const stops: Array<() => void> = [];

afterEach(async () => {
  for (const stop of stops.splice(0)) stop();
  await cleanupDaemons();
});

interface Terminal {
  io: HostIo;
  out: string[];
  err: string[];
  /** What `stopRequested` was asked: whether the daemon belongs to its starter. */
  owned: boolean[];
  /** Stands for a signal, or for the owner closing stdin. */
  stop(): void;
  text(): string;
}

function terminal(profile: string, cwd: string, signal?: AbortSignal): Terminal {
  const out: string[] = [];
  const err: string[] = [];
  const owned: boolean[] = [];
  let stop = (): void => undefined;
  const stopRequested = new Promise<void>((done) => {
    stop = done;
  });
  stops.push(stop);
  return {
    out,
    err,
    owned,
    stop,
    text: () => out.join(""),
    io: {
      out: (text) => out.push(text),
      err: (text) => err.push(text),
      env: { FLECTEN_PROFILE: profile },
      cwd,
      stopRequested: (isOwned) => {
        owned.push(isOwned);
        return stopRequested;
      },
      atExit: () => undefined,
      ...(signal === undefined ? {} : { signal }),
    },
  };
}

async function run(profile: string, cwd: string, ...argv: string[]) {
  const term = terminal(profile, cwd);
  const code = await runHostCli(argv, term.io);
  return { code, out: term.text(), err: term.err.join("") };
}

describe("flecten host start, status and stop", () => {
  test("announces where it listens without the secret, answers status, and stops", async () => {
    const profile = await tempDirectory("flecten-host-profile-");
    const cwd = await tempDirectory("flecten-host-cwd-");
    const host = terminal(profile, cwd);
    const running = runHostCli(["start", "--port", "0"], host.io);
    await waitFor(() => host.out.length > 0);

    const record = readDaemonRecord(profile);
    expect(JSON.parse(host.text())).toEqual({
      type: "daemon.ready",
      name: "flectend",
      pid: process.pid,
      url: record?.url,
      profile,
    });
    expect(host.text()).not.toContain(record?.token ?? "missing");
    expect([record?.owned, host.owned]).toEqual([false, [false]]);

    const status = await run(profile, cwd, "status");
    expect(status.code).toBe(0);
    expect(status.out).toContain(`pid ${process.pid} at ${record?.url}`);
    expect(status.out).toContain("retain always\nno open workspaces\n");
    const json = await run(profile, cwd, "status", "--json");
    expect(JSON.parse(json.out)).toMatchObject({
      name: "flectend",
      protocolVersion: 1,
      owned: false,
      retain: "always",
      url: record?.url,
      workspaces: [],
    });
    expect(json.out).not.toContain(record?.token ?? "missing");

    const second = await run(profile, cwd, "start");
    expect(second.code).toBe(1);
    expect(second.err).toContain("already serves this profile");

    const stopped = await run(profile, cwd, "stop");
    expect([stopped.code, stopped.out]).toEqual([0, "flectend stopped\n"]);
    expect(await running).toBe(0);
    expect(readDaemonRecord(profile)).toBeNull();
  });

  test("restarts into fresh processes without changing the lifetime of the original starter", async () => {
    const profile = await tempDirectory("flecten-restart-profile-");
    const cwd = await tempDirectory("flecten-restart-cwd-");
    const host = terminal(profile, cwd);
    const running = runHostCli(["start", "--owned", "--retain", "always"], host.io);
    try {
      await waitFor(() => host.out.length > 0);
      for (let pass = 0; pass < 2; pass++) {
        const before = readDaemonRecord(profile);
        const result = await run(profile, cwd, "restart");
        expect([result.code, result.err]).toEqual([0, ""]);
        const after = readDaemonRecord(profile);
        expect(after?.owned).toBe(true);
        expect(after?.pid).not.toBe(before?.pid);
        expect(after?.epoch).not.toBe(before?.epoch);
        expect(after?.token).not.toBe(before?.token);
        expect(result.out).toBe(`flectend restarted (pid ${after?.pid})\n`);
        const status = await run(profile, cwd, "status", "--json");
        expect(JSON.parse(status.out)).toMatchObject({ owned: true, retain: "always" });
      }
    } finally {
      host.stop();
      await running;
    }
    expect(readDaemonRecord(profile)).toBeNull();
  });

  test("an owned host lives while its starter does, and --profile overrides the environment", async () => {
    const profile = await tempDirectory("flecten-host-owned-");
    const cwd = await tempDirectory("flecten-host-cwd-");
    const host = terminal(await tempDirectory("flecten-host-unused-"), cwd);
    const running = runHostCli(
      ["start", "--owned", "--profile", profile, "--retain", "always"],
      host.io,
    );
    await waitFor(() => host.out.length > 0);
    expect(readDaemonRecord(profile)?.owned).toBe(true);
    expect(host.owned).toEqual([true]);
    const status = await run(profile, cwd, "status");
    expect(status.out).toContain("retain always, owned by its starter");

    host.stop();
    expect(await running).toBe(0);
    expect(readDaemonRecord(profile)).toBeNull();
    const after = await run(profile, cwd, "status");
    expect([after.code, after.err]).toEqual([1, "flectend is not running for this profile\n"]);
  });
});

describe("flecten host send, tail and close", () => {
  test("send opens the folder, prints the response and reports a failure by exit code", async () => {
    const { client, profile } = await testDaemon();
    const cwd = await tempDirectory("flecten-host-send-");
    const sent = await run(profile, cwd, "send", '{"type":"status","text":"hi"}');
    expect(sent.code).toBe(0);
    expect(JSON.parse(sent.out)).toMatchObject({ type: "response", ok: true, text: "hi" });

    const elsewhere = await tempDirectory("flecten-host-elsewhere-");
    const other = await run(profile, cwd, "send", '{"type":"status"}', "--cwd", elsewhere);
    expect(other.code).toBe(0);
    expect(await client.workspaces()).toHaveLength(2);

    const locked = await tempDirectory("flecten-host-locked-");
    await writeFile(join(locked, "locked.flag"), "");
    const refused = await run(profile, locked, "send", '{"type":"modules.list"}');
    expect(refused.code).toBe(1);
    expect(refused.err.length).toBeGreaterThan(0);
  });

  test("tail prints the stream as JSON lines until it is interrupted", async () => {
    const { client, profile } = await testDaemon();
    const cwd = await tempDirectory("flecten-host-tail-");
    const { id } = await runningWorkspace(client, cwd);
    const interrupt = new AbortController();
    const term = terminal(profile, cwd, interrupt.signal);
    const tailing = runHostCli(["tail"], term.io);

    await waitFor(() => term.text().includes("stream.hello"));
    await client.send(id, { type: "status", fake: "emit", text: "line", count: 2 });
    await waitFor(() => term.text().includes("line-1"));
    interrupt.abort();
    expect(await tailing).toBe(0);

    const lines = term.out.map((line) => JSON.parse(line) as Record<string, unknown>);
    expect(lines.map((line) => line.text ?? line.type)).toEqual([
      "stream.hello",
      "line-0",
      "line-1",
    ]);
  });

  test("close stops one workspace and says when the folder is not open", async () => {
    const { client, profile } = await testDaemon();
    const cwd = await tempDirectory("flecten-host-close-");
    const { id } = await runningWorkspace(client, cwd);
    const closed = await run(profile, cwd, "close");
    expect([closed.code, closed.out]).toEqual([0, `closed ${id}\n`]);
    expect(await client.workspaces()).toEqual([]);

    const again = await run(profile, cwd, "close");
    expect(again.code).toBe(1);
    expect(again.err).toContain("is not open");
  });
});

describe("flecten host usage", () => {
  test("prints help, and exits with 2 on a command line it cannot read", async () => {
    const { profile } = await testDaemon();
    const cwd = await tempDirectory("flecten-host-usage-");
    const none = await run(profile, cwd);
    expect(none.code).toBe(2);
    expect(none.out).toContain("flecten host start");
    expect((await run(profile, cwd, "--help")).code).toBe(0);

    const cases: Array<[string[], string]> = [
      [["unknown"], "Unknown host command: unknown"],
      [["status", "--verbose"], "Unknown option: --verbose"],
      [["status", "--profile"], "Missing value for --profile"],
      [["start", "--port", "70000"], "Invalid --port"],
      [["start", "--retain", "sometimes"], "Invalid --retain"],
      [["send"], "send needs a command"],
      [["send", "{broken"], "not valid JSON"],
      [["send", "[]"], "must be a JSON object"],
    ];
    for (const [argv, message] of cases) {
      const result = await run(profile, cwd, ...argv);
      expect([argv, result.code]).toEqual([argv, 2]);
      expect(result.err).toContain(message);
    }
  });
});
